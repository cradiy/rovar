//! Additional paints are stored bottom-to-top, above the original paint.
use super::paint::{PaintBackground, PointPaint};
use super::{artboard::FillMode, image_fill::ImagePaint};
use gpui::Background;
pub type Fill = rovar_core::paint::Fill<std::sync::Arc<crate::asset::FileAsset>>;
pub(crate) trait FillPaint: Sized {
    fn background(&self) -> Background;
    fn paint(&self, bounds: gpui::Bounds<gpui::Pixels>, window: &mut gpui::Window, cx: &gpui::App);
}
impl FillPaint for Fill {
    fn background(&self) -> Background {
        if self.hidden {
            return gpui::rgba(0).into();
        }
        let background: Background = match self.fill_mode {
            FillMode::Solid => super::paint::color(self.color).into(),
            FillMode::Linear => self.gradient.background(),
            _ => gpui::rgba(0).into(),
        };
        background.opacity(self.opacity)
    }
    fn paint(&self, bounds: gpui::Bounds<gpui::Pixels>, window: &mut gpui::Window, cx: &gpui::App) {
        if !self.enabled || self.hidden {
            return;
        }
        match self.fill_mode {
            FillMode::Image => window.with_subtree_effect_chain(
                bounds,
                &[],
                self.image_fill.opacity * self.opacity,
                |window| self.image_fill.paint(bounds, window, cx),
            ),
            FillMode::Points(g) => point_opacity(g, self.opacity).paint(bounds, window),
            _ => window.paint_quad(gpui::fill(bounds, self.background())),
        }
    }
}

pub fn point_opacity(
    mut gradient: super::point_gradient::PointGradient,
    opacity: f32,
) -> super::point_gradient::PointGradient {
    for point in &mut gradient.points {
        point.color.a *= opacity;
    }
    gradient
}
