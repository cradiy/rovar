//! Session metadata is kept separate from the document contents and media.
use crate::pages::PageViews;
use serde::{Deserialize, Serialize};
use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

pub mod folders;

#[derive(Clone, Serialize, Deserialize)]
pub struct Recent {
    pub path: PathBuf,
    pub title: String,
    pub created: u64,
    pub modified: u64,
    #[serde(default)]
    pub views: PageViews,
    pub preview: Option<String>,
}

#[derive(Default, Serialize, Deserialize)]
pub struct Session {
    pub recent: Vec<Recent>,
    #[serde(default, skip_serializing_if = "folders::Folders::is_empty")]
    pub folders: folders::Folders,
    #[serde(skip)]
    pub removed_recent: BTreeSet<PathBuf>,
    pub open: Vec<PathBuf>,
    #[serde(skip)]
    pub windows: BTreeMap<u64, Vec<PathBuf>>,
}

impl Session {
    pub fn decode(
        bytes: &[u8],
        mut is_internal: impl FnMut(&Path) -> bool,
    ) -> serde_json::Result<Self> {
        let mut session: Self = serde_json::from_slice(bytes)?;
        session.recent.retain(|file| is_internal(&file.path));
        session.open.retain(|path| is_internal(path));
        session.folders.retain_files(is_internal);
        Ok(session)
    }

    pub fn remember(&mut self, file: Recent) {
        self.recent.retain(|item| item.path != file.path);
        self.recent.insert(0, file);
    }

    /// Recovery can refresh previews without disturbing titles, page views or recent order.
    pub fn recover(&mut self, mut file: Recent, title: impl FnOnce() -> String) -> bool {
        if let Some(item) = self.recent.iter_mut().find(|item| item.path == file.path) {
            if item.preview == file.preview {
                return false;
            }
            item.preview = file.preview;
        } else {
            file.title = title();
            self.remember(file);
        }
        true
    }

    pub fn set_window_paths(&mut self, window: u64, paths: Vec<PathBuf>) {
        self.windows.insert(window, paths);
        let mut unique = BTreeSet::new();
        self.open = self
            .windows
            .values()
            .flatten()
            .filter(|path| unique.insert(*path))
            .cloned()
            .collect();
    }

    pub fn open_files(&self) -> impl Iterator<Item = &Recent> {
        self.open
            .iter()
            .filter_map(|path| self.recent.iter().find(|file| file.path == *path))
    }

    pub fn files(
        &self,
        query: &str,
        all: bool,
        sort: FileSort,
        page: usize,
        source_matches: impl FnMut(&Path) -> bool,
    ) -> FilePage {
        let files = self.matching(query, all, sort, source_matches);
        let total = files.len();
        let page = page.min(total.div_ceil(PAGE_SIZE).saturating_sub(1));
        let files = files
            .into_iter()
            .skip(page * PAGE_SIZE)
            .take(PAGE_SIZE)
            .cloned()
            .collect();
        FilePage { files, total, page }
    }

    pub fn matching(
        &self,
        query: &str,
        all: bool,
        sort: FileSort,
        mut source_matches: impl FnMut(&Path) -> bool,
    ) -> Vec<&Recent> {
        let search = query.to_lowercase();
        let mut files: Vec<_> = self
            .recent
            .iter()
            .filter(|file| {
                source_matches(&file.path)
                    && (all || !self.removed_recent.contains(&file.path))
                    && (search.is_empty() || file.title.to_lowercase().contains(&search))
            })
            .collect();
        let sort = if all { sort } else { FileSort::ModifiedNewest };
        sort.sort(&mut files);
        files
    }
}

pub const PAGE_SIZE: usize = 6;
pub struct FilePage {
    pub files: Vec<Recent>,
    pub total: usize,
    pub page: usize,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum FileSort {
    #[default]
    CreatedNewest,
    CreatedOldest,
    ModifiedNewest,
    ModifiedOldest,
    NameAscending,
    NameDescending,
}

impl FileSort {
    fn sort(self, files: &mut [&Recent]) {
        match self {
            Self::CreatedNewest => files.sort_by_key(|f| (Reverse(f.created), &f.path)),
            Self::CreatedOldest => files.sort_by_key(|f| (f.created, &f.path)),
            Self::ModifiedNewest => files.sort_by_key(|f| (Reverse(f.modified), &f.path)),
            Self::ModifiedOldest => files.sort_by_key(|f| (f.modified, &f.path)),
            Self::NameAscending => files.sort_by_cached_key(|f| (f.title.to_lowercase(), &f.path)),
            Self::NameDescending => {
                files.sort_by_cached_key(|f| (Reverse(f.title.to_lowercase()), &f.path))
            }
        }
    }
}
