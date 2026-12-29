use super::{GridTracks, LayoutInput, LayoutOutput, resolve};
use crate::document::{Page, Text};
use std::collections::BTreeMap;

/// Resolve world-space layout, then apply the result relative to each artboard.
pub fn resolve_page<A: Clone + PartialEq>(
    page: &mut Page<A>,
    mut measure: impl FnMut(&Text, f32) -> [f32; 2],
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
    let mut booleans = crate::boolean::Cache::default();
    for (id, group) in &page.hierarchy.groups {
        parents.insert(*id, page.hierarchy.parents.get(id).copied().or(group.board));
        hidden.insert(*id, group.layer.hidden);
        if let Some(source) = crate::mask::source(&page.hierarchy, *id)
            && let Some(rect) = crate::mask::outline(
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
    } = resolve(input, |id, width| {
        let text = page.texts.iter().find(|t| t.id == id)?;
        Some(measure(text, width))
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
