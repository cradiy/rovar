use crate::document::Page;
use rovar_core::components as model;
pub(crate) mod variants;

#[cfg(any(unix, windows))]
pub(crate) type Definitions = model::Definitions<std::sync::Arc<crate::asset::FileAsset>>;

pub(crate) use model::Binding;
pub(crate) type Definition = model::Definition<Page>;

pub(crate) use model::{bounds, reset_instance};
#[cfg(any(test, not(target_family = "wasm")))]
pub(crate) use model::{extract, ids, place, subtree, synchronize};
#[cfg(any(test, not(target_family = "wasm")))]
pub(crate) fn parent(page: &Page, id: usize) -> Option<usize> {
    page.parent(id)
}
