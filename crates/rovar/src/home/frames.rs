use crate::{app::App, document, storage};
use rovar_core::{
    document::{Index as Manifest, METADATA_LIMIT, PageIndex, manifest, objects},
    session::Recent,
};
use solor::{Context, Div, Styled, div};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

#[derive(Clone, PartialEq)]
pub(crate) struct Board {
    pub page: String,
    pub page_name: String,
    pub id: usize,
    pub name: String,
}

#[derive(serde::Deserialize)]
struct BoardHeader {
    id: usize,
    name: String,
    layer: rovar_core::layer::LayerState,
}

// Read only page indices and board headers, never project media or layer trees.
fn read(path: &Path) -> anyhow::Result<Vec<Board>> {
    let reader = document::reader(path)?;
    let mut boards = Vec::new();
    let mut collect =
        |prefix: &str, page: String, page_name: String, ids: &[usize]| -> anyhow::Result<()> {
            for board in objects::<BoardHeader>(&reader, prefix, "board", ids)? {
                if !board.layer.hidden {
                    boards.push(Board {
                        page: page.clone(),
                        page_name: page_name.clone(),
                        id: board.id,
                        name: board.name,
                    });
                }
            }
            Ok(())
        };
    match manifest::<serde::de::IgnoredAny>(&reader)? {
        Manifest::Single(info) => collect("", info.id, "Page 1".into(), &info.boards)?,
        Manifest::Pages(info) => {
            for page in info.pages {
                let prefix = format!("page/{page}");
                let info: PageIndex =
                    serde_json::from_slice(&reader.read(&prefix, METADATA_LIMIT)?)?;
                anyhow::ensure!(info.id == page, "Page index differs from document");
                collect(&format!("{prefix}/"), page, info.name, &info.boards)?;
            }
        }
    }
    Ok(boards)
}

#[derive(Clone, PartialEq)]
pub(super) enum Probe {
    Headers(BTreeMap<PathBuf, u64>),
    Covers {
        path: PathBuf,
        modified: u64,
        page: String,
        ids: std::collections::BTreeSet<usize>,
    },
}

struct Cover {
    path: PathBuf,
    modified: u64,
    page: String,
    id: usize,
    image: Option<solor::ImageAsset>,
}

#[derive(Default)]
pub(crate) struct Index {
    files: BTreeMap<PathBuf, (u64, Option<Vec<Board>>)>,
    covers: std::collections::VecDeque<Cover>,
}

impl Index {
    pub(super) fn record(&mut self, path: PathBuf, modified: u64, boards: Option<Vec<Board>>) {
        self.files.insert(path, (modified, boards));
    }

    pub(crate) fn invalidate(&mut self, path: &Path) {
        self.files.remove(path);
        self.covers.retain(|item| item.path != path);
    }

    pub(super) fn boards(&self, file: &Recent) -> Option<&[Board]> {
        let (modified, boards) = self.files.get(&file.path)?;
        (*modified == file.modified)
            .then_some(boards.as_deref())
            .flatten()
    }

    pub(super) fn request(&self, file: &Recent, job: &mut Option<Probe>) {
        // Limit each task, especially on Web where I/O shares the UI thread.
        const BATCH: usize = if cfg!(target_family = "wasm") { 4 } else { 32 };
        if self
            .files
            .get(&file.path)
            .is_some_and(|(modified, _)| *modified == file.modified)
        {
            return;
        }
        if let Probe::Headers(files) = job.get_or_insert_with(|| Probe::Headers(BTreeMap::new()))
            && files.len() < BATCH
        {
            files.insert(file.path.clone(), file.modified);
        }
    }

    pub(super) fn cover(
        &self,
        file: &Recent,
        board: &Board,
        job: &mut Option<Probe>,
    ) -> Option<solor::ImageAsset> {
        if let Some(cover) = self.covers.iter().find(|item| {
            item.path == file.path
                && item.modified == file.modified
                && item.page == board.page
                && item.id == board.id
        }) {
            return cover.image.clone();
        }
        if let Probe::Covers {
            path, page, ids, ..
        } = job.get_or_insert_with(|| Probe::Covers {
            path: file.path.clone(),
            modified: file.modified,
            page: board.page.clone(),
            ids: Default::default(),
        }) && *path == file.path
            && *page == board.page
        {
            ids.insert(board.id);
        }
        None
    }
}

