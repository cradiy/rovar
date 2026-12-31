//! Workspace folders organize library records without moving document archives.
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};
use uuid::Uuid;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Folder {
    pub id: Uuid,
    pub name: String,
    pub parent: Option<Uuid>,
    pub source: Option<String>,
    pub color: u8,
}

#[derive(Default, Serialize, Deserialize)]
pub struct Folders {
    entries: Vec<Folder>,
    documents: BTreeMap<PathBuf, Uuid>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FolderError {
    EmptyName,
    Duplicate,
    Missing,
    NotEmpty,
    Cycle,
}

impl Folders {
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub(super) fn retain_files(&mut self, mut keep: impl FnMut(&Path) -> bool) {
        self.documents.retain(|path, _| keep(path));
    }

    pub fn get(&self, source: Option<&str>, id: Uuid) -> Option<&Folder> {
        self.entries
            .iter()
            .find(|f| f.id == id && f.source.as_deref() == source)
    }

    pub fn iter(&self, source: Option<&str>) -> impl Iterator<Item = &Folder> {
        self.entries
            .iter()
            .filter(move |f| f.source.as_deref() == source)
    }

    pub fn parent_of(&self, path: &Path) -> Option<Uuid> {
        self.documents.get(path).copied()
    }

    pub fn forget(&mut self, path: &Path) {
        self.documents.remove(path);
    }

    pub fn trail(&self, source: Option<&str>, mut parent: Option<Uuid>) -> Vec<&Folder> {
        let mut path = Vec::new();
        while let Some(id) = parent {
            let Some(folder) = self.get(source, id) else {
                break;
            };
            if path.len() == self.entries.len() {
                return Vec::new();
            }
            path.push(folder);
            parent = folder.parent;
        }
        path.reverse();
        path
    }

    fn check_destination(
        &self,
        source: Option<&str>,
        parent: Option<Uuid>,
        name: &str,
        except: Option<Uuid>,
    ) -> Result<(), FolderError> {
        if name.is_empty() {
            return Err(FolderError::EmptyName);
        }
        if parent.is_some_and(|id| self.get(source, id).is_none()) {
            return Err(FolderError::Missing);
        }
        let key = name.to_lowercase();
        if self
            .iter(source)
            .any(|f| Some(f.id) != except && f.parent == parent && f.name.to_lowercase() == key)
        {
            return Err(FolderError::Duplicate);
        }
        Ok(())
    }

    pub fn create(
        &mut self,
        source: Option<&str>,
        parent: Option<Uuid>,
        name: &str,
    ) -> Result<Uuid, FolderError> {
        let name = name.trim();
        self.check_destination(source, parent, name, None)?;
        let id = Uuid::new_v4();
        let color = (self.iter(source).count() % 5) as u8;
        self.entries.push(Folder {
            id,
            source: source.map(str::to_owned),
            parent,
            name: name.to_owned(),
            color,
        });
        Ok(id)
    }

    pub fn rename(
        &mut self,
        source: Option<&str>,
        id: Uuid,
        name: &str,
    ) -> Result<(), FolderError> {
        let name = name.trim();
        let folder = self.get(source, id).ok_or(FolderError::Missing)?;
        self.check_destination(source, folder.parent, name, Some(id))?;
        self.entries.iter_mut().find(|f| f.id == id).unwrap().name = name.to_owned();
        Ok(())
    }

    pub fn move_folder(
        &mut self,
        source: Option<&str>,
        id: Uuid,
        parent: Option<Uuid>,
    ) -> Result<(), FolderError> {
        let folder = self.get(source, id).ok_or(FolderError::Missing)?;
        self.check_destination(source, parent, &folder.name, Some(id))?;
        if self.trail(source, parent).iter().any(|f| f.id == id) {
            return Err(FolderError::Cycle);
        }
        self.entries.iter_mut().find(|f| f.id == id).unwrap().parent = parent;
        Ok(())
    }

    pub fn move_file(
        &mut self,
        source: Option<&str>,
        path: &Path,
        parent: Option<Uuid>,
    ) -> Result<(), FolderError> {
        if let Some(id) = parent {
            self.get(source, id).ok_or(FolderError::Missing)?;
            self.documents.insert(path.to_owned(), id);
        } else {
            self.forget(path);
        }
        Ok(())
    }

    pub fn has_items(&self, id: Uuid) -> bool {
        self.entries.iter().any(|f| f.parent == Some(id))
            || self.documents.values().any(|folder| *folder == id)
    }

    pub fn remove_empty(&mut self, source: Option<&str>, id: Uuid) -> Result<(), FolderError> {
        self.get(source, id).ok_or(FolderError::Missing)?;
        if self.has_items(id) {
            return Err(FolderError::NotEmpty);
        }
        self.entries.retain(|f| f.id != id);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::Session;

    #[test]
    fn moving_a_branch_preserves_documents_and_workspace_boundaries() {
        let mut folders = Folders::default();
        let a = folders.create(None, None, "  Projects  ").unwrap();
        let b = folders.create(None, Some(a), "Art").unwrap();
        let c = folders.create(None, None, "Design").unwrap();
        let other = folders.create(Some("team"), None, "Projects").unwrap();
        assert_eq!(
            folders.create(None, None, "projects"),
            Err(FolderError::Duplicate)
        );
        assert_eq!(
            folders.move_folder(None, a, Some(b)),
            Err(FolderError::Cycle)
        );
        assert_eq!(
            folders.rename(None, other, "Remote"),
            Err(FolderError::Missing)
        );
        let file = Path::new("unchanged.rovar");
        folders.move_file(None, file, Some(b)).unwrap();
        assert_eq!(
            folders.move_file(None, file, Some(other)),
            Err(FolderError::Missing)
        );
        folders.move_folder(None, b, Some(c)).unwrap();
        folders.remove_empty(None, a).unwrap();
        assert_eq!(folders.parent_of(file), Some(b));
        assert_eq!(folders.trail(None, Some(b))[0].id, c);
        assert_eq!(folders.remove_empty(None, b), Err(FolderError::NotEmpty));
        assert_eq!(folders.remove_empty(None, c), Err(FolderError::NotEmpty));
    }

    #[test]
    fn old_session_and_missing_archives_do_not_leave_invisible_members() {
        let mut session = Session::decode(br#"{"recent":[],"open":[]}"#, |_| true).unwrap();
        let id = session.folders.create(None, None, "移动应用").unwrap();
        let path = Path::new("example.rovar");
        session.folders.move_file(None, path, Some(id)).unwrap();
        let data = serde_json::to_vec(&session).unwrap();
        let mut restored = Session::decode(&data, |_| true).unwrap();
        assert_eq!(restored.folders.parent_of(path), Some(id));
        restored.folders.move_file(None, path, None).unwrap();
        assert_eq!(restored.folders.parent_of(path), None);
        let mut missing = Session::decode(&data, |_| false).unwrap();
        missing.folders.remove_empty(None, id).unwrap();
    }
}
