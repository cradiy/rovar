use super::*;

#[cfg(test)]
mod tests;
mod view;

use crate::scene::bezier::{local as model, ui};
#[cfg(test)]
use rovar_core::drawing::corners::ARC_OFFSET;
use rovar_core::drawing::corners::{self, Target};
type Edit = corners::Edit<std::sync::Arc<crate::asset::FileAsset>>;

pub(in crate::editor) struct State {
    hover: Option<Target>,
    drag: Option<Edit>,
    edit: Option<Edit>,
    input: Entity<TextInput>,
    invalid: bool,
    _subscriptions: Vec<Subscription>,
}

impl State {
    pub fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self {
        let input = cx.new(TextInput::new);
        let submit = cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| {
            if matches!(event, InputEvent::Submit(_)) && this.finish_corner_input(true, cx) {
                this.focus.focus(window, cx);
            }
        });
        let blur = cx.on_blur(&input.focus_handle(cx), window, |this, _, cx| {
            if !this.finish_corner_input(true, cx) {
                this.finish_corner_input(false, cx);
            }
        });
        Self {
            input,
            hover: None,
            drag: None,
            edit: None,
            invalid: false,
            _subscriptions: vec![submit, blur],
        }
    }

    pub fn editing(&self) -> bool {
        self.edit.is_some()
    }
    pub fn clear_hover(&mut self) -> bool {
        self.hover.take().is_some()
    }

    fn active(&self) -> Option<Target> {
        self.drag
            .as_ref()
            .or(self.edit.as_ref())
            .map(|e| e.target)
            .or(self.hover)
    }
}

impl Workspace {
    fn corner_shape(&self, cx: &gpui::App) -> Option<&Shape> {
        if !self.multi_selection.is_empty()
            || self.vector_edit.is_some()
            || self.space_down
            || self.tools.hand
            || self.tools.drawing.is_some()
            || self.preview_read_only()
            || self.image_crop.is_some()
            || self.colors.dialog.is_some()
            || self.assets.dialog.is_some()
            || uic::components::context_menu::is_open(cx)
            || self
                .gesture
                .is_some_and(|g| !matches!(g.kind, GestureKind::CornerRadius))
        {
            return None;
        }
        self.selected_shape().filter(|shape| {
            corners::available(shape, self.view.zoom) && self.layer_editable(shape.id)
        })
    }

    fn corner_point(&self, shape: &Shape, corner: usize) -> Point<f32> {
        let origin = model(self.parent_origin(shape.board));
        self.view
            .screen(ui(corners::handle(shape, corner, origin, self.view.zoom)))
    }

    pub(in crate::editor) fn update_corner_hover(
        &mut self,
        position: Point<Pixels>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if self.corner_editor.drag.is_some() || self.corner_editor.editing() {
            return;
        }
        let local = (position - self.bounds.get().origin).map(f32::from);
        let (left, right) = self.canvas_insets();
        let visible = self.focus.is_focused(window)
            && self.bounds.get().contains(&position)
            && local.x >= left
            && local.x <= f32::from(self.bounds.get().size.width) - right
            && local.y >= 56.
            && local.y < f32::from(self.bounds.get().size.height) - 76.;
        let target = self.corner_shape(cx).filter(|_| visible).and_then(|shape| {
            corners::hit_test(shape.id, self.corner_editor.hover, model(local), |i| {
                model(self.corner_point(shape, i))
            })
        });
        if self.corner_editor.hover != target {
            self.corner_editor.hover = target;
            cx.notify();
        }
    }

