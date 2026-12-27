use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

use anyhow::{Context as _, Result};
use rovar_core::{
    asset::FileAsset,
    auto_layout::GridTracks,
    document::{Document, Loaded, METADATA_LIMIT, preview_cache_name},
    editor::Editor,
    session::{Recent, Session},
};
use rovar_format::{Reader, Writer};
use rovar_i18n::message;
use solor_io::FileHandle;
use uuid::Uuid;

pub type Asset = Arc<FileAsset<crate::media::Source, crate::media::Picture>>;
pub type Canvas = Editor<Asset>;

pub struct Tab {
    pub file: Recent,
    pub exporting: bool,
    pub close_after_export: bool,
    pub exported: Option<(solor::Instant, usize)>,
    document: Option<Box<OpenDocument>>,
}

struct OpenDocument {
    editor: Canvas,
    synced: Option<(String, u64)>,
    grids: std::collections::BTreeMap<usize, GridTracks>,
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
    pub fn restored(file: Recent) -> Self {
        Self {
            file,
            exporting: false,
            close_after_export: false,
            exported: None,
            document: None,
        }
    }

    pub fn new(directory: &Path, number: usize) -> Self {
        let id = Uuid::new_v4().to_string();
        Self {
            file: recent(
                directory,
                &id,
                message("untitled-name", &[("id", number.to_string())]),
            ),
            exporting: false,
            close_after_export: false,
            exported: None,
            document: Some(Box::new(OpenDocument {
                editor: Canvas::new(message("page-default-name", &[("id", "1".into())])),
                synced: None,
                grids: Default::default(),
                id,
                baseline: None,
                saved: 0,
            })),
        }
    }

    pub async fn open(mut file: Recent, directory: &Path) -> Result<Self> {
        let (snapshot, preview) = load(file.path.clone(), Some(directory)).await?;
        file.preview = preview;
        let (document, baseline) = solor_io::run_blocking(move || {
            let baseline = Arc::from(snapshot.json.as_slice());
            snapshot.into_document().map(|doc| (doc, baseline))
        })
        .await??;
        Ok(Self::from_document(file, document, Some(baseline)))
    }

    pub async fn import(path: PathBuf, directory: &Path) -> Result<Self> {
        let title = path
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let (snapshot, _) = load(path, None).await?;
        let mut document = solor_io::run_blocking(move || snapshot.into_document()).await??;
        document.id = Uuid::new_v4().to_string();
        let file = recent(directory, &document.id, title);
        Ok(Self::from_document(file, document, None))
    }

    fn from_document(file: Recent, document: Document<Asset>, baseline: Option<Arc<[u8]>>) -> Self {
        let (id, editor) = Canvas::open_with_views(document, file.views.clone());
        let saved = editor.history.borrow().revision();
        Self {
            file,
            exporting: false,
            close_after_export: false,
            exported: None,
            document: Some(Box::new(OpenDocument {
                editor,
                synced: None,
                grids: Default::default(),
                id,
                saved,
                baseline,
            })),
        }
    }

    pub fn editor(&self) -> Option<&Canvas> {
        Some(&self.document.as_ref()?.editor)
    }

    pub fn editor_mut(&mut self) -> Option<&mut Canvas> {
        Some(&mut self.document.as_mut()?.editor)
    }

    pub fn grid(&self, id: usize) -> Option<&GridTracks> {
        self.document.as_ref()?.grids.get(&id)
    }

    pub fn reflow(&mut self, shaper: &solor::TextShaper, preview: bool) -> Result<()> {
        let Some(doc) = &mut self.document else {
            return Ok(());
        };
        let revision = doc.editor.history.borrow().revision();
        if !preview
            && doc
                .synced
                .as_ref()
                .is_some_and(|(page, rev)| *rev == revision && page == &doc.editor.pages.active)
        {
            return Ok(());
        }
        let commit = !preview && !doc.editor.history.borrow().is_previewing();
        doc.grids = doc.editor.reflow(crate::canvas::measure(shaper), commit)?;
        doc.synced = commit.then(|| (doc.editor.pages.active.clone(), revision));
        Ok(())
    }

    pub fn sync_recent(&mut self, session: &mut Session) {
        let Some(editor) = self.editor() else {
            return;
        };
        self.file.views = editor.page_views();
        if let Some(recent) = session.recent.iter_mut().find(|f| f.path == self.file.path) {
            recent.clone_from(&self.file);
        }
    }

    pub fn dirty(&self) -> bool {
        self.document.as_ref().is_some_and(|doc| {
            doc.baseline.is_none() || doc.editor.history.borrow().revision() != doc.saved
        })
    }

