use crate::document::Page;
use rovar_core::components as model;
use std::collections::BTreeMap;
pub(crate) mod variants;

pub(crate) type Definitions = model::Definitions<std::sync::Arc<crate::asset::FileAsset>>;

pub(crate) fn sources(page: &Page) -> Vec<crate::document::AssetSource> {
    page.media()
        .map(|a| (a.hash.clone(), a.source_info()))
        .collect::<BTreeMap<_, _>>()
        .into_values()
        .collect()
}

pub(crate) use model::Binding;
pub(crate) type Definition = model::Definition<Page>;

#[cfg(any(test, not(target_family = "wasm")))]
pub(crate) use model::place;
pub(crate) use model::{bounds, extract, ids, reset_instance, subtree, synchronize};
pub(crate) fn parent(page: &Page, id: usize) -> Option<usize> {
    page.parent(id)
}
