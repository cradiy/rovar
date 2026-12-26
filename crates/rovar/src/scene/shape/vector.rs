use super::*;
use crate::scene::bezier::{self, Node};

impl Shape {
    pub fn editable_closed(&self) -> bool {
        self.kind.editable_closed(self.closed)
    }

    /// Generate editing handles without changing the primitive or its history.
    pub fn editable_nodes(&self) -> Vec<Node> {
        if self.kind.is_asset() {
            return Vec::new();
        }
        if self.kind.is_polygon() {
            return self
                .polygon_points()
                .into_iter()
                .map(|p| Node::corner(p.in_rect(self.rect)))
                .collect();
        }
        if self.kind == ShapeKind::Arrow && self.points.0.len() >= 2 {
            let a = self.points.0[0].in_rect(self.rect);
            let b = self.points.0[1].in_rect(self.rect);
            let [left, right] = rovar_core::path::arrow_wings(a, b, self.stroke.width);
            return [a, b, left, b, right].map(Node::corner).to_vec();
        }
        if self.kind == ShapeKind::Bezier {
            return self.world_nodes();
        }
        if self.kind.is_path() {
            return self
                .points
                .0
                .iter()
                .map(|p| Node::corner(p.in_rect(self.rect)))
                .collect();
        }
        rovar_core::path::primitive(self.rect, self.kind, self.displayed_radii())
    }

    pub fn apply_vector_nodes(&mut self, nodes: &[Node], closed: bool) {
        if self.kind != ShapeKind::Bezier {
            self.stroke.align = StrokeAlign::Center;
        }
        self.kind = ShapeKind::Bezier;
        self.set_bezier(nodes, closed);
    }
}

pub(crate) fn arrow_wings(a: Point<f32>, b: Point<f32>, width: f32) -> [Point<f32>; 2] {
    rovar_core::path::arrow_wings(bezier::local(a), bezier::local(b), width).map(bezier::ui)
}

impl Shape {
    pub fn polygon_points(&self) -> Vec<bezier::Point> {
        rovar_core::path::polygon_points(
            self.vertices,
            self.kind == ShapeKind::Star,
            self.inner_radius,
            self.mirrored,
        )
    }
}
