use std::{
    cell::RefCell,
    collections::BTreeSet,
    path::{Path, PathBuf},
    rc::Rc,
};

use anyhow::{Context as _, Result};
use rovar_core::{
    paint::{ColorStyle, Palette},
    session::Session,
};
use solor_io::{DirectoryEntryKind, FileHandle, WriteOptions};
#[cfg(not(target_family = "wasm"))]
use solor_io::{FileSystem, IoExecutor, LocationHandle, SystemLocation};
use uuid::Uuid;

#[cfg(target_family = "wasm")]
mod browser;
#[cfg(target_family = "wasm")]
pub use browser::{file, location, work};
#[cfg(not(target_family = "wasm"))]
pub use solor_io::run_blocking as work;

#[derive(Clone)]
pub struct Library {
    pub directory: PathBuf,
    pub session: Rc<RefCell<Session>>,
    pub frame_index: Rc<RefCell<crate::home::frames::Index>>,
    pub servers: Rc<crate::servers::Registry>,
    pub pending_tabs: Rc<RefCell<BTreeSet<PathBuf>>>,
    pub config: Rc<RefCell<serde_json::Value>>,
    pub settings: PathBuf,
}

pub struct Startup {
    pub library: Library,
    pub unlisted: BTreeSet<PathBuf>,
    pub warning: String,
}

#[cfg(not(target_family = "wasm"))]
pub fn file(path: impl Into<PathBuf>) -> FileHandle {
    FileHandle::from_path(path.into())
}

#[cfg(not(target_family = "wasm"))]
pub fn location(path: PathBuf) -> LocationHandle {
    LocationHandle::from_path(path, IoExecutor::default())
}

#[cfg(target_os = "android")]
static ANDROID_CACHE: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

// Android can kill a background process without dropping its clips. Only sweep
// on a cold start, never when the Activity is recreated with live decoders.
#[cfg(any(target_os = "android", all(test, not(target_family = "wasm"))))]
async fn discard_stale_clips(root: &Path) {
    let Ok(entries) = location(root.into()).read_dir("media").await else {
        return;
    };
    let directory = root.join("media");
    for entry in entries {
        let path = directory.join(entry.name);
        if entry.kind == DirectoryEntryKind::File
            && rovar_core::asset::kind(&path).is_playable()
            && path
                .file_stem()
                .and_then(|s| s.to_str())
                .is_some_and(|s| Uuid::parse_str(s).is_ok())
            && let Err(error) = delete_file(&path).await
        {
            log::warn!(
                "Could not discard cached clip {}: {error:#}",
                path.display()
            );
        }
    }
}

/// Media imports and archive decodes already run on the bounded I/O pool.
/// Keep both directory access and chunk writes on the calling worker.
#[cfg(not(target_family = "wasm"))]
pub(crate) fn media_cache() -> Result<LocationHandle> {
    let inline = IoExecutor::new(|work| work());
    #[cfg(target_os = "android")]
    {
        let root = ANDROID_CACHE
            .get()
            .context("Android media cache unavailable")?;
        Ok(LocationHandle::from_path(root, inline))
    }
    #[cfg(not(target_os = "android"))]
    {
        let system = FileSystem::desktop("rovar", inline)?;
        pollster::block_on(system.location(SystemLocation::Cache))
    }
}

#[cfg(not(target_family = "wasm"))]
async fn path(system: &FileSystem, kind: SystemLocation) -> Result<PathBuf> {
    let location = system.location(kind).await?;
    let path = location.path().context("Rovar needs a local workspace")?;
    // Rovar's macOS workspace predates the separate Data and Config subfolders.
    #[cfg(target_os = "macos")]
    let path = path.parent().context("Invalid workspace path")?;
    Ok(path.into())
}

pub async fn optional(file: FileHandle) -> Result<Option<Vec<u8>>> {
    match file.read().await {
        Ok(data) => Ok(Some(data)),
        Err(error)
            if error
                .downcast_ref::<std::io::Error>()
                .is_some_and(|e| e.kind() == std::io::ErrorKind::NotFound) =>
        {
            Ok(None)
        }
        Err(error) => Err(error),
    }
}

pub async fn replace(path: PathBuf, bytes: &[u8]) -> Result<()> {
    let file = file(path);
    let mut out = file.open_write(WriteOptions::atomic_replace()).await?;
    out.write_all(bytes).await?;
    out.close().await
}

// Browser and Android pickers can grant a stream without a filesystem path.
#[cfg(any(target_family = "wasm", target_os = "android"))]
pub async fn stage_archive(
    source: &FileHandle,
    directory: &Path,
) -> Result<rovar_storage::tempfile::TempPath> {
    let path = rovar_storage::tempfile::NamedTempFile::new_in(directory)?.into_temp_path();
    let mut input = source.open_read().await?;
    let mut out = file(&*path).open_write(WriteOptions::truncate()).await?;
    while let Some(chunk) = input.read_chunk().await? {
        out.write_all(&chunk).await?;
    }
    input.close().await?;
    out.close().await?;
    Ok(path)
}