    fn begin_corner_radius(
        &mut self,
        target: Target,
        event: &gpui::MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.gesture.is_some() {
            return;
        }
        let Some(original) = self.corner_shape(cx).filter(|s| s.id == target.id).cloned() else {
            return;
        };
        if self.selection_pointer(target.id, event, window, cx) {
            return;
        }
        if event.click_count >= 2 {
            self.finish_corner_input(false, cx);
            self.enter_vector_edit(target.id, window, cx);
            cx.stop_propagation();
            return;
        }
        self.finish_corner_input(false, cx);
        self.corner_editor.drag = Some(Edit::new(target, original, event.modifiers.alt));
        self.begin(
            GestureKind::CornerRadius,
            event.position,
            event.button,
            window,
            cx,
        );
    }

    pub(in crate::editor) fn move_corner_radius(
        &mut self,
        delta: Point<f32>,
        cx: &mut Context<Self>,
    ) {
        let Some(edit) = self.corner_editor.drag.as_mut() else {
            return;
        };
        let Some(shape) = self
            .model
            .shapes
            .iter_mut()
            .find(|s| s.id == edit.target.id)
        else {
            return;
        };
        edit.drag(
            shape,
            model(delta),
            self.model.view.zoom,
            self.snapping.bypass,
        );
        self.sync_fields(cx);
    }

    pub(in crate::editor) fn commit_corner_radius(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let click = self
            .corner_editor
            .drag
            .as_ref()
            .filter(|edit| edit.is_click())
            .map(|edit| (edit.target, edit.single));
        self.finish_corner_radius(true, cx);
        if let Some((target, single)) = click {
            self.edit_corner_radius(target, single, window, cx);
        }
    }

    pub(in crate::editor) fn finish_corner_radius(&mut self, commit: bool, cx: &mut Context<Self>) {
        if let Some(edit) = self.corner_editor.drag.take()
            && let Some(index) = self.shapes.iter().position(|s| s.id == edit.target.id)
        {
            if !commit {
                self.shapes[index] = edit.original;
            } else if self.shapes[index] != edit.original {
                self.history.borrow_mut().record(
                    vec![Change::Shape {
                        id: edit.target.id,
                        index,
                        value: Some(Box::new(edit.original)),
                    }],
                    None,
                );
            }
            self.sync_fields(cx);
        }
    }

    fn edit_corner_radius(
        &mut self,
        target: Target,
        alt: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.gesture.is_some() {
            return;
        }
        let Some(original) = self.corner_shape(cx).filter(|s| s.id == target.id).cloned() else {
            return;
        };
        let value = original.displayed_radii()[target.corner].to_string();
        self.corner_editor
            .input
            .update(cx, |input, cx| input.set_value(value, cx));
        self.corner_editor.edit = Some(Edit::new(target, original, alt));
        self.corner_editor.invalid = false;
        self.corner_editor.input.focus_handle(cx).focus(window, cx);
        cx.notify();
    }

    pub(in crate::editor) fn finish_corner_input(
        &mut self,
        commit: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(edit) = self.corner_editor.edit.as_ref() else {
            return true;
        };
        let unchanged =
            self.corner_editor.input.read(cx).value().as_ref() == edit.value().to_string();
        if !commit
            || unchanged
            || self.selected_shape != Some(edit.target.id)
            || !self.layer_editable(edit.target.id)
        {
            self.corner_editor.edit = None;
            self.corner_editor.invalid = false;
            cx.notify();
            return true;
        }
        let value = edit.parse(self.corner_editor.input.read(cx).value().as_ref());
        let Some(value) = value else {
            self.corner_editor.invalid = true;
            cx.notify();
            return false;
        };
        let edit = self.corner_editor.edit.take().unwrap();
        self.corner_editor.invalid = false;
        if let Some(index) = self.shapes.iter().position(|s| s.id == edit.target.id) {
            let before = self.shapes[index].clone();
            edit.apply(&mut self.shapes[index], value, false);
            if self.shapes[index] != before {
                self.history.borrow_mut().record(
                    vec![Change::Shape {
                        id: edit.target.id,
                        index,
                        value: Some(Box::new(before)),
                    }],
                    None,
                );
            }
        }
        self.sync_fields(cx);
        cx.notify();
        true
    }
}
