use super::*;
use rovar_core::selection::resize::{Drag, Item};

#[cfg(test)]
mod tests;
mod view;

pub(in crate::editor) struct Resize {
    items: Vec<Item>,
    before: Vec<Change>,
}

impl Workspace {
    fn begin_selection_resize(
        &mut self,
        handle: Handle,
        event: &gpui::MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.gesture.is_some() {
            return;
        }
        let Some(original) = self.selection_resize_bounds() else {
            return;
        };
        self.finish_spacing_input(false, cx);
        self.seal_text_edits(cx);
        let items = self.selection_resize_items();
        if items.is_empty() {
            return;
        }
        // Container resizing can reflow children; undo must restore them too.
        let before = self.geometry_changes(self.descendants(&self.selection_ids()));
        self.selection_resize = Some(Resize { items, before });
        self.begin(
            GestureKind::SelectionResize { original, handle },
            event.position,
            event.button,
            window,
            cx,
        );
    }

    pub(in crate::editor) fn resize_selection(
        &mut self,
        original: Rect,
        handle: Handle,
        delta: Point<f32>,
        shift: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(state) = self.selection_resize.take() else {
            return;
        };
        // Always start from the captured geometry, including translated group children.
        self.restore_batch(&state.before, cx);
        if delta.x == 0. && delta.y == 0. {
            self.snapping.clear_guides();
        } else {
            let proportional = shift || state.items.iter().any(|item| item.proportional);
            let drag = Drag::selection(original, handle, proportional, &state.items);
            let rect = self.resize_bounds_with_snapping(drag, delta);
            let scale = rovar_core::geometry::point(
                rect.width / original.width,
                rect.height / original.height,
            );
            self.transform_selection_items(&state.items, original, rect, scale);
        }
        self.selection_resize = Some(state);
        self.sync_fields(cx);
    }

    pub(in crate::editor) fn finish_selection_resize(
        &mut self,
        commit: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(state) = self.selection_resize.take() else {
            return;
        };
        if !commit {
            self.restore_batch(&state.before, cx);
        } else if self.batch_changed(&state.before, cx) {
            for item in &state.items {
                if let Some((_, after)) = self.object_rect(item.id) {
                    self.fix_layout_size(item.id, item.local, after);
                }
            }
            self.duplicate = None;
            self.history.borrow_mut().record(state.before, None);
        }
        self.sync_fields(cx);
    }
}