pub async fn delete_file(path: &Path) -> Result<()> {
    match file(path).delete().await {
        Err(error)
            if error
                .downcast_ref::<std::io::Error>()
                .is_some_and(|e| e.kind() == std::io::ErrorKind::NotFound) =>
        {
            Ok(())
        }
        result => result,
    }
}

pub async fn set_recent(directory: &Path, path: &Path, visible: bool) -> Result<()> {
    let id = path.file_stem().context("Missing document ID")?;
    let marker = directory.join("removed-recents").join(id);
    if visible {
        delete_file(&marker).await
    } else {
        location(directory.into())
            .create_dir("removed-recents")
            .await?;
        replace(marker, &[]).await
    }
}

async fn locales(parent: &Path, config: &serde_json::Value) -> Vec<(PathBuf, String)> {
    let mut files = Vec::new();
    let directories = config["language_directories"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|d| d.as_str());
    for directory in std::iter::once("locales").chain(directories) {
        let root = parent.join(directory);
        let handle = location(root.clone());
        let Ok(mut entries) = handle.read_dir("").await else {
            continue;
        };
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        for entry in entries {
            let file = root.join(entry.name);
            if entry.kind == DirectoryEntryKind::File
                && file.extension().is_some_and(|ext| ext == "ftl")
                && let Ok(bytes) = self::file(file.clone()).read().await
                && let Ok(source) = String::from_utf8(bytes)
            {
                files.push((file, source));
            }
        }
    }
    files
}

impl Library {
    // Preserve slots for workspaces that are still waiting for sign-in.
    pub fn set_open_files(&self, paths: Vec<PathBuf>) {
        let mut session = self.session.borrow_mut();
        let mut pending = self.pending_tabs.borrow_mut();
        for path in &paths {
            pending.remove(path);
        }
        let mut open = paths.into_iter();
        session.open.retain_mut(|path| {
            if pending.contains(path) {
                return true;
            }
            if let Some(next) = open.next() {
                *path = next;
                true
            } else {
                false
            }
        });
        session.open.extend(open);
    }

    pub async fn read_colors(directory: &Path) -> Result<Palette> {
        let file = file(directory.join("components/colors.json"));
        let Some(bytes) = optional(file).await? else {
            return Ok(Palette::new());
        };
        let palette: Palette = serde_json::from_slice(&bytes)?;
        for (id, style) in &palette {
            Uuid::parse_str(id)?;
            style.validate()?;
        }
        Ok(palette)
    }

    pub async fn save_color(directory: &Path, id: &str, color: Option<&ColorStyle>) -> Result<()> {
        location(directory.into()).create_dir("components").await?;
        let mut palette = Self::read_colors(directory).await?;
        if let Some(color) = color {
            color.validate()?;
            palette.insert(id.to_owned(), color.clone());
        } else {
            palette.remove(id);
        }
        replace(
            directory.join("components/colors.json"),
            &serde_json::to_vec(&palette)?,
        )
        .await
    }

    #[cfg(not(target_family = "wasm"))]
    async fn paths() -> Result<(PathBuf, PathBuf)> {
        let system = FileSystem::current("rovar")?;
        // Android's location provider uses the I/O pool itself. Resolve its
        // private cache here, before any media worker can block on that pool.
        #[cfg(target_os = "android")]
        if ANDROID_CACHE.get().is_none() {
            match path(&system, SystemLocation::Cache).await {
                Ok(root) => {
                    discard_stale_clips(&root).await;
                    let _ = ANDROID_CACHE.set(root);
                }
                Err(error) => log::warn!("Could not locate Android media cache: {error:#}"),
            }
        }
        let directory = match std::env::var_os("ROVAR_DATA_DIR") {
            Some(path) => std::path::absolute(path)?,
            None => path(&system, SystemLocation::AppData).await?,
        };
        let settings = match std::env::var_os("ROVAR_CONFIG") {
            Some(path) => std::path::absolute(path)?,
            None => path(&system, SystemLocation::AppConfig)
                .await?
                .join("settings.json"),
        };
        Ok((directory, settings))
    }

