use super::paint::{PaintBackground, PointPaint};
use super::paint_layers::FillPaint;
use crate::scene::image_fill::ImagePaint;
use gpui::{Background, Div, Point, checkerboard, div, point, prelude::*, px, rgb};
use rovar_core::paint::Rgba;
pub use rovar_core::paint::{FillMode, LinearGradient, default_seam_width};

pub use rovar_core::geometry::{MAX_SIZE, MIN_SIZE, Rect};

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Artboard {
    #[serde(default, skip_serializing_if = "uuid::Uuid::is_nil")]
    pub uid: uuid::Uuid,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color_style: Option<String>,
    pub id: usize,
    pub layer: crate::scene::layer::LayerState,
    pub name: String,
    pub rect: Rect,
    pub color: Rgba,
    pub fill_mode: FillMode,
    pub gradient: LinearGradient,
    pub image_fill: crate::scene::image_fill::ImageFill,
    #[serde(default = "super::paint_layers::enabled")]
    pub fill_enabled: bool,
    #[serde(default = "super::paint_layers::opacity")]
    pub fill_opacity: f32,
    #[serde(default)]
    pub fill_hidden: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fill_layers: Vec<super::paint_layers::Fill>,
}

impl Artboard {
    pub fn background(&self) -> Background {
        if !self.fill_enabled || self.fill_hidden {
            return gpui::rgba(0).into();
        }
        let background: Background = match self.fill_mode {
            FillMode::Solid => super::paint::color(self.color).into(),
            FillMode::Linear => self.gradient.background(),
            FillMode::Image | FillMode::Points(_) => gpui::rgba(0).into(),
        };
        background.opacity(self.fill_opacity)
    }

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
    /// Only the background is painted here. Future child content must not be
    /// clipped by the artboard during editing.
    pub fn surface(&self, zoom: f32) -> Div {
        div()
            .relative()
            .w(px(self.rect.width * zoom))
            .h(px(self.rect.height * zoom))
            .bg(rgb(0xffffff))
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .bg(checkerboard(rgb(0xd9dce2), 8.)),
            )
            .child(div().absolute().inset_0().bg(self.background()))
            .when_some(
                match self.fill_mode {
                    FillMode::Points(g) if self.fill_enabled && !self.fill_hidden => {
                        Some(super::paint_layers::point_opacity(g, self.fill_opacity))
                    }
                    _ => None,
                },
                |el, g| {
                    el.child(
                        gpui_effects::point_gradient(g.gpu_points())
                            .absolute()
                            .inset_0(),
                    )
                },
            )
            .when(
                self.fill_enabled && !self.fill_hidden && self.fill_mode == FillMode::Image,
                |el| {
                    el.child(
                        self.image_fill
                            .element()
                            .opacity(self.image_fill.opacity * self.fill_opacity)
                            .absolute()
                            .inset_0(),
                    )
                },
            )
            .children(
                self.fill_layers
                    .iter()
                    .filter(|f| f.enabled && !f.hidden)
                    .map(|fill| {
                        div()
                            .absolute()
                            .inset_0()
                            .bg(fill.background())
                            .when_some(
                                match fill.fill_mode {
                                    FillMode::Points(g) => {
                                        Some(super::paint_layers::point_opacity(g, fill.opacity))
                                    }
                                    _ => None,
                                },
                                |el, g| {
                                    el.child(
                                        gpui_effects::point_gradient(g.gpu_points())
                                            .absolute()
                                            .inset_0(),
                                    )
                                },
                            )
                            .when(fill.fill_mode == FillMode::Image, |el| {
                                el.child(
                                    fill.image_fill
                                        .element()
                                        .opacity(fill.image_fill.opacity * fill.opacity)
                                        .absolute()
                                        .inset_0(),
                                )
                            })
                    }),
            )
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewport {
    pub pan: Point<f32>,
    pub zoom: f32,
}

impl Default for Viewport {
    fn default() -> Self {
        Self {
            pan: point(0., 0.),
            zoom: 1.,
        }
    }
}

impl Viewport {
    pub fn screen(&self, world: Point<f32>) -> Point<f32> {
        point(
            world.x * self.zoom + self.pan.x,
            world.y * self.zoom + self.pan.y,
        )
    }

    pub fn world(&self, screen: Point<f32>) -> Point<f32> {
        point(
            (screen.x - self.pan.x) / self.zoom,
            (screen.y - self.pan.y) / self.zoom,
        )
    }

