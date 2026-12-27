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
use solor::{AsyncContext, Signal};
use solor_io::{DirectoryEntryKind, FileHandle};
use std::path::{Path, PathBuf};
use uuid::Uuid;

#[derive(Default)]
pub struct Catalog {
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
pub struct Entry {
    pub id: String,
    pub name: String,
    pub size: [f32; 2],
    pub failed: bool,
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
    async fn run(self, root: PathBuf) -> Result<Vec<Entry>> {
        location(root.clone()).create_dir("components").await?;
        let base = root.join("components");
        let directory = location(base.clone());
        match self {
            Self::Refresh => {}
            Self::Save(name, selection) => {
                solor_io::run_blocking(move || -> Result<()> {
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
                solor_io::run_blocking(move || -> Result<()> {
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
                FileHandle::from_path(path)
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
        solor_io::run_blocking(move || {
            let mut entries = paths
                .into_iter()
                .map(|(id, path)| {
                    let read = || -> Result<LibraryMetadata> {
                        Uuid::parse_str(&id)?;
                        let meta: LibraryMetadata = serde_json::from_slice(
                            &document::reader(&path)?.read("component", 4096)?,
                        )?;
                        meta.validate()?;
                        Ok(meta)
                    };
                    match read() {
                        Ok(meta) => Entry {
                            id,
                            name: meta.name,
                            size: meta.size,
                            failed: false,
                        },
                        Err(error) => {
                            log::warn!("Cannot open component {id}: {error:#}");
                            Entry {
                                id,
                                name: String::new(),
                                size: [0.; 2],
                                failed: true,
                            }
                        }
                    }
                })
                .collect::<Vec<_>>();
            entries.sort_by_cached_key(|e| (e.name.to_lowercase(), e.id.clone()));
            entries
        })
        .await
        .map_err(Into::into)
    }

    pub async fn execute(self, state: Signal<Studio>, cx: &AsyncContext) -> Result<()> {
        let root = cx.read(state, |s| s.library.directory.clone())?;
        let result = self.run(root).await;
        cx.update_in_place(state, |s| {
            s.catalog.busy = false;
            match result {
                Ok(entries) => {
                    s.catalog.entries = entries;
                    s.catalog.ready = true;
                    s.catalog.error.clear();
                }
                Err(error) => {
                    log::warn!("Could not update components: {error:#}");
                    s.catalog.error = format!("{error:#}");
                }
            }
        })
    }
}
