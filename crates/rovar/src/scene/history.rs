use crate::asset::FileAsset;
pub(crate) use rovar_core::history::{Group, PaintTarget, SavedText};
use std::sync::Arc;

pub(crate) type PageEdit = rovar_core::history::PageEdit<Arc<FileAsset>>;
pub(crate) type SavedPage = rovar_core::history::SavedPage<Arc<FileAsset>>;
pub(crate) type Change = rovar_core::history::Change<Arc<FileAsset>>;
pub(crate) type SharedHistory = rovar_core::editor::SharedHistory<Arc<FileAsset>>;
