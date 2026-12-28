use super::*;
use crate::history::SavedText;
use crate::paint::FillMode;
impl<A: Clone + PartialEq, T> Editor<A, T> {
    /// A preview holds one inverse snapshot for the entire field gesture.
    pub fn finish_property_preview(
        &mut self,
        commit: bool,
        mut restore: impl FnMut(&mut T, crate::text::Snapshot),
    ) {
        let changes = self.history.borrow_mut().end_preview(commit);
        for change in changes {
            match change {
                Change::Selection(_) => {}
                Change::Hierarchy { value, .. } => self.hierarchy = value,
                Change::Strokes { mut values, .. } => {
                    for shape in &mut self.shapes {
                        if let Some((stroke, layers)) = values.remove(&shape.id) {
                            shape.stroke = stroke;
                            shape.stroke_layers = layers;
                        }
                    }
                }
                Change::Layer { id, value } => {
                    if let Some(layer) = self.layer_state_mut(id) {
                        *layer = value;
                    }
                }
                Change::Board {
                    id,
                    value: Some(before),
                    ..
                } => {
                    if let Some(board) = self.boards.iter_mut().find(|b| b.id == id) {
                        *board = before;
                    }
                }
                Change::Shape {
                    id,
                    value: Some(before),
                    ..
                } => {
                    if let Some(shape) = self.shapes.iter_mut().find(|s| s.id == id) {
                        *shape = *before;
                    }
                }
                Change::TextRect { id, board, value } => {
                    if let Some(text) = self.texts.iter_mut().find(|t| t.id == id) {
                        text.rect = value;
                        text.board = board;
                    }
                }
                Change::Text { id, value } => {
                    if let Some(text) = self.texts.iter_mut().find(|t| t.id == id) {
                        restore(&mut text.editor, value);
                    }
                }
                _ => unreachable!("numeric scrubbing only edits the selected object"),
            }
        }
    }

    pub fn edit_board<R>(
        &mut self,
        group: Option<Group>,
        edit: impl FnOnce(&mut Artboard<A>) -> R,
    ) -> Option<R> {
        let index = self
            .boards
            .iter()
            .position(|b| Some(b.id) == self.selected)?;
        let before = self.boards[index].clone();
        let result = edit(&mut self.boards[index]);
        let board = &mut self.boards[index];
        if (board.color != before.color
            || board.fill_mode != before.fill_mode
            || board.gradient != before.gradient)
            && board.color_style == before.color_style
        {
            board.color_style = None;
        }
        if self.boards[index] != before {
            let mut changes: Vec<_> = self
                .fix_layout_size(before.id, before.rect, self.boards[index].rect)
                .into_iter()
                .collect();
            changes.push(Change::Board {
                id: before.id,
                index,
                value: Some(before),
            });
            self.history.borrow_mut().record(changes, group);
        }
        Some(result)
    }

    /// A boolean result inherits paint from its bottom visible operand.
    pub fn selected_paint_shape(&self) -> Option<&Shape<A>> {
        if self.multi_selection.len() != 1 {
            return self.selected_shape();
        }
        let source = self.boolean_geometry(self.selected_boolean()?)?.source;
        self.shapes.iter().find(|s| s.id == source)
    }

    pub fn edit_shape<R>(&mut self, change: impl FnOnce(&mut Shape<A>) -> R) -> Option<R> {
        self.edit_shape_at(self.selected_shape?, change)
    }

    pub fn edit_shape_at<R>(
        &mut self,
        id: usize,
        change: impl FnOnce(&mut Shape<A>) -> R,
    ) -> Option<R> {
        let index = self.shapes.iter().position(|s| s.id == id)?;
        let before = self.shapes[index].clone();
        let result = change(&mut self.shapes[index]);
        let shape = &mut self.shapes[index];
        if (shape.color != before.color
            || shape.fill_mode != before.fill_mode
            || shape.gradient != before.gradient)
            && shape.color_style == before.color_style
        {
            shape.color_style = None;
        }
        if (shape.stroke.color != before.stroke.color
            || shape.stroke.fill_mode != before.stroke.fill_mode
            || shape.stroke.gradient != before.stroke.gradient)
            && shape.stroke.color_style == before.stroke.color_style
        {
            shape.stroke.color_style = None;
        }
        if before != self.shapes[index] {
            let mut changes: Vec<_> = self
                .fix_layout_size(before.id, before.rect, self.shapes[index].rect)
                .into_iter()
                .collect();
            changes.push(Change::Shape {
                id: before.id,
                index,
                value: Some(Box::new(before)),
            });
            if let Some(id) = self.selected_boolean() {
                changes.push(Change::Selection([id].into()));
            }
            self.history.borrow_mut().record(changes, None);
        }
        Some(result)
    }

