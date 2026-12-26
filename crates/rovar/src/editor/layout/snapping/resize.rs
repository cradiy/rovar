use super::*;
use crate::scene::bezier::{local, ui};
use rovar_core::selection::{drag_rect, resize::Drag};

impl Workspace {
    pub(in crate::editor) fn snap_box_rect(
        &mut self,
        start: Point<f32>,
        mut end: Point<f32>,
        square: bool,
    ) -> Rect {
        if end == start {
            self.snapping.guides.clear();
            return drag_rect(local(start), local(end));
        }
        let sign = point(
            if end.x < start.x { -1. } else { 1. },
            if end.y < start.y { -1. } else { 1. },
        );
        if square {
            let side = (end.x - start.x).abs().max((end.y - start.y).abs());
            end = start + sign * side;
        }
        end = self.snap_point(end, [true, true], square.then_some(sign));
        let rect = drag_rect(local(start), local(end));
        // Size clamping can reject a reference beyond the supported dimensions.
        let endpoint = point(
            if end.x < start.x {
                rect.x
            } else {
                rect.x + rect.width
            },
            if end.y < start.y {
                rect.y
            } else {
                rect.y + rect.height
            },
        );
        self.point_guides(endpoint, [true, true]);
        self.extend_snap_guides(rect);
        rect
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
        let (rect, guides) = drag.apply(local(delta), self.view.zoom, |end, axes, direction| {
            local(self.snap_point(ui(end), axes, direction.map(ui)))
        });
        if let Some(guides) = guides {
            self.point_guides(ui(guides.endpoint), guides.axes);
            self.extend_snap_guides(guides.bounds);
        }
        rect
    }
}
