use crate::{
    app::Studio,
    document::{self, Asset},
    storage::{delete_file, location},
};
use anyhow::{Result, ensure};
use rovar_core::{
    components::{LibraryMetadata, LibrarySelection},
    document::Document,
};
use rovar_format::Writer;
use rovar_sync::library::Entry;
use solor_io::DirectoryEntryKind;
use std::path::{Path, PathBuf};
use uuid::Uuid;

#[derive(Default)]
pub struct Catalog {
    pub origin: Option<Origin>,
    pub colors: Option<rovar_core::paint::Palette>,
    pub palette_revision: u64,
    pub entries: Vec<Entry>,
    pub ready: bool,
    pub busy: bool,
    pub error: String,
}

impl Catalog {
    pub fn entry(&self, id: &str) -> Option<&Entry> {
        self.entries.iter().find(|entry| entry.id == id)
    }
}

#[derive(Clone, PartialEq)]
pub struct Origin {
    pub root: PathBuf,
    pub session: Option<(String, u64)>,
}

impl Origin {
    pub fn active(s: &Studio) -> Option<Self> {
        let tab = s.tab()?;
        let engine = s.library.servers.read();
        if let Some(link) = engine.link(&tab.file.path) {
            let c = engine
                .connection(&link.connection)
                .filter(|c| c.authenticated)?;
            return Some(Self {
                root: engine.library_root(&c.id),
                session: Some((c.id.clone(), c.generation)),
            });
        }
        Some(Self {
            root: s.library.directory.clone(),
            session: None,
        })
    }

    pub fn available(&self, registry: &crate::servers::Registry) -> bool {
        self.session.as_ref().is_none_or(|(id, generation)| {
            registry
                .read()
                .connection(id)
                .is_some_and(|c| c.authenticated && c.generation == *generation)
        })
    }
}

pub enum Task {
    Refresh,
    Save(String, Box<LibrarySelection<Asset>>),
    Rename(String, String),
    Delete(String),
    RemoveFailed(String),
}

pub fn file(directory: &Path, id: &str) -> PathBuf {
    directory.join("components").join(format!("{id}.rovar"))
}

impl Task {
    pub async fn run(self, source: &Origin) -> Result<Vec<Entry>> {
        let root = source.root.clone();
        let synchronize = source.session.is_some();
        location(root.clone()).create_dir("components").await?;
        let base = root.join("components");
        let directory = location(base.clone());
        match self {
            Self::Refresh => {}
            Self::Save(name, selection) => {
                crate::storage::work(move || -> Result<()> {
                    let metadata = LibraryMetadata {
                        name,
                        size: selection.size,
                    };
                    metadata.validate()?;
                    let doc = Document::single(selection.page);
                    let path = file(&root, &doc.id);
                    let snapshot = doc.into_snapshot()?;
                    rovar_format::write_atomic(&path, |writer| {
                        document::write_archive(&snapshot, writer, None)?;
                        writer.put_bytes("component", "json", &serde_json::to_vec(&metadata)?)?;
                        writer.commit()
                    })
                })
                .await??;
            }
            Self::Rename(id, name) => {
                crate::storage::work(move || -> Result<()> {
                    Uuid::parse_str(&id)?;
                    let mut writer = Writer::open(file(&root, &id))?;
                    let mut metadata: LibraryMetadata =
                        serde_json::from_slice(&writer.snapshot().read("component", 4096)?)?;
                    metadata.name = name;
                    metadata.validate()?;
                    writer.put_bytes("component", "json", &serde_json::to_vec(&metadata)?)?;
                    writer.commit()
                })
                .await??;
            }
            Self::Delete(id) => {
                Uuid::parse_str(&id)?;
                delete_file(&file(&root, &id)).await?;
            }
            Self::RemoveFailed(id) => {
                directory.create_dir("removed").await?;
                let removed = location(base.join("removed"));
                let path = file(&root, &id);
                ensure!(
                    path.parent() == Some(root.join("components").as_path()),
                    "Invalid component path"
                );
                crate::storage::file(path)
                    .move_to(
                        &removed,
                        format!("{}.rovar", Uuid::new_v4()),
                        Default::default(),
                    )
                    .await?;
            }
        }
        let paths: Vec<_> = directory
            .read_dir("")
            .await?
            .into_iter()
            .filter(|entry| entry.kind == DirectoryEntryKind::File)
            .filter_map(|entry| {
                let name = entry.name.into_string().ok()?;
                Some((name.strip_suffix(".rovar")?.to_owned(), base.join(name)))
            })
            .collect();
        crate::storage::work(move || {
            let mut entries = paths
                .into_iter()
                .map(|(id, path)| {
                    let entry = Entry::scan(id, path, synchronize, |_| Ok(None));
                    if let Some(error) = &entry.error {
                        log::warn!("Cannot open component {}: {error}", entry.id);
                    }
                    entry
                })
                .collect::<Vec<_>>();
            entries.sort_by_cached_key(|e| (e.name.to_lowercase(), e.id.clone()));
            entries
        })
        .await
        .map_err(Into::into)
    }
}
