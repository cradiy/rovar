use std::{
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
};

use anyhow::{Context as _, Result};
use rovar_core::{
    asset::FileAsset,
    auto_layout::GridTracks,
    document::{Document, Loaded, METADATA_LIMIT, manifest, preview_cache_name},
    editor::Editor,
    session::{Recent, Session},
};
use rovar_format::{Reader, Writer};
use rovar_i18n::message;
use uuid::Uuid;
use web_time::{SystemTime, UNIX_EPOCH};

pub type Asset = Arc<FileAsset<crate::media::Source, crate::media::Picture>>;
pub type Canvas = Editor<Asset>;

pub struct Tab {
    pub token: Uuid,
    pub panels: crate::ui::panels::State,
    pub panel_cache: Rc<crate::ui::panels::Cache>,
    pub file: Recent,
    pub imported_from: Option<PathBuf>,
    #[cfg(any(unix, windows))]
    pub agent: rovar_agent::editor::State,
    pub saving: bool,
    pub reloading: bool,
    pending_reload: Option<Box<Read>>,
    pub deleted: bool,
    pub closing: bool,
    pub error: Option<String>,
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
            token: Uuid::new_v4(),
            panels: Default::default(),
            panel_cache: Default::default(),
            file,
            imported_from: None,
            #[cfg(any(unix, windows))]
            agent: Default::default(),
            saving: false,
            reloading: false,
            pending_reload: None,
            deleted: false,
            closing: false,
            error: None,
            exporting: false,
            close_after_export: false,
            exported: None,
            document: None,
        }
    }

    pub fn new(directory: &Path, number: usize, title: Option<String>) -> Self {
        let id = Uuid::new_v4().to_string();
        let title =
            title.unwrap_or_else(|| message("untitled-name", &[("id", number.to_string())]));
        let file = recent(directory, &id, title);
        Self {
            document: Some(Box::new(OpenDocument {
                editor: Canvas::new(message("page-default-name", &[("id", "1".into())])),
                synced: None,
                grids: Default::default(),
                id,
                baseline: None,
                saved: 0,
            })),
            ..Self::restored(file)
        }
    }

    pub async fn open(mut file: Recent, directory: &Path, local: bool) -> Result<Self> {
        let loaded = Self::read(&mut file, directory).await?;
        if local {
            check_id(&file.path, &loaded.document.id)?;
        }
        Ok(Self::from_document(
            file,
            loaded.document,
            Some(loaded.baseline),
        ))
    }

    pub async fn read(file: &mut Recent, directory: &Path) -> Result<Read> {
        let (snapshot, preview) = load(file.path.clone(), Some(directory)).await?;
        file.preview = preview;
        let (document, baseline) = crate::storage::work(move || {
            let baseline = Arc::from(snapshot.json.as_slice());
            snapshot.into_document().map(|doc| (doc, baseline))
        })
        .await??;
        Ok(Read { document, baseline })
    }

    pub fn stage_reload(&mut self, mut file: Recent, read: Read) {
        let Some(previous) = &self.document else {
            return;
        };
        file.views = previous.editor.page_views();
        self.file = file;
        self.deleted = false;
        self.error = None;
        self.pending_reload =
            (previous.baseline.as_ref() != Some(&read.baseline)).then(|| Box::new(read));
    }

    pub fn pending_reload(&self) -> bool {
        self.pending_reload.is_some()
    }

    pub fn mark_deleted(&mut self) {
        self.pending_reload = None;
        self.deleted = true;
        self.error = Some(rovar_i18n::t("server-document-deleted").into());
    }

    pub fn apply_reload(&mut self) {
        let Some(read) = self.pending_reload.take() else {
            return;
        };
        let previous = self.document.as_ref().expect("loaded document");
        let selection = previous.editor.selected_uids();
        self.file.views = previous.editor.page_views();
        let mut next = Self::from_document(self.file.clone(), read.document, Some(read.baseline));
        let editor = &mut next.document.as_mut().unwrap().editor;
        if editor.pages.active == previous.editor.pages.active {
            editor.select_layers(editor.layers_for_uids(&selection));
            editor.reveal_selected_layer();
        }
        next.token = self.token;
        next.panels = self.panels.clone();
        next.panel_cache = self.panel_cache.clone();
        next.imported_from = self.imported_from.take();
        *self = next;
    }

    pub async fn import(path: PathBuf, directory: &Path) -> Result<Self> {
        let title = path
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let (snapshot, _) = load(path.clone(), None).await?;
        let mut document = crate::storage::work(move || snapshot.into_document()).await??;
        #[cfg(target_family = "wasm")]
        crate::media::Images::prepare_posters(document.first_page(), None).await;
        document.id = Uuid::new_v4().to_string();
        let file = recent(directory, &document.id, title);
        let mut tab = Self::from_document(file, document, None);
        tab.imported_from = Some(path);
        Ok(tab)
    }

    pub(crate) fn from_document(
        file: Recent,
        document: Document<Asset>,
        baseline: Option<Arc<[u8]>>,
    ) -> Self {
        let (id, editor) = Canvas::open_with_views(document, file.views.clone());
        let saved = editor.history.borrow().revision();
        Self {
            document: Some(Box::new(OpenDocument {
                editor,
                synced: None,
                grids: Default::default(),
                id,
                saved,
                baseline,
            })),
            ..Self::restored(file)
        }
    }

    pub fn matches_path(&self, path: &Path) -> bool {
        self.file.path == path || self.imported_from.as_deref() == Some(path)
    }

    #[cfg(any(unix, windows))]
    pub fn document_id(&self) -> &str {
        self.document
            .as_ref()
            .map(|doc| doc.id.as_str())
            .or_else(|| self.file.path.file_stem()?.to_str())
            .unwrap_or_default()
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
            // A different window can rename the file while this one is saving.
            self.file.title.clone_from(&recent.title);
            recent.clone_from(&self.file);
        }
    }

    pub fn dirty(&self) -> bool {
        self.document.as_ref().is_some_and(|doc| {
            doc.baseline.is_none() || doc.editor.history.borrow().revision() != doc.saved
        })
    }

    // Cancelling a live preview or undoing a change advances the history
    // revision too. Only compare content on a concurrent remote replacement.
    pub fn has_local_edits(&mut self, shaper: &solor::TextShaper) -> bool {
        if !self.dirty() {
            return false;
        }
        if let Ok(save) = self.snapshot(shaper)
            && save.unchanged()
        {
            self.document.as_mut().expect("loaded document").saved = save.revision;
            return false;
        }
        true
    }

    pub fn recover_local(&mut self, directory: &Path) {
        self.pending_reload = None;
        self.deleted = false;
        let doc = self.document.as_mut().expect("dirty document");
        doc.id = Uuid::new_v4().to_string();
        doc.baseline = None;
        self.file = recent(
            directory,
            &doc.id,
            message("copy-name", &[("name", self.file.title.clone())]),
        );
        self.imported_from = None;
        self.error = None;
        #[cfg(any(unix, windows))]
        {
            self.agent = Default::default();
        }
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

pub struct Read {
    document: Document<Asset>,
    baseline: Arc<[u8]>,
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

fn check_id(path: &Path, id: &str) -> Result<()> {
    anyhow::ensure!(
        path.file_stem().and_then(|s| s.to_str()) == Some(id),
        "Document ID does not match its file name"
    );
    Ok(())
}

fn archive(path: &Path) -> Result<(Reader, rovar_storage::fs::Metadata)> {
    #[cfg(not(target_family = "wasm"))]
    let (file, metadata) = solor_io::open_regular_file(path)?;
    #[cfg(target_family = "wasm")]
    let (file, metadata) = {
        let file = rovar_storage::fs::File::open(path)?;
        let metadata = file.metadata()?;
        (file, metadata)
    };
    Ok((Reader::from_file(file)?, metadata))
}

pub fn reader(path: &Path) -> Result<Reader> {
    archive(path).map(|(reader, _)| reader)
}

/// Recover the index without decoding pages, assets or previews at startup.
pub fn recover(path: PathBuf) -> Result<Recent> {
    let (reader, metadata) = archive(&path)?;
    check_id(
        &path,
        manifest::<rovar_core::paint::ColorStyle>(&reader)?.id(),
    )?;
    let modified = metadata.modified()?.duration_since(UNIX_EPOCH)?;
    let created = metadata
        .created()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .unwrap_or(modified);
    Ok(Recent {
        path,
        title: String::new(),
        created: created.as_millis() as u64,
        modified: modified.as_secs(),
        views: Default::default(),
        preview: None,
    })
}

pub async fn load_component(path: PathBuf) -> Result<Document<Asset>> {
    let (snapshot, _) = load(path, None).await?;
    crate::storage::work(move || snapshot.into_document()).await?
}

fn read_snapshot(reader: &Reader) -> Result<Loaded<Asset>> {
    Loaded::read(reader, deferred_asset)
}

fn deferred_asset(
    media: &rovar_core::document::Media,
    hash: &str,
    block: rovar_format::BlockHandle,
) -> Asset {
    FileAsset::deferred(
        media.name.clone().into(),
        Arc::new(crate::media::Source::Block(block)),
        hash.into(),
        media.size,
    )
}

pub(crate) fn preview_page(path: &Path, page: &str) -> Result<rovar_core::document::Page<Asset>> {
    rovar_core::document::Page::read_preview(&reader(path)?, page, deferred_asset)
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
    if crate::storage::file(&path).metadata().await.is_ok() {
        return Ok(Some(name));
    }
    let png = crate::storage::work(move || transparent_cover(&reader)).await??;
    Ok(cache_preview(path, name, &png).await)
}

pub async fn recover_preview(path: PathBuf, directory: &Path) -> Result<Option<String>> {
    let cover = crate::storage::work(move || reader(&path).map(cover_source)).await??;
    cached_cover(cover, directory).await
}

async fn load(path: PathBuf, cache: Option<&Path>) -> Result<(Loaded<Asset>, Option<String>)> {
    let with_cover = cache.is_some();
    let (snapshot, cover) = crate::storage::work(move || -> Result<_> {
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

pub fn merge(base: &[u8], local: &[u8], remote: &[u8]) -> Result<Vec<u8>> {
    rovar_sync::assemble(base, local, remote, read_snapshot, |path, snapshot| {
        write_archive(snapshot, &mut Writer::create(path)?, None)?;
        Ok(())
    })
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
    fn unchanged(&self) -> bool {
        self.expected.as_deref() == Some(&self.snapshot.json)
    }

    pub async fn write(self, directory: &Path) -> Result<Self> {
        if self.unchanged() {
            return Ok(self);
        }
        let (mut saved, preview) = crate::storage::work(move || -> Result<_> {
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
                if crate::storage::file(&path).metadata().await.is_ok() {
                    Some(name)
                } else {
                    cache_preview(path, name, &png).await
                }
            }
            None => None,
        };
        Ok(saved)
    }
    #[cfg(target_family = "wasm")]
    pub async fn export(self, _root: PathBuf, name: PathBuf) -> Result<()> {
        let output = rovar_storage::tempfile::NamedTempFile::new()?.into_temp_path();
        rovar_format::write_atomic(&output, |writer| {
            write_archive(&self.snapshot, writer, None)
        })?;
        let bytes = crate::storage::file(&*output).read().await?;
        solor_io::web::download_file(&name.to_string_lossy(), &bytes)
    }

    #[cfg(not(target_family = "wasm"))]
    pub async fn export(self, root: PathBuf, destination: PathBuf) -> Result<()> {
        let outside_workspace = rovar_i18n::t("export-outside-workspace");
        crate::storage::work(move || {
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