pub(super) fn probe(app: App, cx: &mut Context<'_>, job: Probe) -> Div {
    let index = cx
        .read(app.state)
        .expect("workspace")
        .library
        .frame_index
        .clone();
    cx.spawn(move |cx| async move {
        match job {
            Probe::Headers(files) => {
                let results = storage::work(move || {
                    files
                        .into_iter()
                        .map(|(path, modified)| {
                            let boards = read(&path)
                                .inspect_err(|error| {
                                    log::debug!(
                                        "Could not index boards for {}: {error:#}",
                                        path.display()
                                    );
                                })
                                .ok();
                            (path, modified, boards)
                        })
                        .collect::<Vec<_>>()
                })
                .await?;
                let mut index = index.borrow_mut();
                for (path, modified, boards) in results {
                    index.record(path, modified, boards);
                }
            }
            Probe::Covers {
                path,
                modified,
                page,
                ids,
            } => {
                let source = path.clone();
                let page_id = page.clone();
                #[cfg(target_family = "wasm")]
                let preview = {
                    let result = document::preview_page(&source, &page_id);
                    if let Ok(page) = &result {
                        crate::media::Images::prepare_posters(page, Some(&ids)).await;
                    }
                    result
                };
                let (ids, images) = storage::work(move || {
                    #[cfg(not(target_family = "wasm"))]
                    let preview = document::preview_page(&source, &page_id);
                    let images =
                        preview.and_then(|page| crate::canvas::render::board_previews(page, &ids));
                    (ids, images)
                })
                .await?;
                let mut images = images.unwrap_or_else(|error| {
                    log::debug!(
                        "Could not render board previews for {}: {error:#}",
                        path.display()
                    );
                    BTreeMap::new()
                });
                let mut index = index.borrow_mut();
                for id in ids {
                    index.covers.push_back(Cover {
                        path: path.clone(),
                        modified,
                        page: page.clone(),
                        id,
                        image: images.remove(&id),
                    });
                }
                // Four result pages, less than 5 MiB of decoded pixels.
                while index.covers.len() > 32 {
                    index.covers.pop_front();
                }
            }
        }
        app.home.refresh_catalog(app.state, &cx)
    });
    div().absolute()
}

#[cfg(all(test, not(target_family = "wasm")))]
mod tests {
    use super::*;
    use crate::document::{Asset, Canvas};
    use rovar_core::{
        document::{Document, Page},
        geometry::Rect,
    };
    use rovar_format::Writer;

    #[test]
    fn archived_frames_respect_page_identity_and_visibility() -> anyhow::Result<()> {
        let doc = Document::single(Page::<Asset>::empty("Draft".into()));
        let (_, mut editor) = Canvas::open_document(doc);
        let rect = Rect {
            x: 0.,
            y: 0.,
            width: 320.,
            height: 640.,
        };
        editor.add_artboard(rect, "Private".into());
        let mut first = editor.capture_page(|text| text);
        first.boards[0].layer.hidden = true;
        let mut second = first.clone();
        second.id = uuid::Uuid::new_v4().to_string();
        second.name = "Release".into();
        second.boards[0].name = "Welcome".into();
        second.boards[0].layer.hidden = false;
        let mut doc = Document::single(first);
        doc.pages.push(second);
        let path = rovar_storage::tempfile::NamedTempFile::new()?.into_temp_path();
        let mut writer = Writer::create(&path)?;
        Document::<Asset>::write_archive::<(), std::io::Empty>(
            &mut writer,
            &serde_json::to_vec(&doc)?,
            None,
            &[],
            |_| unreachable!(),
            |_| None,
        )?;
        drop(writer);
        let frames = read(&path)?;
        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0].page, doc.pages[1].id);
        assert_eq!(frames[0].page_name, "Release");
        let page = document::preview_page(&path, &frames[0].page)?;
        assert_eq!(page.boards[0].name, "Welcome");
        assert!(document::preview_page(&path, "missing").is_err());
        Ok(())
    }
}
