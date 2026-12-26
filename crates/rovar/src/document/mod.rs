use crate::scene::artboard::Rect;
#[cfg(test)]
use crate::scene::{layer::Hierarchy, shape::Shape};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::Arc,
};

pub(crate) use rovar_core::export;
pub(crate) mod library;
mod preview;
pub(crate) use preview::cache as cache_document_preview;
pub(crate) use preview::render as render_preview;
#[cfg(test)]
mod tests;

pub(crate) mod identity;
pub(crate) mod merge;
mod storage;
pub(crate) use storage::{cache_preview, load, read_id, save, save_as};

pub(crate) use rovar_core::document::Text;

pub(crate) use rovar_core::document::AssetUse;

pub(crate) type Page = rovar_core::document::Page<std::sync::Arc<crate::asset::FileAsset>>;

pub(crate) type Document = rovar_core::document::Document<Arc<crate::asset::FileAsset>>;

pub(crate) type AssetSource = rovar_core::asset::AssetSource<crate::asset::Source>;
pub(crate) type Loaded = rovar_core::document::Loaded<Arc<crate::asset::FileAsset>>;

pub(crate) fn import(
    source: &Path,
    directory: &Path,
    text_system: &Arc<gpui::TextSystem>,
) -> Result<(Loaded, PathBuf)> {
    let mut loaded = load(source)?;
    let mut document = Document::decode(&loaded.json)?;
    document.id = uuid::Uuid::new_v4().to_string();
    loaded.json = serde_json::to_vec(&document)?;
    let assets: Vec<_> = loaded
        .assets
        .values()
        .map(|asset| asset.source_info())
        .collect();
    rovar_storage::fs::create_dir_all(directory)?;
    let path = directory.join(format!("{}.rovar", document.id));
    save_as(&path, &loaded.json, &assets, text_system)?;
    Ok((load(&path)?, path))
}
