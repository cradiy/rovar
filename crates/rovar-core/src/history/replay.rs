use super::{Change, PaintTarget};
use crate::{
    editor::{Editor, TextBox},
    text::Snapshot,
};
use std::collections::BTreeSet;

/// The only part of object history owned by the text input backend.
pub trait TextHistory<T> {
    fn bind(&mut self, id: usize, value: Snapshot) -> T;
    fn snapshot(&self, text: &T) -> Snapshot;
    fn swap(&mut self, text: &mut T, value: Snapshot) -> Snapshot;
}

#[must_use]
pub struct Replay {
    pub removed: bool,
    pub removed_paths: Vec<usize>,
    pub paint: Option<PaintTarget>,
    pub same_selection: bool,
    selection: Option<BTreeSet<usize>>,
    vector: Option<usize>,
    node: Option<(usize, usize)>,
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

impl<A: Clone + PartialEq, T> Editor<A, T> {
    /// Replay the current page's changes, leaving the primary target available
    /// for inspector and text focus restoration before the full selection.
    pub fn replay_changes(
        &mut self,
        changes: Vec<Change<A>>,
        redo: bool,
        text: &mut impl TextHistory<T>,
    ) -> Replay {
        let previous_selection = self.selection_ids();
        let vector = self.vector_edit;
        self.multi_selection.clear();
        self.tools.drawing = None;
        let selected_node = self.selected_node;
        let mut removed_paths = Vec::new();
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
                Change::Selection(ids) => {
                    restored_selection = Some(ids.clone());
                    inverse.push(Change::Selection(ids));
                }
                Change::Strokes {
                    mut values,
                    selection,
                } => {
                    for shape in &mut self.shapes {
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
                        value: std::mem::replace(&mut self.hierarchy, value),
                        selection: previous_selection.clone(),
                    });
                    restored_selection = Some(selection);
                }
                Change::Layer { id, value } => {
                    if let Some(layer) = self.layer_state_mut(id) {
                        inverse.push(Change::Layer { id, value: *layer });
                        *layer = value;
                    }
                    target = Some(id);
                    affected.insert(id);
                }

                Change::Board { id, index, value } => {
                    let value = swap_object(&mut self.boards, id, index, value, |b| b.id);
                    inverse.push(Change::Board { id, index, value });
                    board_target = Some(id);
                    affected.insert(id);
                }
                Change::TextBox { id, index, value } => {
                    let current = self.texts.iter().position(|t| t.id == id).map(|i| {
                        let item = self.texts.remove(i);
                        item.saved(text.snapshot(&item.editor))
                    });
                    if let Some(saved) = value {
                        self.texts.insert(
                            index.min(self.texts.len()),
                            TextBox {
                                uid: saved.uid,
                                id: saved.id,
                                board: saved.board,
                                rect: saved.rect,
                                layer: saved.layer,
                                editor: text.bind(saved.id, saved.text),
                            },
                        );
                    }
                    let value = current;
                    inverse.push(Change::TextBox { id, index, value });
                    target = Some(id);
                    affected.insert(id);
                }
                Change::Text { id, value } => {
                    if let Some(item) = self.texts.iter_mut().find(|t| t.id == id) {
                        let value = text.swap(&mut item.editor, value);
                        inverse.push(Change::Text { id, value });
                    }
                    target = Some(id);
                    affected.insert(id);
                }
                Change::Shape { id, index, value } => {
                    if value.is_none() {
                        removed_paths.push(id);
                    }
                    let current =
                        swap_object(&mut self.shapes, id, index, value.map(|s| *s), |s| s.id);
                    inverse.push(Change::Shape {
                        id,
                        index,
                        value: current.map(Box::new),
                    });
                    target = Some(id);
                    affected.insert(id);
                }
                Change::TextRect { id, board, value } => {
                    if let Some(item) = self.texts.iter_mut().find(|t| t.id == id) {
                        let board = std::mem::replace(&mut item.board, board);
                        let value = std::mem::replace(&mut item.rect, value);
                        inverse.push(Change::TextRect { id, board, value });
                    }
                    target = Some(id);
                    affected.insert(id);
                }
            }
        }

        self.history.borrow_mut().finish_replay(inverse, redo);
        let mut target = board_target.or(target);
        let blocked_target = target
            .and_then(|id| self.layer_info(id))
            .is_some_and(|(own, parent)| !self.effective_layer(own, parent).editable());
        target = target.filter(|id| self.layer_editable(*id));
        let text_id = target.filter(|id| self.texts.iter().any(|t| t.id == *id));
        let shape_id = target.filter(|id| self.shapes.iter().any(|s| s.id == *id));
        let board_id = target.filter(|id| self.boards.iter().any(|b| b.id == *id));
        let removed = text_id.is_none() && shape_id.is_none() && board_id.is_none();
        self.selected_text = text_id;
        self.selected_shape = shape_id;
        self.selected = if let Some(text) = self.selected_text() {
            text.board
        } else if let Some(shape) = self.selected_shape() {
            shape.board
        } else {
            board_id.or_else(|| {
                if blocked_target {
                    return None;
                }
                self.selected.filter(|id| {
                    self.boards
                        .iter()
                        .any(|b| b.id == *id && b.layer.editable())
                })
            })
        };

        let same_selection = restored_selection.as_ref() == Some(&previous_selection);
        let selection = restored_selection.or_else(|| {
            (affected.len() > 1
                || affected
                    .iter()
                    .any(|id| self.hierarchy.groups.contains_key(id)))
            .then_some(affected)
        });
        Replay {
            removed,
            removed_paths,
            paint: restored_paint,
            same_selection,
            selection,
            vector,
            node: restored_node,
        }
    }

    pub fn restore_replay_selection(&mut self, replay: Replay) -> bool {
        let changed = replay.selection.is_some_and(|ids| self.select_layers(ids));
        self.vector_edit = replay
            .vector
            .filter(|id| self.selected_shape == Some(*id) && self.layer_editable(*id));
        self.selected_node = replay.node.filter(|(id, index)| {
            self.selected_shape == Some(*id)
                && self
                    .shapes
                    .iter()
                    .any(|s| s.id == *id && *index < s.editable_nodes().len())
        });

        changed
    }
}
