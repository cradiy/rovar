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

#[derive(Clone)]
pub(crate) struct AssetSource {
    pub hash: String,
    pub name: String,
    pub path: Arc<crate::asset::Source>,
    pub size: [u32; 2],
}

pub(crate) struct Loaded {
    pub json: Vec<u8>,
    pub needs_upgrade: bool,
    pub assets: BTreeMap<String, Arc<crate::asset::FileAsset>>,
}

impl Loaded {
    pub fn into_document(self) -> Result<Document> {
        let mut document = Document::decode(&self.json)?;
        for page in document
            .pages
            .iter_mut()
            .chain(document.components.values_mut().map(|c| &mut c.page))
        {
            for fill in page
                .boards
                .iter_mut()
                .flat_map(|b| &mut b.fill_layers)
                .chain(page.shapes.iter_mut().flat_map(|s| &mut s.fill_layers))
            {
                if let Some(hash) = &fill.image_hash {
                    fill.image_fill.asset = Some(
                        self.assets
                            .get(hash)
                            .context("Missing paint image")?
                            .clone(),
                    );
                }
            }
            for use_ in &page.assets {
                let asset = self
                    .assets
                    .get(&use_.hash)
                    .ok_or_else(|| anyhow::anyhow!("Missing asset"))?
                    .clone();
                if use_.fill {
                    if let Some(board) = page.boards.iter_mut().find(|b| b.id == use_.object) {
                        board.image_fill.asset = Some(asset);
                    } else if let Some(shape) = page.shapes.iter_mut().find(|s| s.id == use_.object)
                    {
                        shape.image_fill.asset = Some(asset);
                    }
                } else if let Some(shape) = page.shapes.iter_mut().find(|s| s.id == use_.object) {
                    shape.asset = Some(asset);
                }
            }
            for interaction in page.hierarchy.interactions.values_mut() {
                for action in [&mut interaction.click, &mut interaction.hover]
                    .into_iter()
                    .flatten()
                    .flat_map(|action| action.steps_mut())
                {
                    if let crate::scene::presentation::Action::SetProperty { property, .. } = action
                        && let Some(paint) = property.paint_mut()
                        && let Some(hash) = &paint.image_hash
                    {
                        paint.image.asset = Some(
                            self.assets
                                .get(hash)
                                .ok_or_else(|| anyhow::anyhow!("Missing action image"))?
                                .clone(),
                        );
                    }
                }
            }
        }
        Ok(document)
    }
}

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
        .map(|asset| AssetSource {
            hash: asset.hash.clone(),
            name: asset.name(),
            path: asset.source.clone(),
            size: [asset.width, asset.height],
        })
        .collect();
    rovar_storage::fs::create_dir_all(directory)?;
    let path = directory.join(format!("{}.rovar", document.id));
    save_as(&path, &loaded.json, &assets, text_system)?;
    Ok((load(&path)?, path))
}