    pub fn zoom_at(&mut self, anchor: Point<f32>, zoom: f32) {
        let world = self.world(anchor);
        self.zoom = zoom.clamp(0.1, 256.);
        self.pan = point(
            anchor.x - world.x * self.zoom,
            anchor.y - world.y * self.zoom,
        );
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Handle(pub i8, pub i8);

impl Handle {
    pub const ALL: [Self; 8] = [
        Self(-1, -1),
        Self(0, -1),
        Self(1, -1),
        Self(1, 0),
        Self(1, 1),
        Self(0, 1),
        Self(-1, 1),
        Self(-1, 0),
    ];

    pub fn resize(self, start: Rect, delta: Point<f32>, limits: (Point<f32>, Point<f32>)) -> Rect {
        let (min, max) = limits;
        let mut result = start;
        if self.0 != 0 {
            result.width = (start.width + delta.x * self.0 as f32).clamp(min.x, max.x);
            if self.0 < 0 {
                result.x = start.x + start.width - result.width;
            }
        }
        if self.1 != 0 {
            result.height = (start.height + delta.y * self.1 as f32).clamp(min.y, max.y);
            if self.1 < 0 {
                result.y = start.y + start.height - result.height;
            }
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn angular_seam_is_continuous_without_replacing_stops_or_changing_other_segments() {
        let mut g = LinearGradient::default();
        g.kind = rovar_core::paint::GradientKind::Angular;
        g.stop_mut(0).unwrap().color = rovar_core::paint::rgba(0xff0066ff);
        g.stop_mut(1).unwrap().color = rovar_core::paint::rgba(0x2200ff40);
        g.set_midpoint(0, 0.3);
        let stops = g.stops().to_vec();
        for seam in [0.01, 0.12, 0.5] {
            g.seam_width = seam;
            let left = g.sample_angular(1. - 0.000001);
            let right = g.sample_angular(0.000001);
            for (a, b) in [(left.r, right.r), (left.b, right.b), (left.a, right.a)] {
                assert!((a - b).abs() < 0.001);
            }
            for t in [0.3, 0.5, 0.7] {
                assert_eq!(g.sample_angular(t), g.sample(t));
            }
            assert_eq!(g.stops(), stops);
        }
        g.seam_width = 0.;
        assert!((g.sample_angular(0.000001).r - g.sample_angular(0.999999).r).abs() > 0.8);
    }

    #[test]
    fn gradient_midpoints_use_segment_local_coordinates_and_survive_reverse() {
        let mut g = LinearGradient::default();
        g.stop_mut(0).unwrap().color = rovar_core::paint::rgb(0xff0000);
        g.stop_mut(1).unwrap().color = rovar_core::paint::rgb(0x0000ff);
        g.set_position(0, 0.2);
        g.set_position(1, 0.8);
        assert!(g.set_midpoint(0, 0.25));
        let mix = g.sample(0.35);
        assert!((mix.r - 0.5).abs() < 0.0001);
        assert!((mix.b - 0.5).abs() < 0.0001);
        g.reverse();
        assert_eq!(g.stops()[0].id, 1);
        assert_eq!(g.stops()[0].midpoint, 0.75);
        let mix = g.sample(0.65);
        assert!((mix.r - 0.5).abs() < 0.0001);
        for invalid in [0., 1., f32::NAN, f32::INFINITY] {
            assert!(!g.set_midpoint(1, invalid));
        }
    }

    #[test]
    fn gradient_reorders_by_position_without_changing_stop_identity() {
        let mut gradient = LinearGradient::default();
        gradient.stop_mut(1).unwrap().color.a = 0.;
        assert!(gradient.set_position(1, 0.75));
        let inserted = gradient.add_stop().unwrap();
        let original_color = gradient.stop(inserted).unwrap().color;
        assert_eq!(original_color.a, 0.5);
        assert!(gradient.set_position(inserted, 1.));
        assert_eq!(gradient.stops().last().unwrap().id, inserted);
        assert_eq!(gradient.stop(inserted).unwrap().color, original_color);
        let snapshot = gradient.clone();
        for position in [-0.1, 1.1, f32::NAN, f32::INFINITY] {
            assert!(!gradient.set_position(inserted, position));
            assert_eq!(gradient, snapshot);
        }
        // Equal-position stops are valid hard transitions in the renderer.
        assert!(gradient.set_position(1, 1.));
        let _ = gradient.background();
        let fourth = gradient.add_stop().unwrap();
        assert!(gradient.remove_stop(fourth));
        assert!(gradient.remove_stop(inserted));
        assert!(!gradient.remove_stop(0));
        assert_eq!(gradient.stops().len(), 2);
    }

    #[test]
    fn resize_crossing_opposite_edge_clamps_without_moving_that_edge() {
        let start = Rect {
            x: -20.,
            y: 30.,
            width: 200.,
            height: 100.,
        };
        let limits = (point(MIN_SIZE, MIN_SIZE), point(MAX_SIZE, MAX_SIZE));
        let result = Handle(-1, -1).resize(start, point(500., 400.), limits);
        assert_eq!(
            result,
            Rect {
                x: 179.,
                y: 129.,
                width: 1.,
                height: 1.
            }
        );
        let right = Handle(1, 0).resize(start, point(80., 999.), limits);
        assert_eq!(
            right,
            Rect {
                width: 280.,
                ..start
            }
        );
    }

    #[test]
    fn zoom_preserves_world_point_under_pointer_even_at_limits() {
        let mut view = Viewport {
            pan: point(-370., 54.),
            zoom: 0.7,
        };
        let anchor = point(233., 410.);
        let before = view.world(anchor);
        for (zoom, expected) in [
            (2.5, 2.5),
            (16., 16.),
            (1024., 256.),
            (0.001, 0.1),
            (1., 1.),
        ] {
            view.zoom_at(anchor, zoom);
            assert_eq!(view.zoom, expected);
            let after = view.screen(before);
            // At maximum zoom, f32 screen coordinates still stay within 0.05 px.
            assert!((after.x - anchor.x).abs() < 0.05);
            assert!((after.y - anchor.y).abs() < 0.05);
        }
    }
}
