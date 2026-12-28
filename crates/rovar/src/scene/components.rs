use crate::document::Page;
use rovar_core::components as model;
pub(crate) mod variants;

pub(crate) use model::Binding;
pub(crate) type Definition = model::Definition<Page>;

pub(crate) use model::{bounds, reset_instance};
#[cfg(test)]
pub(crate) use model::{extract, ids, place, subtree, synchronize};
