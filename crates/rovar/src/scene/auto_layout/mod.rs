use crate::document::Page;
pub(crate) use rovar_core::auto_layout::*;
use std::collections::BTreeMap;
#[cfg(test)]
mod tests;

pub(crate) fn validate(page: &Page, ids: &std::collections::BTreeSet<usize>) -> anyhow::Result<()> {
    for (id, layout) in &page.hierarchy.layouts {
        anyhow::ensure!(
            !crate::scene::boolean::is_boolean(&page.hierarchy, *id),
            "Boolean groups cannot be auto layout containers"
        );
        layout.validate()?;
        anyhow::ensure!(
            page.hierarchy.groups.contains_key(id) || page.boards.iter().any(|b| b.id == *id),
            "Layout requires a container"
        );
    }
    anyhow::ensure!(
        page.hierarchy.sizing.keys().all(|id| ids.contains(id)),
        "Missing layout item"
    );
    for sizing in page.hierarchy.sizing.values() {
        sizing.validate()?;
    }
    Ok(())
}

/// Layout uses the same text shaping and layout engine as the live editor.
pub(crate) fn resolve(
    page: &mut Page,
    text_system: &gpui::WindowTextSystem,
) -> anyhow::Result<BTreeMap<usize, GridTracks>> {
    if page.hierarchy.layouts.is_empty() && page.hierarchy.sizing.is_empty() {
        return Ok(BTreeMap::new());
    }
    let boards: BTreeMap<_, _> = page.boards.iter().map(|b| (b.id, b.rect)).collect();
    let mut rects = BTreeMap::new();
    let mut parents = BTreeMap::new();
    let mut hidden = BTreeMap::new();
    for (id, board, mut rect, hide) in page
        .boards
        .iter()
        .map(|b| (b.id, None, b.rect, b.layer.hidden))
        .chain(
            page.shapes
                .iter()
                .map(|s| (s.id, s.board, s.rect, s.layer.hidden)),
        )
        .chain(
            page.texts
                .iter()
                .map(|t| (t.id, t.board, t.rect, t.layer.hidden)),
        )
    {
        if let Some(origin) = board.and_then(|id| boards.get(&id)) {
            rect.x += origin.x;
            rect.y += origin.y;
        }
        rects.insert(id, rect);
        parents.insert(id, page.hierarchy.parents.get(&id).copied().or(board));
        hidden.insert(id, hide);
    }
    let mut booleans = crate::scene::boolean::Cache::default();
    for (id, group) in &page.hierarchy.groups {
        parents.insert(*id, page.hierarchy.parents.get(id).copied().or(group.board));
        hidden.insert(*id, group.layer.hidden);
        if let Some(source) = super::mask::source(&page.hierarchy, *id)
            && let Some(rect) = super::mask::outline(
                &page.hierarchy,
                &page.shapes,
                &page.boards,
                &mut booleans,
                source,
            )
            .bounds()
        {
            rects.insert(*id, rect);
        }
        if group.boolean.is_some()
            && let Some(g) = booleans
                .get(&page.hierarchy, &page.shapes, *id)
                .filter(|g| !g.contours.is_empty())
        {
            let mut rect = g.shape.rect;
            if let Some(origin) = group.board.and_then(|id| boards.get(&id)) {
                rect.x += origin.x;
                rect.y += origin.y;
            }
            rects.insert(*id, rect);
        }
        if let Some(layout) = page.hierarchy.layouts.get(id) {
            let mut rect = layout.frame;
            if let Some(origin) = group.board.and_then(|id| boards.get(&id)) {
                rect.x += origin.x;
                rect.y += origin.y;
            }
            rects.insert(*id, rect);
        }
    }

    let input = LayoutInput {
        order: &page.hierarchy.order,
        layouts: &page.hierarchy.layouts,
        sizing: &page.hierarchy.sizing,
        parents,
        hidden,
        rects,
    };
    let LayoutOutput {
        rects: output,
        grids,
    } = rovar_core::auto_layout::resolve(input, |id, width| {
        let text = page.texts.iter().find(|t| t.id == id)?;
        Some(crate::scene::text::measure_content(
            &text.content,
            &text.styles,
            width,
            text_system,
        ))
    })?;
    for board in &mut page.boards {
        if let Some(rect) = output.get(&board.id) {
            board.rect = *rect;
        }
    }
    let local = |id, board: Option<usize>| {
        output.get(&id).map(|rect| {
            let mut rect = *rect;
            if let Some(origin) = board.and_then(|id| output.get(&id).or_else(|| boards.get(&id))) {
                rect.x -= origin.x;
                rect.y -= origin.y;
            }
            rect
        })
    };
    for shape in &mut page.shapes {
        if let Some(rect) = local(shape.id, shape.board) {
            shape.rect = rect;
        }
    }
    for text in &mut page.texts {
        if let Some(rect) = local(text.id, text.board) {
            text.rect = rect;
        }
    }
    for (id, layout) in &mut page.hierarchy.layouts {
        if let Some(group) = page.hierarchy.groups.get(id)
            && let Some(rect) = local(*id, group.board)
        {
            layout.frame = rect;
        }
    }
    Ok(grids)
}
