use super::{Section, frames::Board, state::Device};
use crate::{app::Studio, storage::Library};
use rovar_core::session::{FileSort, PAGE_SIZE, Recent, Session, folders::Folder};
use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};
use uuid::Uuid;

#[derive(Clone)]
pub(super) struct FolderCard {
    pub folder: Folder,
    pub count: usize,
    pub covers: Vec<String>,
}

#[derive(Clone)]
pub(super) enum Card {
    Folder(FolderCard),
    Project(Recent, Option<usize>),
    Board(Recent, Board, Option<solor::ImageAsset>),
}

impl Card {
    pub fn same(&self, other: &Self) -> bool {
        let same = |a: &Recent, b: &Recent| {
            a.path == b.path
                && a.title == b.title
                && a.modified == b.modified
                && a.preview == b.preview
        };
        match (self, other) {
            (Self::Project(a, n), Self::Project(b, m)) => n == m && same(a, b),
            (Self::Board(a, x, first), Self::Board(b, y, second)) => {
                x == y && first == second && same(a, b)
            }
            (Self::Folder(a), Self::Folder(b)) => {
                a.folder.id == b.folder.id
                    && a.folder.name == b.folder.name
                    && a.count == b.count
                    && a.covers == b.covers
            }
            _ => false,
        }
    }
}

#[derive(Clone, PartialEq)]
pub(super) struct Crumb {
    pub id: Uuid,
    pub name: String,
}

pub(super) struct Listing {
    pub section: Section,
    pub cards: Vec<Card>,
    pub trail: Vec<Crumb>,
    pub page: usize,
    pub total: usize,
    pub probe: Option<super::frames::Probe>,
}

#[derive(Clone, PartialEq)]
pub(super) enum Target {
    Project(PathBuf),
    Folder(Uuid),
}

struct PageRequest<'a> {
    number: usize,
    size: usize,
    sort: FileSort,
    reveal: Option<&'a Target>,
}

impl Library {
    pub(crate) fn in_workspace(&self, path: &Path, source: Option<&str>) -> bool {
        let engine = self.servers.read();
        let link = engine.link(path);
        link.is_none_or(|l| !l.object.deleted) && link.map(|l| l.connection.as_str()) == source
    }
}

impl Listing {
    pub fn load(
        studio: &Studio,
        section: Section,
        query: &str,
        sort: FileSort,
        page: usize,
        device: Device,
        reveal: Option<&Target>,
    ) -> Self {
        let library = &studio.library;
        let session = library.session.borrow();
        let source = studio.source_id();
        let index = library.frame_index.borrow();
        Self::collect(
            &session,
            (device != Device::Desktop).then_some(&index),
            |path| library.in_workspace(path, source),
            source,
            section,
            query,
            PageRequest {
                number: page,
                size: section.page_size(device == Device::Phone),
                sort,
                reveal,
            },
        )
    }

