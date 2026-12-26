use super::*;
use crate::scene::bezier::local;
use rovar_core::selection::resize::Drag;

impl Workspace {
    pub(in crate::editor) fn snap_box_rect(
        &mut self,
        start: Point<f32>,
        end: Point<f32>,
        square: bool,
    ) -> Rect {
        self.snapping
            .snap_box_rect(self.view.zoom, local(start), local(end), square)
    }

    pub(in crate::editor) fn resize_with_snapping(
        &mut self,
        id: usize,
        original: Rect,
        handle: Handle,
        delta: Point<f32>,
        shift: bool,
    ) -> Rect {
        let parent = self.object_rect(id).and_then(|(p, _)| p);
        let origin = self.parent_origin(parent);
        let world = Rect {
            x: original.x + origin.x,
            y: original.y + origin.y,
            ..original
        };
        let locked = self.layer_info(id).is_some_and(|(s, _)| s.aspect_locked);
        let drag = Drag::single(world, handle, self.object_rotation(id), shift, locked);
        let rect = self.resize_bounds_with_snapping(drag, delta);
        Rect {
            x: rect.x - origin.x,
            y: rect.y - origin.y,
            ..rect
        }
    }

    pub(in crate::editor) fn resize_bounds_with_snapping(
        &mut self,
        drag: Drag,
        delta: Point<f32>,
    ) -> Rect {
        self.snapping
            .resize_bounds_with_snapping(self.view.zoom, drag, local(delta))
    }
}
