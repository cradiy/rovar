pub(crate) use rovar_core::bezier::{Node, Nodes};
pub(crate) use rovar_core::geometry::{Point, point};

pub(crate) fn local(p: gpui::Point<f32>) -> Point {
    point(p.x, p.y)
}
pub(crate) fn ui(p: Point) -> gpui::Point<f32> {
    gpui::point(p.x, p.y)
}
