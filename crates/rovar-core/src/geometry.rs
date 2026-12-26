use crate::property::Property;

#[derive(
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    serde::Serialize,
    serde::Deserialize,
    derive_more::Add,
    derive_more::Sub,
    derive_more::AddAssign,
    derive_more::SubAssign,
    derive_more::Mul,
    derive_more::Div,
)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

pub const fn point(x: f32, y: f32) -> Point {
    Point { x, y }
}

pub const MIN_SIZE: f32 = 1.;
pub const MAX_SIZE: f32 = 100_000.;

pub fn snap_line(origin: Point, p: Point) -> Point {
    let delta = p - origin;
    let step = std::f32::consts::FRAC_PI_4;
    let angle = (delta.y.atan2(delta.x) / step).round() * step;
    let length = delta.x.hypot(delta.y);
    let x = angle.cos();
    let y = angle.sin();
    origin
        + point(
            if x.abs() < 0.00001 { 0. } else { length * x },
            if y.abs() < 0.00001 { 0. } else { length * y },
        )
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    pub fn origin(self) -> Point {
        point(self.x, self.y)
    }

    /// Adjacent viewports share an edge without sharing any input coordinates.
    pub fn contains(self, p: Point) -> bool {
        self.x <= p.x && p.x < self.x + self.width && self.y <= p.y && p.y < self.y + self.height
    }

    pub fn intersect(self, other: Self) -> Self {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        Self {
            x,
            y,
            width: ((self.x + self.width).min(other.x + other.width) - x).max(0.),
            height: ((self.y + self.height).min(other.y + other.height) - y).max(0.),
        }
    }

    pub fn is_empty(self) -> bool {
        self.width <= 0. || self.height <= 0.
    }
}

pub fn set_dimension(rect: &mut Rect, property: Property, value: f32, locked: bool) -> bool {
    if !matches!(property, Property::Width | Property::Height)
        || !value.is_finite()
        || !(MIN_SIZE..=MAX_SIZE).contains(&value)
    {
        return false;
    }
    if locked && rect.width > 0. && rect.height > 0. {
        let scale = (value
            / if property == Property::Width {
                rect.width
            } else {
                rect.height
            })
        .clamp(
            (MIN_SIZE / rect.width).max(MIN_SIZE / rect.height),
            (MAX_SIZE / rect.width).min(MAX_SIZE / rect.height),
        );
        rect.width *= scale;
        rect.height *= scale;
    } else if property == Property::Width {
        rect.width = value;
    } else {
        rect.height = value;
    }
    true
}

pub fn normalize(angle: f32) -> f32 {
    (angle + 180.).rem_euclid(360.) - 180.
}

pub fn vector(p: Point, angle: f32) -> Point {
    let (s, c) = angle.to_radians().sin_cos();
    point(c * p.x - s * p.y, s * p.x + c * p.y)
}

pub fn center(r: Rect) -> Point {
    point(r.x + r.width / 2., r.y + r.height / 2.)
}

pub fn around(p: Point, center: Point, angle: f32) -> Point {
    center + vector(p - center, angle)
}

pub fn union(a: Rect, b: Rect) -> Rect {
    let x = a.x.min(b.x);
    let y = a.y.min(b.y);
    Rect {
        x,
        y,
        width: (a.x + a.width).max(b.x + b.width) - x,
        height: (a.y + a.height).max(b.y + b.height) - y,
    }
}

/// Rectangle intersection on both rectangles' edge normals, excluding the empty
/// corners of a rotated object's axis-aligned bounding box from marquee hits.
pub fn intersects(rect: Rect, angle: f32, marquee: Rect) -> bool {
    let a = center(rect);
    let b = center(marquee);
    let x = vector(point(1., 0.), angle);
    let y = vector(point(0., 1.), angle);
    let dot = |a: Point, b: Point| a.x * b.x + a.y * b.y;
    [point(1., 0.), point(0., 1.), x, y]
        .into_iter()
        .all(|axis| {
            dot(b - a, axis).abs()
                <= (dot(x, axis).abs() * rect.width
                    + dot(y, axis).abs() * rect.height
                    + axis.x.abs() * marquee.width
                    + axis.y.abs() * marquee.height)
                    / 2.
        })
}

pub fn bounds(rect: Rect, angle: f32) -> Rect {
    let (s, c) = angle.to_radians().sin_cos();
    let width = c.abs() * rect.width + s.abs() * rect.height;
    let height = s.abs() * rect.width + c.abs() * rect.height;
    Rect {
        x: rect.x + (rect.width - width) / 2.,
        y: rect.y + (rect.height - height) / 2.,
        width,
        height,
    }
}