    fn collect(
        session: &Session,
        index: Option<&super::frames::Index>,
        in_workspace: impl FnMut(&Path) -> bool,
        source: Option<&str>,
        mut section: Section,
        query: &str,
        request: PageRequest<'_>,
    ) -> Self {
        let folders = &session.folders;
        let search = query.trim().to_lowercase();
        if section
            .folder()
            .is_some_and(|id| folders.get(source, id).is_none())
        {
            section = Section::ROOT;
        }
        let parent = section.folder();
        let trail = folders
            .trail(source, parent)
            .into_iter()
            .map(|folder| Crumb {
                id: folder.id,
                name: folder.name.clone(),
            })
            .collect();
        let matches = |s: &str| search.is_empty() || s.to_lowercase().contains(&search);
        let mut rows = Vec::new();
        let mut probe = None;
        enum Entry<'a> {
            Folder(&'a Folder),
            Project(&'a Recent, Option<usize>),
            Board(&'a Recent, &'a Board),
        }
        let mut visible = BTreeSet::new();
        let mut stats = BTreeMap::<Uuid, (usize, Vec<&String>)>::new();
        let branch = if let Some(id) = parent.filter(|_| !search.is_empty()) {
            let mut children = BTreeMap::<Uuid, Vec<Uuid>>::new();
            for f in folders.iter(source) {
                if let Some(parent) = f.parent {
                    children.entry(parent).or_default().push(f.id);
                }
            }
            let mut branch = BTreeSet::new();
            let mut pending = vec![id];
            while let Some(folder) = pending.pop() {
                if branch.insert(folder)
                    && let Some(items) = children.remove(&folder)
                {
                    pending.extend(items);
                }
            }
            Some(branch)
        } else {
            None
        };
        let within = |id: Option<Uuid>| {
            id == parent
                || (!search.is_empty()
                    && branch
                        .as_ref()
                        .is_none_or(|ids| id.is_some_and(|i| ids.contains(&i))))
        };
        if matches!(section, Section::Files(_)) {
            let mut children = Vec::new();
            for f in folders.iter(source) {
                visible.insert(f.id);
                if let Some(id) = f.parent {
                    stats.entry(id).or_default().0 += 1;
                }
                // Search a whole branch, while browsing shows direct children only.
                if matches(&f.name) && within(f.parent) {
                    children.push(f);
                }
            }
            match request.sort {
                FileSort::NameAscending => children.sort_by_cached_key(|f| f.name.to_lowercase()),
                FileSort::NameDescending => {
                    children.sort_by_cached_key(|f| Reverse(f.name.to_lowercase()))
                }
                _ => {}
            }
            rows.extend(children.into_iter().map(Entry::Folder));
        }
        let files = session.matching("", section != Section::Recent, request.sort, in_workspace);
        for file in files {
            let boards = index.and_then(|index| index.boards(file));
            if section == Section::Frames
                && let Some(index) = index
            {
                index.request(file, &mut probe);
                for board in boards.unwrap_or_default() {
                    if matches(&file.title) || matches(&board.name) || matches(&board.page_name) {
                        rows.push(Entry::Board(file, board));
                    }
                }
                continue;
            }
            if matches!(section, Section::Files(_)) {
                let folder = folders
                    .parent_of(&file.path)
                    .filter(|id| visible.contains(id));
                if let Some(id) = folder {
                    let (count, covers) = stats.entry(id).or_default();
                    *count += 1;
                    if covers.len() < 2
                        && let Some(cover) = &file.preview
                    {
                        covers.push(cover);
                    }
                }
                if !within(folder) {
                    continue;
                }
            }
            if !search.is_empty()
                && let Some(index) = index
            {
                index.request(file, &mut probe);
            }
            if matches(&file.title)
                || boards.is_some_and(|items| {
                    items
                        .iter()
                        .any(|b| matches(&b.name) || matches(&b.page_name))
                })
            {
                rows.push(Entry::Project(file, boards.map(<[Board]>::len)));
            }
        }
        let total = rows.len();
        let size = request.size;
        // A moved item can land on any page of the destination's current sort.
        let page = request
            .reveal
            .and_then(|target| {
                rows.iter().position(|entry| match (target, entry) {
                    (Target::Project(path), Entry::Project(file, _)) => *path == file.path,
                    (Target::Folder(id), Entry::Folder(folder)) => *id == folder.id,
                    _ => false,
                })
            })
            .map_or_else(
                || request.number.min(total.div_ceil(size).saturating_sub(1)),
                |index| index / size,
            );
        let cards = rows
            .into_iter()
            .skip(page * size)
            .take(size)
            .map(|item| match item {
                Entry::Folder(f) => {
                    let (count, covers) = stats.remove(&f.id).unwrap_or_default();
                    Card::Folder(FolderCard {
                        folder: f.clone(),
                        count,
                        covers: covers.into_iter().cloned().collect(),
                    })
                }
                Entry::Project(file, count) => {
                    if let Some(index) = index {
                        index.request(file, &mut probe);
                    }
                    Card::Project(file.clone(), count)
                }
                Entry::Board(file, board) => Card::Board(
                    file.clone(),
                    board.clone(),
                    index.and_then(|i| i.cover(file, board, &mut probe)),
                ),
            })
            .collect();
        Self {
            section,
            trail,
            cards,
            page,
            total,
            probe,
        }
    }
}

impl Section {
    pub(super) const fn page_size(self, phone: bool) -> usize {
        match self {
            Self::Frames if !phone => 8,
            _ => PAGE_SIZE,
        }
    }
}

#[cfg(test)]
mod tests;
