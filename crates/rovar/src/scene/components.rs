use crate::{document::Page, scene::artboard::Rect};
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
pub(crate) use model::{ids, subtree};
pub(crate) fn parent(page: &Page, id: usize) -> Option<usize> {
    page.parent(id)
}
fn origin(page: &Page, id: Option<usize>) -> [f32; 2] {
    id.and_then(|id| page.boards.iter().find(|b| b.id == id))
        .map_or([0., 0.], |b| [b.rect.x, b.rect.y])
}
pub(crate) fn bounds(page: &Page, id: usize) -> Option<Rect> {
    if let Some(source) = super::mask::source(&page.hierarchy, id) {
        return super::mask::outline(
            &page.hierarchy,
            &page.shapes,
            &page.boards,
            &mut Default::default(),
            source,
        )
        .bounds();
    }
    if super::boolean::is_boolean(&page.hierarchy, id)
        && let Some(g) = super::boolean::Cache::default()
            .get(&page.hierarchy, &page.shapes, id)
            .filter(|g| !g.contours.is_empty())
    {
        let offset = origin(page, g.shape.board);
        return Some(Rect {
            x: g.shape.rect.x + offset[0],
            y: g.shape.rect.y + offset[1],
            ..g.shape.rect
        });
    }
    if let Some(b) = page.boards.iter().find(|b| b.id == id) {
        return Some(b.rect);
    }
    let rect = page
        .shapes
        .iter()
        .find(|x| x.id == id)
        .map(|x| x.rect)
        .or_else(|| page.texts.iter().find(|x| x.id == id).map(|x| x.rect))
        .or_else(|| page.hierarchy.layouts.get(&id).map(|x| x.frame));
    if let Some(mut rect) = rect {
        let offset = origin(page, page.board(id));
        rect.x += offset[0];
        rect.y += offset[1];
        return Some(rect);
    }
    let children = ids(page)
        .into_iter()
        .filter(|child| parent(page, *child) == Some(id))
        .filter_map(|child| bounds(page, child))
        .reduce(|a, b| {
            let x = a.x.min(b.x);
            let y = a.y.min(b.y);
            Rect {
                x,
                y,
                width: (a.x + a.width).max(b.x + b.width) - x,
                height: (a.y + a.height).max(b.y + b.height) - y,
            }
        });
    children.or_else(|| {
        page.hierarchy.groups.contains_key(&id).then_some(Rect {
            x: 0.,
            y: 0.,
            width: 0.,
            height: 0.,
        })
    })
}
pub(crate) fn extract(page: &Page, root: usize) -> anyhow::Result<Page> {
    model::extract(page, root, bounds)
}
pub(crate) fn reset_instance(
    page: &mut Page,
    root: usize,
    definitions: &mut Definitions,
) -> anyhow::Result<()> {
    model::reset_instance(page, root, definitions, bounds)
}
pub(crate) fn synchronize(pages: &mut [Page], definitions: &mut Definitions) -> anyhow::Result<()> {
    model::synchronize(pages, definitions, bounds)
}