    pub fn snapshot(&self, shaper: &solor::TextShaper) -> Result<Save> {
        let doc = self.document.as_ref().context("Document is not loaded")?;
        let page = doc.editor.resolved_page(crate::canvas::measure(shaper))?;
        let snapshot = doc.editor.snapshot_document(&doc.id, page)?;
        Ok(Save {
            path: self.file.path.clone(),
            revision: doc.editor.history.borrow().revision(),
            snapshot,
            preview: self.file.preview.clone(),
            expected: doc.baseline.clone(),
        })
    }

    pub fn saved(&mut self, save: Save) {
        let doc = self.document.as_mut().expect("saved document");
        doc.saved = save.revision;
        doc.baseline = Some(save.snapshot.json.into());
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

fn transparent_cover(reader: &Reader) -> Result<Vec<u8>> {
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
    // Only older covers with the canvas baked in need the full document.
    let snapshot = read_snapshot(reader)?;
    let document = Document::decode(&snapshot.json)?;
    crate::canvas::render::preview(document.first_page(), &snapshot.assets)
}

pub fn reader(path: &Path) -> Result<Reader> {
    #[cfg(not(target_family = "wasm"))]
    let reader = Reader::from_file(solor_io::open_regular_file(path)?.0)?;
    #[cfg(target_family = "wasm")]
    let reader = Reader::open(path)?;
    Ok(reader)
}

pub async fn load_component(path: PathBuf) -> Result<Document<Asset>> {
    let (snapshot, _) = load(path, None).await?;
    solor_io::run_blocking(move || snapshot.into_document()).await?
}

fn read_snapshot(reader: &Reader) -> Result<Loaded<Asset>> {
    Loaded::read(reader, |media, hash, block| {
        FileAsset::deferred(
            media.name.clone().into(),
            Arc::new(crate::media::Source::Block(block)),
            hash.into(),
            media.size,
        )
    })
}

fn cover_source(reader: Reader) -> Option<(Reader, String)> {
    let name = preview_cache_name(&reader)?;
    Some((reader, name))
}

async fn cached_cover(
    source: Option<(Reader, String)>,
    directory: &Path,
) -> Result<Option<String>> {
    let Some((reader, name)) = source else {
        return Ok(None);
    };
    let path = directory.join("previews").join(&name);
    if FileHandle::from_path(&path).metadata().await.is_ok() {
        return Ok(Some(name));
    }
    let png = solor_io::run_blocking(move || transparent_cover(&reader)).await??;
    Ok(cache_preview(path, name, &png).await)
}

pub async fn recover_preview(path: PathBuf, directory: &Path) -> Result<Option<String>> {
    let cover = solor_io::run_blocking(move || reader(&path).map(cover_source)).await??;
    cached_cover(cover, directory).await
}

async fn load(path: PathBuf, cache: Option<&Path>) -> Result<(Loaded<Asset>, Option<String>)> {
    let with_cover = cache.is_some();
    let (snapshot, cover) = solor_io::run_blocking(move || -> Result<_> {
        let reader = reader(&path)?;
        let snapshot =
            read_snapshot(&reader).with_context(|| format!("Could not open {}", path.display()))?;
        Ok((
            snapshot,
            if with_cover {
                cover_source(reader)
            } else {
                None
            },
        ))
    })
    .await??;
    let preview = match cache {
        Some(directory) => cached_cover(cover, directory)
            .await
            .unwrap_or_else(|error| {
                log::warn!("Could not refresh document preview: {error:#}");
                None
            }),
        None => None,
    };
    Ok((snapshot, preview))
}

pub fn write_archive(
    snapshot: &Loaded<Asset>,
    writer: &mut Writer,
    expected: Option<&[u8]>,
) -> Result<Option<Vec<u8>>> {
    Document::<Asset>::write_archive(
        writer,
        &snapshot.json,
        expected,
        &snapshot.sources(),
        |source| source.reader(),
        |cover| {
            crate::canvas::render::preview(cover, &snapshot.assets)
                .inspect_err(|error| log::warn!("Could not render document preview: {error:#}"))
                .ok()
        },
    )
}

impl Save {
    pub async fn write(self, directory: &Path) -> Result<Self> {
        if self.expected.as_deref() == Some(&self.snapshot.json) {
            return Ok(self);
        }
        let (mut saved, preview) = solor_io::run_blocking(move || -> Result<_> {
            let write = |writer: &mut Writer| -> Result<_> {
                Ok(
                    write_archive(&self.snapshot, writer, self.expected.as_deref())?
                        .zip(preview_cache_name(writer.committed())),
                )
            };
            let preview = if self.expected.is_some() {
                let mut writer = Writer::open(&self.path)?;
                let preview = write(&mut writer)?;
                if let Err(error) = writer.compact_if_needed(&self.path, 4 * 1024 * 1024) {
                    log::warn!("Document compaction deferred: {error:#}");
                }
                preview
            } else {
                rovar_format::create_atomic(&self.path, write)?
            };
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
            rovar_format::write_atomic(&destination, |writer| {
                write_archive(&self.snapshot, writer, None)
            })?;
            Ok(())
        })
        .await?
    }
}
