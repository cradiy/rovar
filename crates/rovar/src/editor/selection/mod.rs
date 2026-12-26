use super::*;
use crate::ui::theme::Color;
use std::collections::BTreeSet;
mod clipboard;
mod labels;
mod picking;
mod properties;
mod resize;
pub(super) use resize::Resize;

pub(super) struct Duplicate {
    pub ids: BTreeSet<usize>,
    pub source_origin: Point<f32>,
}

pub(super) use rovar_core::selection::Marquee;

impl Workspace {
    pub(super) fn set_selection(&mut self, ids: BTreeSet<usize>, cx: &mut Context<Self>) {
        let previous = (self.selected, self.selected_shape);
        if self.model.select_layers(ids) {
            self.sync_selection(previous, cx);
        }
    }

    pub(super) fn select(&mut self, id: Option<usize>, cx: &mut Context<Self>) {
        let previous = (self.selected, self.selected_shape);
        if self.model.select_layer(id) {
            self.sync_selection(previous, cx);
        }
    }

    pub(super) fn sync_selection(
        &mut self,
        (board, shape): (Option<usize>, Option<usize>),
        cx: &mut Context<Self>,
    ) {
        self.image_crop = None;
        self.finish_corner_input(false, cx);
        self.corner_editor.clear_hover();
        self.duplicate = self
            .duplicate
            .take()
            .filter(|d| d.ids == self.selection_ids());
        self.seal_text_edits(cx);
        for text in &self.texts {
            if text.editor.read(cx).editing {
                text.editor
                    .update(cx, |editor, _| editor.set_editing(false));
            }
        }
        self.inspector.invalid.fill(false);
        if board != self.selected {
            self.inspector.active_stop = self
                .selected_board()
                .map_or(0, |b| b.gradient.stops()[0].id);
        }
        if let Some(id) = self.selected_shape {
            if shape != Some(id) {
                self.inspector.stroke_editing = self.selected_shape().unwrap().kind.is_path();
                let shape = self.selected_shape().unwrap();
                self.inspector.paint_stops = [
                    shape.gradient.stops()[0].id,
                    shape.stroke.gradient.stops()[0].id,
                ];
            }
            self.inspector.active_stop = self
                .selected_shape()
                .unwrap()
                .paint_gradient(self.inspector.stroke_editing)
                .stops()[0]
                .id;
        }
        self.sync_fields(cx);
        cx.notify();
    }

    pub(super) fn toggle_selection(&mut self, id: usize, cx: &mut Context<Self>) {
        let mut ids = self.selection_ids();
        if !ids.remove(&id) {
            ids.insert(id);
        }
        self.set_selection(ids, cx);
    }

    pub(super) fn restore_batch(&mut self, changes: &[Change], cx: &mut Context<Self>) {
        self.model.restore_batch(changes, |text, value| {
            text.update(cx, |editor, cx| {
                editor.restore(value);
                cx.notify();
            });
        });
    }

    pub(super) fn batch_changed(&self, changes: &[Change], cx: &gpui::App) -> bool {
        self.model
            .batch_changed(changes, |text| text.read(cx).snapshot())
    }

    pub(super) fn selection_pointer(
        &mut self,
        id: usize,
        event: &gpui::MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.is_selected(id)
            && !self.mask_hit(id, self.board_point(None, window.raw_mouse_position()))
        {
            return true;
        }
        use rovar_core::selection::{PointerAction::*, pointer_action};
        let direct = event.modifiers.control || event.modifiers.platform;
        let action = pointer_action(
            id,
            self.is_selected(id),
            &self.multi_selection,
            direct,
            event.modifiers.shift,
            event.click_count >= 2,
            || self.group_target(id),
        );
        if direct
            || matches!(action, SelectChild)
            || matches!(action, Toggle(target) if target == id)
        {
            self.focus.focus(window, cx);
        }
        match action {
            Pass => return false,
            SelectChild => {
                self.set_selection(BTreeSet::from([id]), cx);
                cx.stop_propagation();
            }
            Toggle(target) => {
                self.toggle_selection(target, cx);
                cx.stop_propagation();
            }
            SelectAndMove(_) | MoveSelection => {
                if let SelectAndMove(target) = action {
                    self.set_selection(BTreeSet::from([target]), cx);
                }
                self.batch_before = self.before_geometry();
                self.begin(
                    GestureKind::SelectionMove,
                    event.position,
                    event.button,
                    window,
                    cx,
                );
            }
        }
        true
    }

