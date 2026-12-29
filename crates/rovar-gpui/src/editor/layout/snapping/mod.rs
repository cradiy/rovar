use super::measurement::dimension_overlay;
use super::*;
use crate::scene::bezier::{local, ui};
use crate::ui::theme::Color;
pub(in crate::editor) use rovar_core::snapping::Snapping;
mod resize;
impl Workspace {
    pub(in crate::editor) fn begin_snapping(&mut self, kind: GestureKind) {
        let ids: BTreeSet<_> = match kind {
            GestureKind::SelectionMove | GestureKind::SelectionResize { .. } => {
                self.selection_ids()
            }
            GestureKind::Move { id, .. }
            | GestureKind::Resize { id, .. }
            | GestureKind::Text { id, .. }
            | GestureKind::Shape { id, .. }
            | GestureKind::LineEnd { id, .. } => BTreeSet::from([id]),
            GestureKind::Draw
                if matches!(
                    self.tools.drawing,
                    Some(
                        DrawTool::Board
                            | DrawTool::Text
                            | DrawTool::Shape(
                                ShapeKind::Rectangle
                                    | ShapeKind::Ellipse
                                    | ShapeKind::Line
                                    | ShapeKind::Arrow
                                    | ShapeKind::Polygon
                                    | ShapeKind::Star
                            )
                    )
                ) =>
            {
                BTreeSet::new()
            }
            _ => return self.snapping.clear(),
        };
        let measure_spacing = matches!(
            kind,
            GestureKind::SelectionMove
                | GestureKind::Move { .. }
                | GestureKind::Text { handle: None, .. }
                | GestureKind::Shape { handle: None, .. }
        );
        self.model
            .prepare_snapping(&mut self.snapping, &ids, measure_spacing);
    }
    pub(in crate::editor) fn snap_point(
        &mut self,
        p: Point<f32>,
        axes: [bool; 2],
        direction: Option<Point<f32>>,
    ) -> Point<f32> {
        ui(self
            .snapping
            .snap_point(self.view.zoom, local(p), axes, direction.map(local)))
    }

    pub(in crate::editor) fn snap_delta(&mut self, delta: Point<f32>) -> Point<f32> {
        ui(self.snapping.snap_delta(self.view.zoom, local(delta)))
    }
    pub(in crate::editor) fn snap_guides(&self) -> Div {
        let mut el = div().absolute().inset_0();
        for g in self.snapping.guides() {
            let start = self.view.screen(if g.axis == 0 {
                point(g.value, g.low)
            } else {
                point(g.low, g.value)
            });
            let len = (g.high - g.low) * self.view.zoom;
            el = el.child(
                div()
                    .absolute()
                    .left(px(start.x))
                    .top(px(start.y))
                    .w(px(if g.axis == 0 { 1. } else { len }))
                    .h(px(if g.axis == 0 { len } else { 1. }))
                    .bg(Color::Component.color().opacity(0.8000)),
            );
        }
        el.child(dimension_overlay(
            self.view,
            self.snapping.gaps().to_vec(),
            None,
        ))
    }
}

#[cfg(test)]
mod tests;
