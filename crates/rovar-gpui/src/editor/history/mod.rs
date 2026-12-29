mod replay;
use super::*;
use crate::scene::history::Change;
use gpui::EntityInputHandler;
pub(super) use replay::Host as TextHost;

impl Workspace {
    pub(super) fn seal_text_edits(&mut self, cx: &mut Context<Self>) {
        for text in &self.texts {
            if text.editor.read(cx).is_composing() {
                text.editor
                    .update(cx, |editor, _| editor.finish_composition());
            }
        }
        self.history.borrow_mut().break_group();
    }

    #[cfg(test)]
    fn saved_text(&self, index: usize, cx: &gpui::App) -> rovar_core::history::SavedText {
        let text = &self.texts[index];
        text.saved(text.editor.read(cx).snapshot())
    }

    pub(super) fn delete_selected(&mut self, cx: &mut Context<Self>) {
        self.seal_text_edits(cx);
        let previous = (self.selected, self.selected_shape);
        let retained = self.model.delete_selection(|text| text.read(cx).snapshot());
        self.shape_paths
            .borrow_mut()
            .retain(|id, _| retained.contains(id));
        self.sync_selection(previous, cx);
    }

    pub(super) fn finish_gesture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.snapping.clear();
        if let Some(gesture) = self.gesture.take() {
            let change = match gesture.kind {
                GestureKind::PrototypeConnection => {
                    self.finish_connection(window, cx);
                    None
                }
                GestureKind::Rotate { id, original } => {
                    self.layer_info(id).and_then(|(mut layer, _)| {
                        if layer.rotation == original {
                            return None;
                        }
                        layer.rotation = original;
                        Some(Change::Layer { id, value: layer })
                    })
                }
                GestureKind::LayerSort => {
                    self.finish_layer_sort(cx);
                    None
                }
                GestureKind::Marquee => {
                    self.marquee = None;
                    None
                }
                GestureKind::SelectionMove => {
                    self.finish_selection_move(cx);
                    None
                }
                GestureKind::CornerRadius => {
                    self.commit_corner_radius(window, cx);
                    None
                }
                GestureKind::ImageCrop { .. } => None,
                GestureKind::SelectionResize { .. } => {
                    self.finish_selection_resize(true, cx);
                    None
                }
                GestureKind::Spacing { .. } => {
                    self.finish_spacing(true, cx);
                    None
                }
                GestureKind::MultiProperty { .. } => {
                    self.finish_multi_property(cx);
                    None
                }
                GestureKind::BatchStrokeWidth { original } => {
                    let changed = self
                        .batch_stroke_width()
                        .is_some_and(|width| width != original);
                    self.finish_property_scrub(changed, cx);
                    None
                }
                GestureKind::Property { index, original } => {
                    let changed = self
                        .field_value(index, cx)
                        .and_then(|s| s.parse::<f32>().ok())
                        .is_some_and(|value| value != original);
                    self.finish_property_scrub(changed, cx);
                    None
                }
                GestureKind::LayoutProperty { index, original } => {
                    let changed = self
                        .layout_number_value(index)
                        .is_some_and(|v| v != original);
                    self.finish_layout_scrub(changed, cx);
                    None
                }
                GestureKind::EffectProperty {
                    index,
                    field,
                    original,
                } => {
                    let changed = self
                        .effect_number(index, field)
                        .is_some_and(|v| v != original);
                    self.finish_property_scrub(changed, cx);
                    None
                }
                GestureKind::Draw => {
                    self.finish_drawing(window, cx);
                    None
                }
                GestureKind::BezierPlace => None,
                GestureKind::LineEnd { id, .. } | GestureKind::BezierEdit { id, .. } => {
                    self.path_before.take().and_then(|before| {
                        self.shapes
                            .iter()
                            .enumerate()
                            .find(|(_, s)| s.id == id && **s != before)
                            .map(|(index, _)| Change::Shape {
                                id,
                                index,
                                value: Some(Box::new(before)),
                            })
                    })
                }
                GestureKind::Text { id, original, .. } => self
                    .texts
                    .iter()
                    .find(|t| t.id == id)
                    .filter(|t| t.rect != original)
                    .map(|text| Change::TextRect {
                        id,
                        board: text.board,
                        value: original,
                    }),
                GestureKind::Move { id, original } | GestureKind::Resize { id, original, .. } => {
                    self.boards
                        .iter()
                        .enumerate()
                        .find(|(_, b)| b.id == id)
                        .filter(|(_, b)| b.rect != original)
                        .map(|(index, board)| {
                            let mut before = board.clone();
                            before.rect = original;
                            Change::Board {
                                id,
                                index,
                                value: Some(before),
                            }
                        })
                }
                GestureKind::Shape { id, original, .. } => self
                    .shapes
                    .iter()
                    .enumerate()
                    .find(|(_, s)| s.id == id)
                    .filter(|(_, s)| s.rect != original)
                    .map(|(index, shape)| {
                        let mut before = shape.clone();
                        before.rect = original;
                        Change::Shape {
                            id,
                            index,
                            value: Some(Box::new(before)),
                        }
                    }),
                GestureKind::Pan { .. }
                | GestureKind::Panel { .. }
                | GestureKind::ColorStyleProperty { .. } => None,
                GestureKind::ColorStyleStop { .. } => {
                    self.finish_style_stop(true, cx);
                    None
                }
                GestureKind::FillGradientStop {
                    id,
                    original,
                    inserted,
                    ..
                } => {
                    let changed = inserted
                        || self
                            .fill_state(cx)
                            .and_then(|(_, g)| g.stop(id).map(|s| s.position))
                            != Some(original);
                    self.finish_property_scrub(changed, cx);
                    None
                }
                GestureKind::PointGradient {
                    index, original, ..
                } => {
                    let changed = self.fill_state(cx).is_some_and(|(mode, _)| {
                        matches!(mode, FillMode::Points(g) if g.points[index].position != original)
                    });
                    self.finish_property_scrub(changed, cx);
                    None
                }
                GestureKind::GradientSeam { style, original } => {
                    if !style {
                        let changed = self
                            .fill_state(cx)
                            .is_some_and(|(_, g)| g.seam_width != original);
                        self.finish_property_scrub(changed, cx);
                    }
                    None
                }
                GestureKind::GradientMidpoint {
                    style,
                    id,
                    original,
                    ..
                } => {
                    if !style {
                        let changed = self
                            .fill_state(cx)
                            .and_then(|(_, g)| g.stop(id).map(|s| s.midpoint))
                            != Some(original);
                        self.finish_property_scrub(changed, cx);
                    }
                    None
                }
            };
            let moving = match gesture.kind {
                GestureKind::Shape {
                    id, handle: None, ..
                }
                | GestureKind::Text {
                    id, handle: None, ..
                }
                | GestureKind::Move { id, .. } => Some(id),
                _ => None,
            };
            let layout_item =
                moving.filter(|id| change.is_some() && self.is_auto_layout_child(*id));
            let layout_change = layout_item.and_then(|id| self.finish_layout_item_move(id));
            if layout_item.is_none() {
                self.reparent_moved(gesture.kind, cx);
            } else {
                self.sync_fields(cx);
            }
            if let Some(change) = change {
                let resized = match &change {
                    Change::Board {
                        id, value: Some(b), ..
                    } => Some((*id, b.rect)),
                    Change::Shape {
                        id, value: Some(s), ..
                    } => Some((*id, s.rect)),
                    Change::TextRect { id, value, .. } => Some((*id, *value)),
                    _ => None,
                }
                .and_then(|(id, before)| {
                    self.object_rect(id)
                        .and_then(|(_, after)| self.fix_layout_size(id, before, after))
                });
                let mut changes = vec![change];
                if let GestureKind::BezierEdit { id, .. } = gesture.kind
                    && let Some(before) = self.remove_unsupported_background_blur(id)
                {
                    changes.insert(0, before);
                }
                if let Some(before) = resized {
                    changes.insert(0, before);
                }
                if let Some(before) = layout_change {
                    changes.insert(0, before);
                }
                if matches!(gesture.kind, GestureKind::BezierEdit { .. }) {
                    changes.insert(
                        0,
                        Change::NodeSelection {
                            value: self.selected_node,
                        },
                    );
                }
                self.history.borrow_mut().record(changes, None);
            }
        }
        window.release_pointer();
        cx.notify();
    }

    pub(super) fn history_key(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let modifiers = event.keystroke.modifiers;
        if !modifiers.secondary() || modifiers.alt {
            return;
        }
        let redo = match event.keystroke.key.as_str() {
            "z" => modifiers.shift,
            "y" => true,
            _ => return,
        };
        // A pending rename must not undo an unrelated document operation.
        if self.rename_input.focus_handle(cx).is_focused(window) {
            if self.rename_input.update(cx, |input, cx| {
                input.marked_text_range(window, cx).is_some()
            }) {
                return;
            }
            if !redo {
                self.finish_rename(false, window, cx);
            }
            cx.stop_propagation();
            window.prevent_default();
            return;
        }
        // Composition keys belong to the IME, including property input composition.
        if self.texts.iter().any(|t| {
            let editor = t.editor.read(cx);
            editor.focus.is_focused(window) && editor.is_composing()
        }) {
            return;
        }
        for field in self.inspector.fields.iter().chain(self.paint_row_inputs()) {
            if field.focus_handle(cx).is_focused(window)
                && field.update(cx, |input, cx| {
                    input.marked_text_range(window, cx).is_some()
                })
            {
                return;
            }
        }
        self.replay_history(redo, window, cx);
        cx.stop_propagation();
        window.prevent_default();
    }

    pub(super) fn replay_history(
        &mut self,
        redo: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.bezier_draft.is_some() {
            self.bezier_history(redo, window, cx);
            return;
        }
        if self.gesture.is_some() {
            self.cancel_gesture(window, cx);
            return;
        }
        self.duplicate = None;
        self.image_crop = None;
        self.finish_spacing_input(false, cx);
        self.finish_corner_input(false, cx);
        self.seal_text_edits(cx);
        let Some((page, mut changes)) = self.history.borrow_mut().take(redo) else {
            return;
        };
        if let [Change::Pages { value }] = changes.as_mut_slice() {
            self.replay_page_edit(value, window, cx);
            self.history.borrow_mut().finish_replay(changes, redo);
            cx.notify();
            return;
        }
        self.switch_page(&page, window, cx);
        let old_component = (self.selected_text.is_some(), self.selected_shape.is_some());
        let was_text_focus = self
            .texts
            .iter()
            .any(|t| t.editor.read(cx).focus.is_focused(window));
        let history = self.history.clone();
        let replay = self.model.replay_changes(
            changes,
            redo,
            &mut replay::Host {
                history,
                window,
                cx,
            },
        );
        for id in &replay.removed_paths {
            self.shape_paths.borrow_mut().remove(id);
        }
        let text_id = self.selected_text;
        let shape_id = self.selected_shape;
        let restored_paint = replay.paint;
        if self
            .selected_shape()
            .is_some_and(|s| s.kind.is_path() && !s.can_fill())
        {
            self.inspector.stroke_editing = true;
        }
        if let Some(paint) = restored_paint.filter(|paint| {
            self.selected_text.is_none() && self.selected_shape.or(self.selected) == Some(paint.id)
        }) {
            self.inspector.paint_object = Some(paint.id);
            self.inspector.paint_page = self.pages.active.clone();
            self.inspector.paint_layers = paint.layers;
            self.inspector.paint_stops = paint.stops;
            self.inspector.stroke_editing = paint.stroke;
            self.inspector.active_stop = paint.stops[paint.stroke as usize];
            self.select_paint_layer(
                paint.stroke,
                paint.layers[paint.stroke as usize],
                window,
                cx,
            );
        }
        for text in &self.texts {
            text.editor.update(cx, |editor, _| {
                editor.set_editing(Some(text.id) == text_id && (editor.editing || was_text_focus));
            });
        }
        if was_text_focus {
            if let Some(text) = self.selected_text() {
                text.editor.read(cx).focus.clone().focus(window, cx);
            } else {
                self.focus.focus(window, cx);
            }
        } else if (replay.removed
            || restored_paint.is_some()
            || self.paint_row_focus_removed(window, cx)
            || (self.selected.is_none() && text_id.is_none() && shape_id.is_none())
            || old_component != (text_id.is_some(), shape_id.is_some())
            || (shape_id.is_some()
                && self
                    .inspector
                    .fields
                    .iter()
                    .enumerate()
                    .any(|(index, field)| {
                        field.focus_handle(cx).is_focused(window)
                            && !self.shape_field_visible(index % PROPERTY_COUNT)
                    })))
            && !(self.prototype_editor_focus(cx).is_some() && replay.same_selection)
        {
            self.focus.focus(window, cx);
        }
        self.inspector.active_stop = self.fill_state(cx).map_or(0, |(mode, gradient)| {
            if matches!(mode, FillMode::Points(_)) {
                self.inspector.active_stop.min(3)
            } else if gradient.stop(self.inspector.active_stop).is_some() {
                self.inspector.active_stop
            } else {
                gradient.stops()[0].id
            }
        });
        let previous = (self.selected, self.selected_shape);
        self.inspector.invalid.fill(false);
        if self.model.restore_replay_selection(replay) {
            self.sync_selection(previous, cx);
            return;
        }
        self.sync_fields(cx);
        cx.notify();
    }
}

#[cfg(test)]
mod tests;