    pub(super) fn begin_marquee(
        &mut self,
        start: Point<f32>,
        additive: bool,
        cx: &mut Context<Self>,
    ) {
        self.marquee = Some(Marquee::new(
            crate::scene::bezier::local(start),
            self.selection_ids(),
            additive,
        ));
        if !additive {
            self.select(None, cx);
        }
    }

    pub(super) fn start_marquee(
        &mut self,
        event: &gpui::MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.begin_marquee(
            self.board_point(None, event.position),
            event.modifiers.shift,
            cx,
        );
        self.begin(
            GestureKind::Marquee,
            event.position,
            event.button,
            window,
            cx,
        );
    }

    pub(super) fn move_marquee(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let end = self.board_point(None, position);
        let Some(mut marquee) = self.marquee.take() else {
            return;
        };
        let boards = self
            .boards
            .iter()
            .filter(|b| self.layer_editable(b.id))
            .map(|b| (b.id, b.rect));
        let objects = self
            .model
            .shapes
            .iter()
            .map(|s| s.id)
            .chain(self.model.texts.iter().map(|t| t.id))
            .filter(|id| self.layer_editable(*id))
            .filter_map(|id| Some((id, self.world_rect(id)?, self.object_rotation(id))));
        let ids = marquee.update(
            crate::scene::bezier::local(end),
            self.model.view.zoom,
            boards,
            objects,
            |id| self.group_target(id),
        );
        self.marquee = Some(marquee);
        if let Some(ids) = ids {
            self.set_selection(ids, cx);
        }
    }

    pub(super) fn move_selection(&mut self, delta: Point<f32>) {
        self.model
            .move_selection(&self.batch_before, crate::scene::bezier::local(delta));
    }

    pub(super) fn finish_selection_move(&mut self, cx: &mut Context<Self>) {
        let before = std::mem::take(&mut self.batch_before);
        if self.batch_changed(&before, cx) {
            self.model.finish_selection_move(before);
            self.set_selection(self.selection_ids(), cx);
        }
    }

    pub(super) fn selection_overlay(&self) -> Div {
        let mut overlay = div().absolute().inset_0();
        let outline = |r: Rect| {
            let p = self.view.screen(point(r.x, r.y));
            div()
                .absolute()
                .left(px(p.x))
                .top(px(p.y))
                .w(px((r.width * self.view.zoom).max(1.)))
                .h(px((r.height * self.view.zoom).max(1.)))
                .border_1()
                .border_color(ACCENT.color())
        };
        if !self.multi_selection.is_empty() {
            let mut union: Option<Rect> = None;
            for id in &self.multi_selection {
                if let Some(r) = self.world_bounds(*id) {
                    let id = *id;
                    overlay = overlay.child(
                        outline(r)
                            .debug_selector(move || format!("multi-selection-object-{id}"))
                            .border_2(),
                    );
                    union = Some(match union {
                        None => r,
                        Some(a) => {
                            let x = a.x.min(r.x);
                            let y = a.y.min(r.y);
                            Rect {
                                x,
                                y,
                                width: (a.x + a.width).max(r.x + r.width) - x,
                                height: (a.y + a.height).max(r.y + r.height) - y,
                            }
                        }
                    });
                }
            }
            if let Some(r) = union {
                overlay =
                    overlay.child(outline(r).debug_selector(|| "multi-selection-bounds".into()));
            }
        }
        if let Some(m) = &self.marquee {
            overlay = overlay.child(
                outline(m.rect)
                    .bg(Color::Accent.color().opacity(0.0941))
                    .debug_selector(|| "selection-marquee".into()),
            );
        }
        overlay
    }

