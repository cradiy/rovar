pub(crate) use rovar_core::bezier::{Node, Nodes, smooth_node, split_segment};
pub(crate) use rovar_core::geometry::{Point, point};

pub(crate) fn local(p: gpui::Point<f32>) -> Point {
    point(p.x, p.y)
}
pub(crate) fn ui(p: Point) -> gpui::Point<f32> {
    gpui::point(p.x, p.y)
}

pub(crate) fn distance_to_segment(
    p: gpui::Point<f32>,
    a: gpui::Point<f32>,
    b: gpui::Point<f32>,
) -> f32 {
    rovar_core::bezier::distance_to_segment(local(p), local(a), local(b))
}
pub(crate) fn nearest_segment(
    nodes: &[Node],
    closed: bool,
    p: gpui::Point<f32>,
    tolerance: f32,
) -> Option<(usize, f32)> {
    rovar_core::bezier::nearest_segment(nodes, closed, local(p), tolerance)
}
