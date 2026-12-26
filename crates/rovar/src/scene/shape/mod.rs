use crate::i18n::t;
use crate::scene::artboard::{FillMode, Rect};
use crate::scene::bezier;
use gpui::{Background, Point};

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

use super::paint::PaintBackground;
pub(crate) use rovar_core::paint::Stroke;

pub(crate) use rovar_core::path::PathPoints;

pub(crate) fn arrow_wings(a: Point<f32>, b: Point<f32>, width: f32) -> [Point<f32>; 2] {
    rovar_core::path::arrow_wings(bezier::local(a), bezier::local(b), width).map(bezier::ui)
}

pub(crate) type Shape = rovar_core::shape::Shape<std::sync::Arc<crate::asset::FileAsset>>;

pub(crate) trait ShapeExt: Sized {
    fn new(id: usize, board: Option<usize>, kind: ShapeKind, rect: Rect) -> Self;
    fn background(&self) -> Background;
}
impl ShapeExt for Shape {
    fn new(id: usize, board: Option<usize>, kind: ShapeKind, rect: Rect) -> Self {
        let name = crate::i18n::message(
            "object-name",
            &[("kind", label(kind).into()), ("id", id.to_string())],
        );
        Self::named(uuid::Uuid::new_v4(), name, id, board, kind, rect)
    }
    fn background(&self) -> Background {
        let background: Background = match self.fill_mode {
            FillMode::Solid => super::paint::color(self.color).into(),
            FillMode::Linear => self.gradient.background(),
            FillMode::Image | FillMode::Points(_) => gpui::rgba(0).into(),
        };
        background.opacity(if self.fill_hidden {
            0.
        } else {
            self.fill_opacity
        })
    }
}
