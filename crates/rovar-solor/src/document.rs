use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

use anyhow::{Context as _, Result};
use rovar_core::{
    asset::FileAsset,
    document::{Document, Loaded, METADATA_LIMIT, preview_cache_name},
    editor::Editor,
    session::Recent,
};
use rovar_format::{Reader, Writer};
use rovar_i18n::message;
use solor_io::FileHandle;
use uuid::Uuid;

pub type Asset = Arc<FileAsset<crate::media::Source, crate::media::Picture>>;
pub type Canvas = Editor<Asset>;

pub struct Tab {
    pub file: Recent,
    pub editor: Canvas,
    pub exporting: bool,
    id: String,
    baseline: Option<Arc<[u8]>>,
    saved: u64,
}

pub struct Save {
    pub path: PathBuf,
    pub revision: u64,
    snapshot: Loaded<Asset>,
    preview: Option<String>,
    expected: Option<Arc<[u8]>>,
}

pub fn recent(directory: &Path, id: &str, title: String) -> Recent {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    Recent {
        path: directory.join("documents").join(format!("{id}.rovar")),
        title,
        created: now.as_millis() as u64,
        modified: now.as_secs(),
        views: Default::default(),
        preview: None,
    }
}

impl Tab {
    pub fn new(directory: &Path, number: usize) -> Self {
        let id = Uuid::new_v4().to_string();
        Self {
            file: recent(
                directory,
                &id,
                message("untitled-name", &[("id", number.to_string())]),
            ),
            editor: Canvas::new(message("page-default-name", &[("id", "1".into())])),
            exporting: false,
            id,
            baseline: None,
            saved: 0,
        }
    }

    pub fn from_loaded(
        mut file: Recent,
        loaded: Loaded<Asset>,
        import: Option<&Path>,
    ) -> Result<Self> {
        let baseline = import.is_none().then(|| Arc::from(loaded.json.as_slice()));
        let mut document = loaded.into_document()?;
        if let Some(directory) = import {
            document.id = Uuid::new_v4().to_string();
            file = recent(directory, &document.id, file.title);
        }
        let (id, editor) = Canvas::open_with_views(document, file.views.clone());
        let saved = editor.history.borrow().revision();
        Ok(Self {
            file,
            editor,
            exporting: false,
            id,
            saved,
            baseline,
        })
    }

    pub fn dirty(&self) -> bool {
        self.baseline.is_none() || self.editor.history.borrow().revision() != self.saved
    }

    pub fn snapshot(&self, shaper: &solor::TextShaper) -> Result<Save> {
        let page = self.editor.resolved_page(crate::canvas::measure(shaper))?;
        let snapshot = self.editor.snapshot_document(&self.id, page)?;
        Ok(Save {
            path: self.file.path.clone(),
            revision: self.editor.history.borrow().revision(),
            snapshot,
            preview: self.file.preview.clone(),
            expected: self.baseline.clone(),
        })
    }

    pub fn saved(&mut self, save: Save) {
        self.saved = save.revision;
        self.baseline = Some(save.snapshot.json.into());
        self.file.preview = save.preview;
        self.file.modified = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
    }
}

async fn cache_preview(path: PathBuf, name: String, png: &[u8]) -> Option<String> {
    if let Err(error) = crate::storage::replace(path, png).await {
        log::warn!("Could not cache document preview: {error:#}");
        return None;
    }
    Some(name)
}

fn transparent_cover(reader: &Reader, snapshot: &Loaded<Asset>) -> Result<Vec<u8>> {
    let png = reader.read("preview", METADATA_LIMIT)?;
    let mut image =
        image::ImageReader::with_format(std::io::Cursor::new(&png), image::ImageFormat::Png);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(560);
    limits.max_image_height = Some(336);
    image.limits(limits);
    if image.decode()?.into_rgba8().pixels().any(|p| p[3] < 255) {
        return Ok(png);
    }
    let document = Document::decode(&snapshot.json)?;
    crate::canvas::render::preview(document.first_page(), &snapshot.assets)
}

pub async fn load(path: PathBuf, cache: Option<&Path>) -> Result<(Loaded<Asset>, Option<String>)> {
    let (snapshot, reader) = solor_io::run_blocking(move || -> Result<_> {
        #[cfg(not(target_family = "wasm"))]
        let reader = Reader::from_file(solor_io::open_regular_file(&path)?.0)?;
        #[cfg(target_family = "wasm")]
        let reader = Reader::open(&path)?;
        let snapshot = Loaded::read(&reader, |media, hash, block| {
            FileAsset::deferred(
                media.name.clone().into(),
                Arc::new(crate::media::Source::Block(block)),
                hash.into(),
                media.size,
            )
        })
        .with_context(|| format!("Could not open {}", path.display()))?;
        Ok((snapshot, reader))
    })
    .await??;
    let Some(directory) = cache else {
        return Ok((snapshot, None));
    };
    let Some(name) = preview_cache_name(&reader) else {
        return Ok((snapshot, None));
    };
    let path = directory.join("previews").join(&name);
    if FileHandle::from_path(&path).metadata().await.is_ok() {
        return Ok((snapshot, Some(name)));
    }
    let (snapshot, cover) = solor_io::run_blocking(move || {
        let cover = transparent_cover(&reader, &snapshot);
        (snapshot, cover)
    })
    .await?;
    let preview = match cover {
        Ok(png) => cache_preview(path, name, &png).await,
        Err(error) => {
            log::warn!("Could not refresh document preview: {error:#}");
            None
        }
    };
    Ok((snapshot, preview))
}

impl Save {
    fn write_to(&self, writer: &mut Writer, expected: Option<&[u8]>) -> Result<Option<Vec<u8>>> {
        Document::<Asset>::write_archive(
            writer,
            &self.snapshot.json,
            expected,
            &self.snapshot.sources(),
            |source| Ok(source.reader()),
            |cover| {
                crate::canvas::render::preview(cover, &self.snapshot.assets)
                    .inspect_err(|error| log::warn!("Could not render document preview: {error:#}"))
                    .ok()
            },
        )
    }

    pub async fn write(self, directory: &Path) -> Result<Self> {
        if self.expected.as_deref() == Some(&self.snapshot.json) {
            return Ok(self);
        }
        let (mut saved, preview) = solor_io::run_blocking(move || -> Result<_> {
            let mut writer = if self.expected.is_some() {
                Writer::open(&self.path)?
            } else {
                Writer::create(&self.path)?
            };
            let preview = self
                .write_to(&mut writer, self.expected.as_deref())?
                .zip(preview_cache_name(writer.committed()));
            if let Err(error) = writer.compact_if_needed(&self.path, 4 * 1024 * 1024) {
                log::warn!("Document compaction deferred: {error:#}");
            }
            Ok((self, preview))
        })
        .await??;
        saved.preview = match preview {
            Some((png, name)) => {
                let path = directory.join("previews").join(&name);
                if FileHandle::from_path(&path).metadata().await.is_ok() {
                    Some(name)
                } else {
                    cache_preview(path, name, &png).await
                }
            }
            None => None,
        };
        Ok(saved)
    }
    pub async fn export(self, root: PathBuf, destination: PathBuf) -> Result<()> {
        let outside_workspace = rovar_i18n::t("export-outside-workspace");
        solor_io::run_blocking(move || {
            let parent = destination
                .parent()
                .context("Invalid export location")?
                .canonicalize()?;
            anyhow::ensure!(
                !parent.starts_with(root.canonicalize()?),
                "{outside_workspace}"
            );
            rovar_format::write_atomic(&destination, |writer| self.write_to(writer, None))?;
            Ok(())
        })
        .await?
    }
}
