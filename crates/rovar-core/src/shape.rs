use crate::{
    bezier::Node,
    geometry::{Point, Rect},
    paint::{FillMode, LinearGradient, Rgba, Stroke, rgb},
    path::PathPoints,
};
use std::sync::Arc;
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ShapeKind {
    Rectangle,
    Ellipse,
    Polygon,
    Star,
    Arrow,
    Image,
    Svg,
    Video,
    Audio,
    Line,
    Pen,
    Bezier,
}

impl ShapeKind {
    pub fn is_path(self) -> bool {
        matches!(self, Self::Line | Self::Arrow | Self::Pen | Self::Bezier)
    }
    pub fn is_line(self) -> bool {
        matches!(self, Self::Line | Self::Arrow)
    }
    pub fn is_polygon(self) -> bool {
        matches!(self, Self::Polygon | Self::Star)
    }
    pub fn is_asset(self) -> bool {
        matches!(self, Self::Image | Self::Video | Self::Audio | Self::Svg)
    }
    pub fn is_playable(self) -> bool {
        matches!(self, Self::Video | Self::Audio)
    }
    pub fn supports_corners(self) -> bool {
        matches!(self, Self::Rectangle | Self::Image)
    }
    pub fn supports_stroke_alignment(self) -> bool {
        !self.is_path() && !self.is_polygon()
    }
    pub fn can_fill(self, closed: bool) -> bool {
        !self.is_asset() && (!self.is_path() || (self == Self::Bezier && closed))
    }
    pub fn editable_closed(self, closed: bool) -> bool {
        matches!(self, Self::Rectangle | Self::Ellipse) || self.is_polygon() || closed
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum StrokeAlign {
    Inside,
    Center,
    Outside,
}
impl StrokeAlign {
    pub fn outset(self, width: f32) -> f32 {
        match self {
            Self::Inside => 0.,
            Self::Center => width / 2.,
            Self::Outside => width,
        }
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(bound(serialize = "", deserialize = ""))]
pub struct Artboard<A> {
    #[serde(default, skip_serializing_if = "uuid::Uuid::is_nil")]
    pub uid: uuid::Uuid,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color_style: Option<String>,
    pub id: usize,
    pub layer: crate::layer::LayerState,
    pub name: String,
    pub rect: Rect,
    pub color: Rgba,
    pub fill_mode: FillMode,
    pub gradient: LinearGradient,
    pub image_fill: crate::image_fill::ImageFill<A>,
    #[serde(default = "crate::paint::enabled")]
    pub fill_enabled: bool,
    #[serde(default = "crate::paint::opacity")]
    pub fill_opacity: f32,
    #[serde(default)]
    pub fill_hidden: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fill_layers: Vec<crate::paint::Fill<A>>,
}

impl<A> Artboard<A> {
    pub fn editable_color(&self, stop: usize) -> Rgba {
        if let FillMode::Points(g) = self.fill_mode {
            return g.points[stop.min(3)].color;
        }
        if self.fill_mode == FillMode::Linear {
            self.gradient
                .stop(stop)
                .unwrap_or(&self.gradient.stops()[0])
                .color
        } else {
            self.color
        }
    }

    pub fn editable_color_mut(&mut self, stop: usize) -> Option<&mut Rgba> {
        match &mut self.fill_mode {
            FillMode::Points(g) => g.points.get_mut(stop).map(|p| &mut p.color),
            FillMode::Linear => self.gradient.stop_mut(stop).map(|s| &mut s.color),
            _ => Some(&mut self.color),
        }
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(bound(serialize = "", deserialize = ""))]
pub struct Shape<A> {
    #[serde(default, skip_serializing_if = "uuid::Uuid::is_nil")]
    pub uid: uuid::Uuid,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color_style: Option<String>,
    pub id: usize,
    pub layer: crate::layer::LayerState,
    pub board: Option<usize>,
    pub name: String,
    pub kind: ShapeKind,
    pub vertices: usize,
    pub inner_radius: f32,
    pub mirrored: [bool; 2],
    #[serde(skip)]
    pub asset: Option<A>,
    #[serde(default)]
    pub media_placement: crate::image_fill::Placement,
    pub image_fill: crate::image_fill::ImageFill<A>,
    pub points: PathPoints,
    pub nodes: crate::bezier::Nodes,
    pub closed: bool,
    pub rect: Rect,
    pub radius: f32,
    pub independent_corners: bool,
    // Clockwise from top left. Initialized on first switch, retained thereafter.
    pub corners: Option<[f32; 4]>,
    pub fill_enabled: bool,
    #[serde(default = "crate::paint::opacity")]
    pub fill_opacity: f32,
    #[serde(default)]
    pub fill_hidden: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fill_layers: Vec<crate::paint::Fill<A>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stroke_layers: Vec<Stroke>,
    pub stroke: Stroke,
    pub color: Rgba,
    pub fill_mode: FillMode,
    pub gradient: LinearGradient,
}

impl<A> Shape<A> {
    pub fn stroke_alignment(&self, stroke: &Stroke) -> StrokeAlign {
        if self.kind.supports_stroke_alignment() {
            stroke.align
        } else {
            StrokeAlign::Center
        }
    }
    pub fn stroke_outset(&self) -> f32 {
        std::iter::once(&self.stroke)
            .chain(&self.stroke_layers)
            .filter(|s| s.enabled)
            .map(|s| self.stroke_alignment(s).outset(s.width))
            .fold(0., f32::max)
    }
    pub fn named(
        uid: uuid::Uuid,
        name: String,
        id: usize,
        board: Option<usize>,
        kind: ShapeKind,
        rect: Rect,
    ) -> Self {
        Self {
            uid,
            color_style: None,
            id,
            layer: Default::default(),
            board,
            kind,
            vertices: if kind == ShapeKind::Star { 5 } else { 3 },
            inner_radius: 0.45,
            mirrored: [false; 2],
            asset: None,
            media_placement: Default::default(),
            image_fill: Default::default(),
            points: PathPoints::default(),
            nodes: Default::default(),
            closed: false,
            rect,
            name,
            radius: 0.,
            independent_corners: false,
            corners: None,
            fill_enabled: true,
            fill_opacity: 1.,
            fill_hidden: false,
            fill_layers: Vec::new(),
            stroke_layers: Vec::new(),
            stroke: Stroke::default(),
            color: rgb(0xd9d9d9),
            fill_mode: FillMode::Solid,
            gradient: LinearGradient::default(),
        }
    }
    pub fn set_path(&mut self, points: impl Iterator<Item = Point>) {
        if let Some((rect, points)) = PathPoints::normalize(points, self.kind.is_line()) {
            self.rect = rect;
            self.points = points;
        }
    }
    pub fn path_point(&self, index: usize) -> Point {
        self.points.0[index].in_rect(self.rect)
    }
    pub fn display_path_point(&self, index: usize) -> Point {
        crate::geometry::around(
            self.path_point(index),
            crate::geometry::center(self.rect),
            self.layer.rotation,
        )
    }
    /// Recomputing a path's bounds moves its pivot. Offset its box so unchanged
    /// nodes remain in the same displayed positions under the existing angle.
    pub fn preserve_rotation_pivot(&mut self, original_center: Point) {
        let center = crate::geometry::center(self.rect);
        let offset = crate::geometry::around(center, original_center, self.layer.rotation) - center;
        self.rect.x += offset.x;
        self.rect.y += offset.y;
    }
    pub fn set_endpoint(&mut self, index: usize, p: Point) {
        let mut points = [self.path_point(0), self.path_point(1)];
        points[index] = p;
        self.set_path(points.into_iter());
    }
    pub fn can_fill(&self) -> bool {
        self.kind.can_fill(self.closed)
    }
    pub fn world_nodes(&self) -> Vec<crate::bezier::Node> {
        self.nodes
            .0
            .iter()
            .map(|node| node.map(|p| p.in_rect(self.rect)))
            .collect()
    }
    pub fn set_bezier(&mut self, nodes: &[crate::bezier::Node], closed: bool) {
        self.closed = closed;
        if let Some((rect, points)) = PathPoints::normalize(
            crate::bezier::extrema(nodes, closed).into_iter(),
            self.kind.is_line(),
        ) {
            self.rect = rect;
            self.points = points;
        }
        self.nodes = crate::bezier::Nodes(Arc::new(
            nodes
                .iter()
                .map(|node| node.map(|p| p.relative_to(self.rect)))
                .collect(),
        ));
    }
    pub fn paint_mode(&self, stroke: bool) -> FillMode {
        if stroke {
            self.stroke.fill_mode
        } else {
            self.fill_mode
        }
    }
    pub fn paint_gradient(&self, stroke: bool) -> &LinearGradient {
        if stroke {
            &self.stroke.gradient
        } else {
            &self.gradient
        }
    }
    pub fn paint_gradient_mut(&mut self, stroke: bool) -> &mut LinearGradient {
        if stroke {
            &mut self.stroke.gradient
        } else {
            &mut self.gradient
        }
    }
    pub fn paint_color(&self, stop: usize, stroke: bool) -> Rgba {
        if let FillMode::Points(g) = self.paint_mode(stroke) {
            return g.points[stop.min(3)].color;
        }
        let gradient = self.paint_gradient(stroke);
        if self.paint_mode(stroke) == FillMode::Linear {
            gradient.stop(stop).unwrap_or(&gradient.stops()[0]).color
        } else if stroke {
            self.stroke.color
        } else {
            self.color
        }
    }
    pub fn paint_color_mut(&mut self, stop: usize, stroke: bool) -> Option<&mut Rgba> {
        let (mode, gradient, color) = if stroke {
            (
                &mut self.stroke.fill_mode,
                &mut self.stroke.gradient,
                &mut self.stroke.color,
            )
        } else {
            (&mut self.fill_mode, &mut self.gradient, &mut self.color)
        };
        match mode {
            FillMode::Points(g) => g.points.get_mut(stop).map(|p| &mut p.color),
            FillMode::Linear => gradient.stop_mut(stop).map(|s| &mut s.color),
            _ => Some(color),
        }
    }
    pub fn set_independent_corners(&mut self, independent: bool) {
        if independent {
            self.corners.get_or_insert([self.radius; 4]);
        }
        self.independent_corners = independent;
    }
    pub fn displayed_radii(&self) -> [f32; 4] {
        let radii = if self.independent_corners {
            self.corners.unwrap_or([self.radius; 4])
        } else {
            [self.radius; 4]
        };
        // Clamp each corner to half the short edge, preserving stored values.
        radii.map(|r| r.min(self.rect.width / 2.).min(self.rect.height / 2.))
    }
}
impl<A> Shape<A> {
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
            let [left, right] = crate::path::arrow_wings(a, b, self.stroke.width);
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
        crate::path::primitive(self.rect, self.kind, self.displayed_radii())
    }

    pub fn apply_vector_nodes(&mut self, nodes: &[Node], closed: bool) {
        if self.kind != ShapeKind::Bezier {
            self.stroke.align = StrokeAlign::Center;
        }
        self.kind = ShapeKind::Bezier;
        self.set_bezier(nodes, closed);
    }
}

impl<A> Shape<A> {
    /// Reflect the shape about the selection bounds, retaining parent-local coordinates.
    pub fn flip(&mut self, mut rect: Rect, bounds: Rect, origin: Point, horizontal: bool) {
        if horizontal {
            rect.x = bounds.x * 2. + bounds.width - rect.x - rect.width;
        } else {
            rect.y = bounds.y * 2. + bounds.height - rect.y - rect.height;
        }
        rect.x -= origin.x;
        rect.y -= origin.y;
        self.rect = rect;
        self.layer.rotation = crate::geometry::normalize(-self.layer.rotation);
        if self.kind.is_polygon() {
            self.mirrored[usize::from(!horizontal)] ^= true;
        }
        let mirror = |p: Point| {
            use crate::geometry::point;
            if horizontal {
                point(1. - p.x, p.y)
            } else {
                point(p.x, 1. - p.y)
            }
        };
        self.points.0 = Arc::new(self.points.0.iter().copied().map(mirror).collect());
        self.nodes.0 = Arc::new(self.nodes.0.iter().map(|n| n.map(mirror)).collect());
        if let Some(c) = self.corners {
            self.corners = Some(if horizontal {
                [c[1], c[0], c[3], c[2]]
            } else {
                [c[3], c[2], c[1], c[0]]
            });
        }
        for gradient in [&mut self.gradient, &mut self.stroke.gradient] {
            gradient.angle = (if horizontal {
                -gradient.angle
            } else {
                180. - gradient.angle
            })
            .rem_euclid(360.);
        }
    }

    pub fn polygon_points(&self) -> Vec<Point> {
        crate::path::polygon_points(
            self.vertices,
            self.kind == ShapeKind::Star,
            self.inner_radius,
            self.mirrored,
        )
    }
}

pub fn supports_boolean<A>(shape: &Shape<A>) -> bool {
    matches!(
        shape.kind,
        ShapeKind::Rectangle | ShapeKind::Ellipse | ShapeKind::Polygon | ShapeKind::Star
    ) || (shape.kind == ShapeKind::Bezier && shape.closed && shape.nodes.0.len() >= 2)
}

pub fn is_boolean<A>(h: &crate::layer::Hierarchy<A>, id: usize) -> bool {
    h.groups.get(&id).is_some_and(|g| g.boolean.is_some())
}
