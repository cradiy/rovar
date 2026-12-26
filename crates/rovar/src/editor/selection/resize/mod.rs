use super::*;
use crate::scene::bezier::local as core_point;
use rovar_core::selection::resize::{Drag, Item, numeric};

#[cfg(test)]
mod tests;
mod view;

pub(in crate::editor) struct Resize {
    items: Vec<Item>,
    before: Vec<Change>,
}

impl Workspace {
    fn selection_resize_items(&self) -> Vec<Item> {
        self.operation_ids()
            .into_iter()
            .filter_map(|id| {
                let (parent, local) = self.object_rect(id)?;
                Some(Item {
                    id,
                    parent,
                    local,
                    world: self.world_rect(id)?,
                    // Non-uniform scaling of a rotated rectangle would require shear.
                    proportional: self
                        .layer_info(id)
                        .is_some_and(|(s, _)| s.rotation != 0. || s.aspect_locked),
                })
            })
            .collect()
    }

    fn transform_selection_items(
        &mut self,
        items: &[Item],
        original: Rect,
        rect: Rect,
        scale: rovar_core::geometry::Point,
    ) {
        for item in items {
            let origin = core_point(self.parent_origin(item.parent));
            self.set_object_rect(
                item.id,
                item.parent,
                item.transformed(original, rect, scale, origin),
            );
        }
    }

    pub(in crate::editor) fn set_boolean_numeric(
        &mut self,
        id: usize,
        property: Property,
        value: f32,
    ) {
        let Some(original) = self.boolean_property_bounds(id) else {
            return;
        };
        let items = self.selection_resize_items();
        if items.is_empty() || items.iter().any(|item| !self.layer_editable(item.id)) {
            return;
        }
        let Some((rect, scale)) = numeric(&items, original, property, value) else {
            return;
        };
        self.transform_selection_items(&items, original, rect, scale);
    }

    fn selection_resize_bounds(&self) -> Option<Rect> {
        if self.multi_selection.is_empty()
            || self
                .operation_ids()
                .iter()
                .any(|id| !self.layer_editable(*id) || self.is_layout_flow_item(*id))
        {
            return None;
        }
        self.selection_ids()
            .into_iter()
            .filter_map(|id| self.world_bounds(id))
            .reduce(layout::union)
            .filter(|r| r.width > 0. && r.height > 0.)
    }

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
