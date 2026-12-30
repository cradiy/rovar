use crate::{
    geometry::{Point, Rect, point},
    presentation::OverlayPosition,
};

pub const MIN_ZOOM: f32 = 0.1;
pub const MAX_ZOOM: f32 = 256.;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewport {
    pub pan: Point,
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
    pub fn project(&self, world: Point) -> Point {
        point(
            world.x * self.zoom + self.pan.x,
            world.y * self.zoom + self.pan.y,
        )
    }

    pub fn unproject(&self, screen: Point) -> Point {
        point(
            (screen.x - self.pan.x) / self.zoom,
            (screen.y - self.pan.y) / self.zoom,
        )
    }

    pub fn zoom_at(&mut self, anchor: Point, zoom: f32) {
        let world = self.unproject(anchor);
        self.zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        self.pan = point(
            anchor.x - world.x * self.zoom,
            anchor.y - world.y * self.zoom,
        );
    }

    pub fn state(&self) -> [f32; 3] {
        [self.pan.x, self.pan.y, self.zoom]
    }
    pub fn restore(&mut self, state: [f32; 3]) {
        if state.iter().all(|v| v.is_finite()) {
            self.pan = point(state[0], state[1]);
            self.zoom = state[2].clamp(MIN_ZOOM, MAX_ZOOM);
        }
    }

    pub fn visible_rect(&self, width: f32, height: f32) -> Rect {
        let origin = self.unproject(Point::default());
        Rect {
            x: origin.x,
            y: origin.y,
            width: width / self.zoom,
            height: height / self.zoom,
        }
    }

    pub fn scroll(&mut self, anchor: Point, delta: Point, zoom: bool) {
        if zoom {
            self.zoom_at(anchor, self.zoom * (delta.y * 0.004).exp());
        } else {
            self.pan += delta;
        }
    }

    pub fn pinch(&mut self, anchor: Point, delta: f32) {
        self.zoom_at(anchor, self.zoom * (1. + delta).max(0.01));
    }

    pub fn zoom_center(&mut self, factor: f32, width: f32, height: f32, (left, right): (f32, f32)) {
        self.zoom_at(
            point((left + width - right) / 2., height / 2.),
            self.zoom * factor,
        );
    }

    /// Frame content between the sidebars, reserving space for floating tools.
    pub fn frame(
        &mut self,
        rect: Rect,
        fit: bool,
        width: f32,
        height: f32,
        (left, right): (f32, f32),
    ) {
        let width = (width - left - right).max(1.);
        if fit {
            self.zoom = ((width - 48.).max(1.) / rect.width.max(1.))
                .min((height - 144.).max(1.) / rect.height.max(1.))
                .clamp(MIN_ZOOM, 1.);
        }
        self.pan = point(
            left + width / 2. - (rect.x + rect.width / 2.) * self.zoom,
            height / 2. - 16. - (rect.y + rect.height / 2.) * self.zoom,
        );
    }

    pub fn board(rect: Rect, zoom: f32) -> Self {
        Self {
            zoom,
            pan: point(-rect.x * zoom, -rect.y * zoom),
        }
    }
    pub fn presentation(rect: Rect, width: f32, height: f32) -> Self {
        Self::fit_board(rect, width - 32., height - 32.)
    }

    /// Fit a board into the available surface, anchored at its top left.
    pub fn fit_board(rect: Rect, width: f32, height: f32) -> Self {
        let zoom = (width.max(1.) / rect.width.max(1.)).min(height.max(1.) / rect.height.max(1.));
        Self::board(rect, zoom)
    }
}

pub fn parse_percentage(value: &str) -> Option<f32> {
    let value = value.trim();
    value
        .strip_suffix('%')
        .unwrap_or(value)
        .trim()
        .parse::<f32>()
        .ok()
        .filter(|value| value.is_finite() && *value > 0.)
        .map(|value| (value / 100.).clamp(MIN_ZOOM, MAX_ZOOM))
}

pub fn overlay(
    width: f32,
    height: f32,
    zoom: f32,
    rect: Rect,
    position: OverlayPosition,
) -> (Rect, f32) {
    let width = width.max(1.);
    let height = height.max(1.);
    let scale = zoom
        .min(width / rect.width.max(1.))
        .min(height / rect.height.max(1.));
    let w = rect.width * scale;
    let h = rect.height * scale;
    (
        Rect {
            x: if position == OverlayPosition::Right {
                width - w
            } else {
                (width - w) / 2.
            },
            y: if position == OverlayPosition::Bottom {
                height - h
            } else {
                (height - h) / 2.
            },
            width: w,
            height: h,
        },
        scale,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fitting_a_board_uses_the_unpadded_area_without_changing_presentation_margins() {
        let rect = Rect {
            x: -120.,
            y: 75.,
            width: 800.,
            height: 400.,
        };
        let view = Viewport::fit_board(rect, 640., 280.);
        assert_eq!(view.project(rect.origin()), point(0., 0.));
        assert_eq!(view.unproject(point(560., 280.)), point(680., 475.));
        assert_eq!(Viewport::fit_board(rect, 320., 640.).zoom, 0.4);
        assert_eq!(Viewport::presentation(rect, 352., 672.).zoom, 0.4);
    }

    #[test]
    fn zoom_preserves_world_point_under_pointer_even_at_limits() {
        let mut view = Viewport {
            pan: point(-370., 54.),
            zoom: 0.7,
        };
        let anchor = point(233., 410.);
        let before = view.unproject(anchor);
        for (zoom, expected) in [
            (2.5, 2.5),
            (16., 16.),
            (1024., 256.),
            (0.001, 0.1),
            (1., 1.),
        ] {
            view.zoom_at(anchor, zoom);
            assert_eq!(view.zoom, expected);
            let after = view.project(before);
            // At maximum zoom, f32 screen coordinates still stay within 0.05 px.
            assert!((after.x - anchor.x).abs() < 0.05);
            assert!((after.y - anchor.y).abs() < 0.05);
        }
    }
}