    pub(super) fn selection_key(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.gesture.is_some() || self.bezier_draft.is_some() || self.tools.drawing.is_some() {
            return false;
        }
        let modifiers = event.keystroke.modifiers;
        if modifiers.alt {
            return false;
        }
        let command = modifiers.secondary();
        if !command && (modifiers.control || modifiers.platform) {
            return false;
        }
        if !command && self.vector_edit.is_some() {
            if matches!(event.keystroke.key.as_str(), "escape" | "enter") {
                self.exit_vector_edit(cx);
                cx.stop_propagation();
                return true;
            }
            if self.active_node().is_none()
                && matches!(event.keystroke.key.as_str(), "delete" | "backspace")
            {
                cx.stop_propagation();
                return true;
            }
        }
        if !command && self.active_node().is_some() {
            match event.keystroke.key.as_str() {
                "backspace" | "delete" => {
                    self.run_node_action(shapes::NodeAction::Delete, cx);
                    cx.stop_propagation();
                    return true;
                }
                "left" | "right" | "up" | "down" => {
                    let step = if modifiers.shift { 10. } else { 1. };
                    let delta = match event.keystroke.key.as_str() {
                        "left" => point(-step, 0.),
                        "right" => point(step, 0.),
                        "up" => point(0., -step),
                        _ => point(0., step),
                    };
                    self.nudge_node(delta, cx);
                    cx.stop_propagation();
                    return true;
                }
                _ => {}
            }
        }
        match (event.keystroke.key.as_str(), command) {
            ("a" | "A", false) if modifiers.shift => self.enable_auto_layout(window, cx),
            ("g", true) if modifiers.shift => self.ungroup_selection(cx),
            ("g", true) => self.group_selection(cx),
            ("[" | "{", true) => self.shift_layers(false, modifiers.shift, cx),
            ("]" | "}", true) => self.shift_layers(true, modifiers.shift, cx),
            ("f2", false) => {
                if self.selection_ids().len() == 1 {
                    self.begin_rename(*self.selection_ids().first().unwrap(), window, cx);
                }
            }
            ("a", true) => {
                let ids = self
                    .boards
                    .iter()
                    .map(|b| b.id)
                    .chain(self.shapes.iter().map(|s| s.id))
                    .chain(self.texts.iter().map(|t| t.id))
                    .chain(self.hierarchy.groups.keys().copied())
                    .collect();
                self.set_selection(ids, cx);
            }
            ("h" | "H", false) if modifiers.shift => self.flip_selection(true, cx),
            ("v" | "V", false) if modifiers.shift => self.flip_selection(false, cx),
            ("x", true) => self.cut_selection(cx),
            ("c", true) => self.copy_selection(cx),
            ("v", true) if modifiers.shift => self.paste_in_place(window, cx),
            ("v", true) => self.paste_selection(window, cx),
            ("d", true) => self.duplicate_selection(window, cx),
            ("left" | "right" | "up" | "down", false) => {
                let step = if modifiers.shift { 10. } else { 1. };
                let delta = match event.keystroke.key.as_str() {
                    "left" => point(-step, 0.),
                    "right" => point(step, 0.),
                    "up" => point(0., -step),
                    _ => point(0., step),
                };
                self.batch_before = self.before_geometry();
                self.move_selection(delta);
                self.finish_selection_move(cx);
                self.sync_fields(cx);
            }
            _ => return false,
        }
        cx.stop_propagation();
        window.prevent_default();
        cx.notify();
        true
    }
}

#[cfg(test)]
mod tests;
