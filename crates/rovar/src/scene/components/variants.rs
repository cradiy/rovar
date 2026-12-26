use super::*;

pub(crate) use rovar_core::document::{ComponentSet, Sets};

pub(crate) use rovar_core::components::node_kind;

pub(crate) fn switch(
    page: &mut Page,
    root: usize,
    target: &str,
    definitions: &Definitions,
    sets: &Sets,
) -> anyhow::Result<()> {
    rovar_core::components::variants::switch(page, root, target, definitions, sets, bounds)
}
