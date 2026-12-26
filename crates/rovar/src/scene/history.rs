use crate::asset::FileAsset;
pub(crate) use rovar_core::history::{Group, PaintTarget, SavedText};
use std::{cell::RefCell, rc::Rc, sync::Arc};

pub(crate) type PageEdit = rovar_core::history::PageEdit<Arc<FileAsset>>;
pub(crate) type SavedPage = rovar_core::history::SavedPage<Arc<FileAsset>>;
pub(crate) type Change = rovar_core::history::Change<Arc<FileAsset>>;
pub(crate) type History = rovar_core::history::History<Change, Group>;
pub(crate) type SharedHistory = Rc<RefCell<History>>;