    pub async fn open() -> Result<Startup> {
        #[cfg(not(target_family = "wasm"))]
        let (directory, settings) = Self::paths().await?;
        #[cfg(target_family = "wasm")]
        let (directory, settings) = (
            PathBuf::from("/workspace"),
            PathBuf::from("/workspace/settings.json"),
        );
        let mut config = match optional(file(settings.clone())).await? {
            Some(bytes) => serde_json::from_slice(&bytes)?,
            None => serde_json::json!({}),
        };
        anyhow::ensure!(config.is_object(), "Settings must be a JSON object");
        if cfg!(target_os = "linux") && config["titlebar"].is_null() {
            config["titlebar"] = crate::chrome::Mode::from_config(&config).id().into();
            if let Err(error) = Self::save_config(settings.clone(), config.clone()).await {
                log::warn!("Could not save the title bar preference: {error:#}");
            }
        }
        let parent = settings.parent().context("Invalid settings path")?;
        rovar_i18n::init(
            config["language"].as_str().unwrap_or("system"),
            if solor::keyboard::uses_command_modifier() {
                "⌘"
            } else {
                "Ctrl"
            },
            locales(parent, &config).await,
        );
        let root = location(directory.clone());
        root.create_dir("documents").await?;
        if let Err(error) = root.create_dir("previews").await {
            log::warn!("Could not create the preview cache: {error:#}");
        }
        let servers = Rc::new(crate::servers::Registry::load(&directory).await?);
        let mut documents: BTreeSet<_> = root
            .read_dir("documents")
            .await?
            .into_iter()
            .filter(|entry| entry.kind == DirectoryEntryKind::File)
            .map(|entry| directory.join("documents").join(entry.name))
            .filter(|path| {
                path.extension().is_some_and(|ext| ext == "rovar")
                    && path
                        .file_stem()
                        .and_then(|stem| stem.to_str())
                        .is_some_and(|id| Uuid::parse_str(id).is_ok())
            })
            .collect();
        let mut warning = String::new();
        let mut session = match optional(root.file("session.json")?).await? {
            Some(bytes) => Session::decode(&bytes, |path| {
                documents.contains(path) || !servers.is_local(path)
            })
            .unwrap_or_else(|error| {
                warning = format!("session.json — {error}");
                log::warn!("Could not restore the previous session: {error}");
                Session::default()
            }),
            None => Session::default(),
        };
        if session.recent.iter().any(|f| f.preview.is_some()) {
            let cached: BTreeSet<_> = root
                .read_dir("previews")
                .await
                .unwrap_or_default()
                .into_iter()
                .filter(|entry| entry.kind == DirectoryEntryKind::File)
                .filter_map(|entry| entry.name.into_string().ok())
                .collect();
            for file in session
                .recent
                .iter_mut()
                .filter(|f| servers.is_local(&f.path))
            {
                file.preview = file
                    .preview
                    .take()
                    .filter(|name| name.ends_with("-transparent.png") && cached.contains(name));
            }
        }
        session.removed_recent = root
            .read_dir("removed-recents")
            .await
            .unwrap_or_default()
            .into_iter()
            .map(|entry| {
                directory
                    .join("documents")
                    .join(entry.name)
                    .with_extension("rovar")
            })
            .filter(|path| documents.contains(path))
            .collect();
        documents.retain(|path| servers.is_local(path));
        for file in &session.recent {
            documents.remove(&file.path);
        }
        let pending_tabs = session
            .open
            .iter()
            .filter(|p| !servers.is_local(p))
            .cloned()
            .collect();
        Ok(Startup {
            library: Self {
                servers,
                pending_tabs: Rc::new(RefCell::new(pending_tabs)),
                directory,
                session: Rc::new(RefCell::new(session)),
                frame_index: Default::default(),
                config: Rc::new(RefCell::new(config)),
                settings,
            },
            unlisted: documents,
            warning,
        })
    }

    pub async fn save_config(settings: PathBuf, config: serde_json::Value) -> Result<()> {
        if let Some(parent) = settings.parent()
            && let Some(root) = parent.parent()
            && let Some(name) = parent.file_name().and_then(|name| name.to_str())
        {
            location(root.into()).create_dir(name).await?;
        }
        replace(settings, &serde_json::to_vec_pretty(&config)?).await
    }
}

#[cfg(all(test, not(target_family = "wasm")))]
mod tests {
    use super::*;

    #[test]
    fn cold_start_only_removes_temporary_media() -> Result<()> {
        pollster::block_on(async {
            let temp = rovar_storage::tempfile::tempdir()?;
            let root = temp.path();
            location(root.into()).create_dir("media").await?;
            let media = root.join("media");
            let id = Uuid::new_v4();
            let video = media.join(format!("{id}.mp4"));
            let audio = media.join(format!("{id}.MP3"));
            let unrelated = media.join("original.mp4");
            let image = media.join(format!("{id}.png"));
            let outside = root.join(format!("{id}.mp4"));
            for path in [&video, &audio, &unrelated, &image, &outside] {
                replace(path.clone(), b"clip").await?;
            }
            discard_stale_clips(root).await;
            for path in [video, audio] {
                assert!(optional(file(path)).await?.is_none());
            }
            for path in [unrelated, image, outside] {
                assert_eq!(file(path).read().await?, b"clip");
            }
            Ok(())
        })
    }
}