    pub fn add_artboard(&mut self, rect: Rect, name: String) -> usize {
        let id = self.next_id;
        self.next_id += 1;
        self.boards.push(Artboard {
            fill_enabled: true,
            fill_opacity: 1.,
            fill_hidden: false,
            fill_layers: Vec::new(),
            uid: uuid::Uuid::new_v4(),
            color_style: None,
            id,
            layer: Default::default(),
            name,
            image_fill: Default::default(),
            rect,
            color: crate::paint::rgb(0xffffff),
            fill_mode: FillMode::Solid,
            gradient: Default::default(),
        });
        self.history.borrow_mut().record(
            vec![Change::Board {
                id,
                index: self.boards.len() - 1,
                value: None,
            }],
            None,
        );
        id
    }
    pub fn add_text(&mut self, board: Option<usize>, rect: Rect, editor: T) -> usize {
        let id = self.next_id;
        self.next_id += 1;
        self.texts.push(TextBox {
            uid: uuid::Uuid::new_v4(),
            id,
            board,
            rect,
            editor,
            layer: LayerState::default(),
        });
        self.history.borrow_mut().record(
            vec![Change::TextBox {
                id,
                index: self.texts.len() - 1,
                value: None,
            }],
            None,
        );
        id
    }
    /// Commit a drawn shape and resolve its parent from the final bounds.
    pub fn add_shape(&mut self, mut shape: Shape<A>) -> usize {
        let id = self.next_id;
        self.next_id += 1;
        shape.id = id;
        (shape.board, shape.rect) = self.parent_for_rect(shape.board, shape.rect);
        self.shapes.push(shape);
        self.history.borrow_mut().record(
            vec![Change::Shape {
                id,
                index: self.shapes.len() - 1,
                value: None,
            }],
            None,
        );
        id
    }

    pub fn restore_batch(
        &mut self,
        changes: &[Change<A>],
        mut restore: impl FnMut(&mut T, crate::text::Snapshot),
    ) {
        for change in changes {
            match change {
                Change::Hierarchy { value, .. } => self.hierarchy = value.clone(),
                Change::Selection(_) => {}
                Change::Layer { id, value } => {
                    if let Some(layer) = self.layer_state_mut(*id) {
                        *layer = *value;
                    }
                }
                Change::Board {
                    id,
                    value: Some(before),
                    ..
                } => {
                    if let Some(b) = self.boards.iter_mut().find(|b| b.id == *id) {
                        *b = before.clone();
                    }
                }
                Change::Shape {
                    id,
                    value: Some(before),
                    ..
                } => {
                    if let Some(s) = self.shapes.iter_mut().find(|s| s.id == *id) {
                        *s = *before.clone();
                    }
                }
                Change::TextRect { id, board, value } => {
                    self.set_object_geometry(*id, *board, *value)
                }
                Change::Text { id, value } => {
                    if let Some(t) = self.texts.iter_mut().find(|t| t.id == *id) {
                        restore(&mut t.editor, value.clone());
                    }
                }
                _ => unreachable!("batch edits only change existing objects"),
            }
        }
    }

    pub fn batch_changed(
        &self,
        changes: &[Change<A>],
        snapshot: impl Fn(&T) -> crate::text::Snapshot,
    ) -> bool {
        changes.iter().any(|change| match change {
            Change::Hierarchy { value, .. } => self.hierarchy != *value,
            Change::Layer { id, value } => self
                .layer_info(*id)
                .is_some_and(|(layer, _)| layer != *value),
            Change::Board {
                id,
                value: Some(before),
                ..
            } => self.boards.iter().find(|b| b.id == *id) != Some(before),
            Change::Shape {
                id,
                value: Some(before),
                ..
            } => self.shapes.iter().find(|s| s.id == *id) != Some(before),
            Change::TextRect { id, board, value } => {
                self.object_rect(*id) != Some((*board, *value))
            }
            Change::Text { id, value } => self
                .texts
                .iter()
                .find(|t| t.id == *id)
                .is_some_and(|t| snapshot(&t.editor) != *value),
            _ => false,
        })
    }

    /// Delete the selected subtrees, returning the surviving IDs for renderer caches.
    pub fn delete_selection(
        &mut self,
        snapshot: impl Fn(&T) -> crate::text::Snapshot,
    ) -> BTreeSet<usize> {
        let hierarchy_before = self.snapshot_hierarchy();
        let ids = self.descendants(&self.selection_ids());
        let fallback = self.selected.filter(|id| !ids.contains(id));
        let included = |id, parent: Option<usize>| {
            ids.contains(&id) || parent.is_some_and(|p| ids.contains(&p))
        };
        let mut changes = Vec::new();
        use crate::layer::transfer::take_layers;
        for (index, text) in take_layers(&mut self.texts, |t| included(t.id, t.board)) {
            changes.push(Change::TextBox {
                id: text.id,
                index,
                value: Some(text.saved(snapshot(&text.editor))),
            });
        }
        for (index, shape) in take_layers(&mut self.shapes, |s| included(s.id, s.board)) {
            changes.push(Change::Shape {
                id: shape.id,
                index,
                value: Some(Box::new(shape)),
            });
        }
        for (index, board) in take_layers(&mut self.boards, |b| ids.contains(&b.id)) {
            changes.push(Change::Board {
                id: board.id,
                index,
                value: Some(board),
            });
        }
        for id in &ids {
            self.hierarchy.groups.remove(id);
            self.hierarchy.parents.remove(id);
        }
        let retained = self.prune_hierarchy();
        if let Change::Hierarchy { ref value, .. } = hierarchy_before
            && *value != self.hierarchy
        {
            changes.insert(0, hierarchy_before);
        }
        if !changes.is_empty() {
            self.history.borrow_mut().record(changes, None);
        }
        self.select_layer(fallback);
        retained
    }
}

impl<T> TextBox<T> {
    pub fn saved(&self, snapshot: crate::text::Snapshot) -> SavedText {
        SavedText {
            uid: self.uid,
            id: self.id,
            layer: self.layer,
            board: self.board,
            rect: self.rect,
            text: snapshot,
        }
    }
}
