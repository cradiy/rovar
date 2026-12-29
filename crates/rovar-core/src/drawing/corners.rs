use crate::{
    geometry::{Point, around, center, point, vector},
    shape::{Shape, ShapeKind},
};
// The diagonal point on a quarter-circle, measured from its bounding corner.
pub const ARC_OFFSET: f32 = 1. - std::f32::consts::FRAC_1_SQRT_2;
const SIGNS: [(f32, f32); 4] = [(1., 1.), (-1., 1.), (-1., -1.), (1., -1.)];

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Target {
    pub id: usize,
    pub corner: usize,
}

pub struct Edit<A> {
    pub target: Target,
    pub original: Shape<A>,
    moved: bool,
    pub single: bool,
}

pub fn available<A>(shape: &Shape<A>, zoom: f32) -> bool {
    shape.kind == ShapeKind::Rectangle && shape.rect.width.min(shape.rect.height) * zoom >= 80.
}
pub fn handle<A>(shape: &Shape<A>, corner: usize, origin: Point, zoom: f32) -> Point {
    let (sx, sy) = SIGNS[corner];
    let inset = 16. / zoom + shape.displayed_radii()[corner] * ARC_OFFSET;
    let point = point(
        origin.x
            + shape.rect.x
            + if sx > 0. {
                inset
            } else {
                shape.rect.width - inset
            },
        origin.y
            + shape.rect.y
            + if sy > 0. {
                inset
            } else {
                shape.rect.height - inset
            },
    );

    around(point, origin + center(shape.rect), shape.layer.rotation)
}

pub fn hit_test(
    id: usize,
    hover: Option<Target>,
    local: Point,
    handle: impl Fn(usize) -> Point,
) -> Option<Target> {
    if let Some(target) = hover.filter(|t| t.id == id) {
        let p = handle(target.corner);
        if (local.x - p.x).hypot(local.y - p.y) <= 34. {
            return Some(target);
        }
    }
    (0..4)
        .filter_map(|corner| {
            let p = handle(corner);
            let distance = (local.x - p.x).hypot(local.y - p.y);
            (distance <= 30.).then_some((corner, distance))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(corner, _)| Target { id, corner })
}

impl<A> Edit<A> {
    pub fn new(target: Target, original: Shape<A>, alt: bool) -> Self {
        let single = original.independent_corners || alt;
        Self {
            target,
            original,
            single,
            moved: false,
        }
    }
    pub fn is_click(&self) -> bool {
        !self.moved
    }
    pub fn value(&self) -> f32 {
        self.original.displayed_radii()[self.target.corner]
    }
    pub fn parse(&self, input: &str) -> Option<f32> {
        input
            .trim()
            .parse::<f32>()
            .ok()
            .filter(|v| v.is_finite() && *v >= 0. && *v <= radius_limit(&self.original))
    }
    pub fn apply(&self, shape: &mut Shape<A>, radius: f32, alt: bool) {
        let original = &self.original;
        let corner = self.target.corner;
        if self.single || alt {
            let mut corners = if original.independent_corners {
                original.corners.unwrap_or([original.radius; 4])
            } else {
                [original.radius; 4]
            };
            corners[corner] = radius;
            shape.independent_corners = true;
            shape.corners = Some(corners);
        } else {
            shape.independent_corners = original.independent_corners;
            shape.corners = original.corners;
            shape.radius = radius;
        }
    }

    pub fn drag(&mut self, shape: &mut Shape<A>, delta: Point, zoom: f32, alt: bool) {
        self.moved |= delta.x.hypot(delta.y) * zoom >= 3.;
        let delta = vector(delta, -self.original.layer.rotation);
        let (sx, sy) = SIGNS[self.target.corner];
        let movement = (delta.x * sx + delta.y * sy) / 2.;
        if movement.abs() * zoom < 2. {
            shape.radius = self.original.radius;
            shape.independent_corners = self.original.independent_corners;
            shape.corners = self.original.corners;
        } else {
            let radius = (self.value() + movement / ARC_OFFSET)
                .round()
                .clamp(0., radius_limit(&self.original));
            self.apply(shape, radius, alt);
        }
    }
}
fn radius_limit<A>(shape: &Shape<A>) -> f32 {
    shape.rect.width.min(shape.rect.height) / 2.
}
