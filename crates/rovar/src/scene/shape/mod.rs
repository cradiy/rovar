use crate::i18n::t;
use crate::scene::artboard::{FillMode, LinearGradient, Rect};
use gpui::{Background, Point, Rgba, rgb};
use std::sync::Arc;
mod vector;
pub(crate) use vector::arrow_wings;

pub(crate) use rovar_core::shape::{ShapeKind, StrokeAlign};
pub(crate) fn label(kind: ShapeKind) -> &'static str {
    match kind {
        ShapeKind::Rectangle => t("shape-rectangle"),
        ShapeKind::Ellipse => t("shape-ellipse"),
        ShapeKind::Polygon => t("shape-polygon"),
        ShapeKind::Star => t("shape-star"),
        ShapeKind::Arrow => t("shape-arrow"),
        ShapeKind::Image => t("shape-image"),
        ShapeKind::Svg => "SVG",
        ShapeKind::Video => t("shape-video"),
        ShapeKind::Audio => t("shape-audio"),
        ShapeKind::Line => t("shape-line"),
        ShapeKind::Pen => t("tool-pencil"),
        ShapeKind::Bezier => t("tool-pen"),
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Stroke {
    #[serde(default)]
    pub hidden: bool,
    #[serde(default = "super::paint_layers::opacity")]
    pub opacity: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color_style: Option<String>,
    pub enabled: bool,
    pub width: f32,
    pub align: StrokeAlign,
    #[serde(with = "crate::document::rgba")]
    pub color: Rgba,
    pub fill_mode: FillMode,
    pub gradient: LinearGradient,
}

impl Default for Stroke {
    fn default() -> Self {
        Self {
            opacity: 1.,
            hidden: false,
            color_style: None,
            enabled: false,
            width: 1.,
            align: StrokeAlign::Inside,
            color: rgb(0x27232f),
            fill_mode: FillMode::Solid,
            gradient: LinearGradient::default(),
        }
    }
}

impl Stroke {
    pub fn background(&self) -> Background {
        if self.hidden {
            return gpui::rgba(0).into();
        }
        let background: Background = match self.fill_mode {
            FillMode::Solid => self.color.into(),
            FillMode::Linear => self.gradient.background(),
            FillMode::Image | FillMode::Points(_) => gpui::rgba(0).into(),
        };
        background.opacity(self.opacity)
    }
    pub fn outset(&self) -> f32 {
        if !self.enabled {
            return 0.;
        }
        self.align.outset(self.width)
    }
}

pub(crate) use rovar_core::path::PathPoints;

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Shape {
    #[serde(default, skip_serializing_if = "uuid::Uuid::is_nil")]
    pub uid: uuid::Uuid,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color_style: Option<String>,
    pub id: usize,
    pub layer: crate::scene::layer::LayerState,
    pub board: Option<usize>,
    pub name: String,
    pub kind: ShapeKind,
    pub vertices: usize,
    pub inner_radius: f32,
    pub mirrored: [bool; 2],
    #[serde(skip)]
    pub asset: Option<std::sync::Arc<crate::asset::FileAsset>>,
    #[serde(default)]
    pub media_placement: crate::scene::image_fill::Placement,
    pub image_fill: crate::scene::image_fill::ImageFill,
    pub points: PathPoints,
    pub nodes: crate::scene::bezier::Nodes,
    pub closed: bool,
    pub rect: Rect,
    pub radius: f32,
    pub independent_corners: bool,
    // Clockwise from top left. Initialized on first switch, retained thereafter.
    pub corners: Option<[f32; 4]>,
    pub fill_enabled: bool,
    #[serde(default = "super::paint_layers::opacity")]
    pub fill_opacity: f32,
    #[serde(default)]
    pub fill_hidden: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fill_layers: Vec<super::paint_layers::Fill>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stroke_layers: Vec<Stroke>,
    pub stroke: Stroke,
    #[serde(with = "crate::document::rgba")]
    pub color: Rgba,
    pub fill_mode: FillMode,
    pub gradient: LinearGradient,
}

impl Shape {
    pub fn stroke_outset(&self) -> f32 {
        std::iter::once(&self.stroke)
            .chain(&self.stroke_layers)
            .filter(|s| s.enabled)
            .map(|s| {
                if self.kind.is_path() || self.kind.is_polygon() {
                    s.width / 2.
                } else {
                    s.outset()
                }
            })
            .fold(0., f32::max)
    }
    pub fn new(id: usize, board: Option<usize>, kind: ShapeKind, rect: Rect) -> Self {
        Self {
            uid: uuid::Uuid::new_v4(),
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
            name: crate::i18n::message(
                "object-name",
                &[("kind", label(kind).into()), ("id", id.to_string())],
            ),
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
    pub fn background(&self) -> Background {
        let background: Background = match self.fill_mode {
            FillMode::Solid => self.color.into(),
            FillMode::Linear => self.gradient.background(),
            FillMode::Image | FillMode::Points(_) => gpui::rgba(0).into(),
        };
        background.opacity(if self.fill_hidden {
            0.
        } else {
            self.fill_opacity
        })
    }
    pub fn set_path(&mut self, points: &[Point<f32>]) {
        if let Some((rect, points)) = PathPoints::normalize(
            points.iter().copied().map(crate::scene::bezier::local),
            self.kind.is_line(),
        ) {
            self.rect = rect;
            self.points = points;
        }
    }
    pub fn path_point(&self, index: usize) -> Point<f32> {
        crate::scene::bezier::ui(self.points.0[index].in_rect(self.rect))
    }
    pub fn display_path_point(&self, index: usize) -> Point<f32> {
        crate::scene::rotation::around(
            self.path_point(index),
            crate::scene::rotation::center(self.rect),
            self.layer.rotation,
        )
    }
    /// Recomputing a path's bounds moves its pivot. Offset its box so unchanged
    /// nodes remain in the same displayed positions under the existing angle.
    pub fn preserve_rotation_pivot(&mut self, original_center: Point<f32>) {
        let center = crate::scene::rotation::center(self.rect);
        let offset =
            crate::scene::rotation::around(center, original_center, self.layer.rotation) - center;
        self.rect.x += offset.x;
        self.rect.y += offset.y;
    }
    pub fn set_endpoint(&mut self, index: usize, p: Point<f32>) {
        let mut points = [self.path_point(0), self.path_point(1)];
        points[index] = p;
        self.set_path(&points);
    }
    pub fn can_fill(&self) -> bool {
        self.kind.can_fill(self.closed)
    }
    pub fn world_nodes(&self) -> Vec<crate::scene::bezier::Node> {
        self.nodes
            .0
            .iter()
            .map(|node| node.map(|p| p.in_rect(self.rect)))
            .collect()
    }
    pub fn set_bezier(&mut self, nodes: &[crate::scene::bezier::Node], closed: bool) {
        self.closed = closed;
        if let Some((rect, points)) = PathPoints::normalize(
            rovar_core::bezier::extrema(nodes, closed).into_iter(),
            self.kind.is_line(),
        ) {
            self.rect = rect;
            self.points = points;
        }
        self.nodes = crate::scene::bezier::Nodes(Arc::new(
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
