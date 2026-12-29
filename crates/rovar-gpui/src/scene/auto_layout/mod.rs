use crate::document::Page;
pub(crate) use rovar_core::auto_layout::*;
use std::collections::BTreeMap;
#[cfg(test)]
mod tests;

/// Layout uses the same text shaping and layout engine as the live editor.
pub(crate) fn resolve(
    page: &mut Page,
    text_system: &gpui::WindowTextSystem,
) -> anyhow::Result<BTreeMap<usize, GridTracks>> {
    resolve_page(page, |text, width| {
        crate::scene::text::measure_content(&text.content, &text.styles, width, text_system)
    })
}
