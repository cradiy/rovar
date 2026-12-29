use super::{AssetUse, Document, Loaded, Page};
use crate::{
    asset::{AssetSource, FileAsset},
    components,
    paint::styles,
    presentation::paint::ImageAsset,
};
use std::{collections::BTreeMap, sync::Arc};

impl<A: ImageAsset> Page<A> {
    /// Primary paints and media use the page index. Extra fills and actions
    /// carry their hashes on the paint itself.
    pub fn refresh_asset_index(&mut self) {
        self.assets.clear();
        let mut add = |object, fill, asset: &Option<A>| {
            if let Some(asset) = asset {
                self.assets.push(AssetUse {
                    object,
                    fill,
                    hash: asset.hash().to_owned(),
                });
            }
        };
        for board in &self.boards {
            add(board.id, true, &board.image_fill.asset);
        }
        for shape in &self.shapes {
            add(shape.id, false, &shape.asset);
            add(shape.id, true, &shape.image_fill.asset);
        }
    }
}

impl<S, C> Page<Arc<FileAsset<S, C>>> {
    pub fn sources(&self) -> Vec<AssetSource<S>> {
        self.media()
            .map(|a| (a.hash.as_str(), a))
            .collect::<BTreeMap<_, _>>()
            .into_values()
            .map(|a| a.source_info())
            .collect()
    }
}

impl<A: Clone + ImageAsset + PartialEq> Document<A> {
    /// Use the same resolved document and asset set for saving and window transfers.
    pub fn into_snapshot(mut self) -> anyhow::Result<Loaded<A>> {
        components::synchronize(&mut self.pages, &mut self.components)?;
        let mut assets = BTreeMap::new();
        for page in self
            .pages
            .iter_mut()
            .chain(self.components.values_mut().map(|d| &mut d.page))
        {
            styles::resolve(page, &self.colors);
            for asset in page.media() {
                assets
                    .entry(asset.hash().to_owned())
                    .or_insert_with(|| asset.clone());
            }
        }
        Ok(Loaded {
            json: serde_json::to_vec(&self)?,
            assets,
            needs_upgrade: false,
        })
    }
}
