use super::properties::{apply_field, apply_shape_field, apply_text_field};
use super::*;

impl Workspace {
    pub(in crate::editor) fn begin_property_scrub(
        &mut self,
        index: usize,
        event: &gpui::MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.gesture.is_some() {
            return;
        }
        if self.inspector_action().is_none() && !self.multi_selection.is_empty() && index != 18 {
            if let Some(property) = self.field_property(index) {
                self.begin_multi_property(property, event, window, cx);
            }
            return;
        }
        if self.inspector_action().is_none()
            && self.selected_shape.is_some()
            && matches!(index, 5 | 6 | 14 | 16 | 17)
        {
            let stroke = self.field_edits_stroke(index);
            self.activate_paint(stroke, cx);
        }
        let Some(original) = self
            .inspector
            .row_scrub
            .and_then(|key| self.row_value(key).map(|v| v.0))
            .or_else(|| self.field_value(index, cx))
            .and_then(|s| s.parse::<f32>().ok())
        else {
            return;
        };
        self.seal_text_edits(cx);
        self.begin(
            GestureKind::Property { index, original },
            event.position,
            event.button,
            window,
            cx,
        );
        self.history.borrow_mut().begin_preview();
    }

    pub(in crate::editor) fn scrub_property(
        &mut self,
        index: usize,
        original: f32,
        delta: f32,
        shift: bool,
        cx: &mut Context<Self>,
    ) {
        // A click or tiny hand movement must not change a value or consume redo.
        if delta.abs() < 3. && !self.history.borrow().can_merge(None) {
            return;
        }
        let Some(property) = self.field_property(index) else {
            return;
        };
        let (min, max, step, quantum) = property.numeric_limits();
        let delta = (delta * step * if shift { 10. } else { 1. } / quantum).round() * quantum;
        let value = number((original + delta).clamp(min, max));
        if self
            .inspector
            .row_scrub
            .and_then(|key| self.row_value(key).map(|v| v.0))
            .or_else(|| self.field_value(index, cx))
            .as_deref()
            == Some(value.as_str())
        {
            return;
        }
        let stop = self.inspector.active_stop;
        if self
            .inspector
            .row_scrub
            .or_else(|| self.simple_paint_opacity_key(index))
            .is_some_and(|key| self.edit_paint_layer_opacity(key, &value).is_some())
        {
            self.sync_fields(cx);
            cx.notify();
            return;
        }
        if self.inspector_action().is_some() {
            self.edit_action_field(index, &value, cx);
        } else if property == Property::LayerOpacity {
            self.edit_layer_opacity(&value);
        } else if property == Property::Rotation {
            self.edit_rotation(&value);
        } else if let Some(text) = self.selected_text_mut() {
            let before = text.rect;
            let board = text.board;
            let id = text.id;
            apply_text_field(text, property, &value, stop, cx);
            if text.rect != before {
                let after = text.rect;
                let mut changes: Vec<_> = self
                    .fix_layout_size(id, before, after)
                    .into_iter()
                    .collect();
                changes.push(Change::TextRect {
                    id,
                    board,
                    value: before,
                });
                self.history.borrow_mut().record(changes, None);
            }
        } else if self.selected_shape.is_some() {
            let stroke = self.field_edits_stroke(index);
            self.edit_shape_paint(|shape| apply_shape_field(shape, stroke, stop, property, &value));
        } else {
            self.edit_board_paint(None, |board| apply_field(board, stop, property, &value));
        }
        self.sync_fields(cx);
        cx.notify();
    }

    pub(in crate::editor) fn finish_property_scrub(
        &mut self,
        commit: bool,
        cx: &mut Context<Self>,
    ) {
        self.inspector.row_scrub = None;
        let changes = self.history.borrow_mut().end_preview(commit);
        for change in changes {
            match change {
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
                    if let Some(text) = self.texts.iter().find(|t| t.id == id) {
                        text.editor.update(cx, |editor, cx| {
                            editor.restore(value);
                            cx.notify();
                        });
                    }
                }
                _ => unreachable!("numeric scrubbing only edits the selected object"),
            }
        }
        self.auto_layout.revision = None;
        self.reflow_layout(cx);
        self.sync_fields(cx);
        cx.notify();
    }
}

#[cfg(test)]
mod tests;
