use super::{Change, PaintTarget, SavedText};
use crate::{
    geometry::Rect,
    layer::{Hierarchy, LayerState},
    shape::{Artboard, Shape},
    text::Snapshot,
};
use std::collections::BTreeSet;

/// Live text editors own their snapshots and focus independently of the scene.
pub trait ReplayTarget<A> {
    fn hierarchy(&mut self) -> &mut Hierarchy<A>;
    fn boards(&mut self) -> &mut Vec<Artboard<A>>;
    fn shapes(&mut self) -> &mut Vec<Shape<A>>;
    fn layer(&mut self, id: usize) -> Option<&mut LayerState>;
    fn remove_shape_path(&mut self, id: usize);
    fn swap_text_box(
        &mut self,
        id: usize,
        index: usize,
        value: Option<SavedText>,
    ) -> Option<SavedText>;
    fn swap_text(&mut self, id: usize, value: Snapshot) -> Option<Snapshot>;
    fn swap_text_rect(
        &mut self,
        id: usize,
        board: Option<usize>,
        rect: Rect,
    ) -> Option<(Option<usize>, Rect)>;
}

pub struct Replay<A> {
    pub inverse: Vec<Change<A>>,
    pub target: Option<usize>,
    pub affected: BTreeSet<usize>,
    pub selection: Option<BTreeSet<usize>>,
    pub node: Option<(usize, usize)>,
    pub paint: Option<PaintTarget>,
}

fn swap_object<T>(
    items: &mut Vec<T>,
    id: usize,
    index: usize,
    value: Option<T>,
    key: impl Fn(&T) -> usize,
) -> Option<T> {
    if items.get(index).is_some_and(|item| key(item) == id) {
        return Some(match value {
            Some(item) => std::mem::replace(&mut items[index], item),
            None => items.remove(index),
        });
    }
    let old = items
        .iter()
        .position(|item| key(item) == id)
        .map(|i| items.remove(i));
    if let Some(value) = value {
        items.insert(index.min(items.len()), value);
    }
    old
}

pub fn replay<A>(
    host: &mut impl ReplayTarget<A>,
    changes: Vec<Change<A>>,
    previous_selection: &BTreeSet<usize>,
    selected_node: Option<(usize, usize)>,
) -> Replay<A> {
    let mut restored_selection = None;
    let mut restored_node = None;
    let mut restored_paint = None;
    let mut affected = BTreeSet::new();
    let mut board_target = None;
    let mut inverse = Vec::with_capacity(changes.len());
    let mut target = None;
    for change in changes.into_iter().rev() {
        match change {
            Change::Pages { .. } => unreachable!("page operations are replayed atomically"),
            Change::Strokes {
                mut values,
                selection,
            } => {
                for shape in host.shapes() {
                    if let Some((stroke, layers)) = values.get_mut(&shape.id) {
                        std::mem::swap(stroke, &mut shape.stroke);
                        std::mem::swap(layers, &mut shape.stroke_layers);
                    }
                }
                restored_selection = Some(selection.clone());
                inverse.push(Change::Strokes { values, selection });
            }
            Change::PaintTarget { before, after } => {
                inverse.push(Change::PaintTarget {
                    before: after,
                    after: before,
                });
                restored_paint = Some(before);
            }
            Change::NodeSelection { value } => {
                inverse.push(Change::NodeSelection {
                    value: selected_node,
                });
                restored_node = value;
            }
            Change::Hierarchy { value, selection } => {
                inverse.push(Change::Hierarchy {
                    value: std::mem::replace(host.hierarchy(), value),
                    selection: previous_selection.clone(),
                });
                restored_selection = Some(selection);
            }
            Change::Layer { id, value } => {
                if let Some(layer) = host.layer(id) {
                    inverse.push(Change::Layer { id, value: *layer });
                    *layer = value;
                }
                target = Some(id);
                affected.insert(id);
            }

            Change::Board { id, index, value } => {
                let value = swap_object(host.boards(), id, index, value, |b| b.id);
                inverse.push(Change::Board { id, index, value });
                board_target = Some(id);
                affected.insert(id);
            }
            Change::TextBox { id, index, value } => {
                let value = host.swap_text_box(id, index, value);
                inverse.push(Change::TextBox { id, index, value });
                target = Some(id);
                affected.insert(id);
            }
            Change::Text { id, value } => {
                if let Some(value) = host.swap_text(id, value) {
                    inverse.push(Change::Text { id, value });
                }
                target = Some(id);
                affected.insert(id);
            }
            Change::Shape { id, index, value } => {
                if value.is_none() {
                    host.remove_shape_path(id);
                }
                let current = swap_object(host.shapes(), id, index, value.map(|s| *s), |s| s.id);
                inverse.push(Change::Shape {
                    id,
                    index,
                    value: current.map(Box::new),
                });
                target = Some(id);
                affected.insert(id);
            }
            Change::TextRect { id, board, value } => {
                if let Some((board, value)) = host.swap_text_rect(id, board, value) {
                    inverse.push(Change::TextRect { id, board, value });
                }
                target = Some(id);
                affected.insert(id);
            }
        }
    }
    Replay {
        inverse,
        target: board_target.or(target),
        affected,
        selection: restored_selection,
        node: restored_node,
        paint: restored_paint,
    }
}
