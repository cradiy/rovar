use gpui::{Background, linear_color_stop, multi_linear_gradient};
use rovar_core::paint::{
    ColorStyle, FillMode, GradientKind, LinearGradient, PointGradient, Rgba, Stroke,
};

pub(crate) fn color(c: Rgba) -> gpui::Rgba {
    gpui::Rgba {
        r: c.r,
        g: c.g,
        b: c.b,
        a: c.a,
    }
}
pub(crate) fn from_color(c: gpui::Rgba) -> Rgba {
    Rgba {
        r: c.r,
        g: c.g,
        b: c.b,
        a: c.a,
    }
}

pub(crate) trait PaintBackground {
    fn background(&self) -> Background;
}
impl PaintBackground for LinearGradient {
    fn background(&self) -> Background {
        let stops: Vec<_> = self
            .stops()
            .iter()
            .map(|s| linear_color_stop(color(s.color), s.position))
            .collect();
        let mut background = multi_linear_gradient(self.angle, stops)
            .gradient_kind(match self.kind {
                GradientKind::Linear => gpui::GradientKind::Linear,
                GradientKind::Radial => gpui::GradientKind::Radial,
                GradientKind::Angular => gpui::GradientKind::Angular,
                GradientKind::Diamond => gpui::GradientKind::Diamond,
            })
            .angular_seam_width(self.seam_width);
        for (index, stop) in self.stops().iter().take(self.stops().len() - 1).enumerate() {
            background = background.gradient_midpoint(index, stop.midpoint);
        }
        background
    }
}
impl PaintBackground for Stroke {
    fn background(&self) -> Background {
        if self.hidden {
            return gpui::rgba(0).into();
        }
        let background: Background = match self.fill_mode {
            FillMode::Solid => color(self.color).into(),
            FillMode::Linear => self.gradient.background(),
            FillMode::Image | FillMode::Points(_) => gpui::rgba(0).into(),
        };
        background.opacity(self.opacity)
    }
}
impl PaintBackground for ColorStyle {
    fn background(&self) -> gpui::Background {
        self.gradient
            .as_ref()
            .map_or_else(|| color(self.color).into(), LinearGradient::background)
    }
}
pub(crate) trait PointPaint {
    fn gpu_points(&self) -> [gpui_effects::GradientPoint; 4];
    fn paint(&self, bounds: gpui::Bounds<gpui::Pixels>, window: &mut gpui::Window);
}
impl PointPaint for PointGradient {
    fn gpu_points(&self) -> [gpui_effects::GradientPoint; 4] {
        self.points.map(|p| {
            gpui_effects::GradientPoint::new(
                gpui::point(p.position.x, p.position.y),
                color(p.color),
            )
            .radius(p.radius)
        })
    }

    fn paint(&self, bounds: gpui::Bounds<gpui::Pixels>, window: &mut gpui::Window) {
        let _ = window.paint_effect(
            gpui::PaintEffect::new(bounds, gpui_effects::point_gradient_shader())
                .uniforms(gpui_effects::point_gradient_uniforms(self.gpu_points())),
        );
    }
}
