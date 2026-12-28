use crate::{
    geometry::{Point, Rect, around, center, point, vector},
    paint::{GradientPoint, LinearGradient},
    property::Property,
};

pub enum Track {
    Fill,
    Style,
}

pub struct StopPress {
    pub id: usize,
    pub original: f32,
    pub inserted: bool,
}

impl Track {
    pub fn press(
        self,
        gradient: &mut LinearGradient,
        id: Option<usize>,
        offset: f32,
        width: f32,
    ) -> Option<StopPress> {
        if width <= 0. {
            return None;
        }
        let position = (offset / width).clamp(0., 1.);
        let id = id.or_else(|| {
            let distance = |p: f32| (p - position).abs() * width;
            let mut stops = gradient.stops().iter();
            match self {
                Self::Fill => stops.filter(|s| distance(s.position) < 8.).min_by(|a, b| {
                    (a.position - position)
                        .abs()
                        .total_cmp(&(b.position - position).abs())
                }),
                Self::Style => stops.find(|s| distance(s.position) < 10.),
            }
            .map(|s| s.id)
        });
        let inserted = id.is_none();
        let id = match id {
            Some(id) => id,
            None => gradient.add_stop_at(position)?,
        };
        Some(StopPress {
            id,
            original: gradient.stop(id)?.position,
            inserted,
        })
    }
}

#[derive(Clone, Copy, PartialEq)]
pub struct Midpoint {
    pub id: usize,
    pub midpoint: f32,
    pub span: f32,
    pub position: f32,
}

impl LinearGradient {
    pub fn midpoints(&self) -> impl Iterator<Item = Midpoint> + '_ {
        (0..self.stops().len().saturating_sub(1)).filter_map(|index| self.midpoint_at(index))
    }

    pub fn midpoint_at(&self, index: usize) -> Option<Midpoint> {
        let start = self.stops().get(index)?;
        let span = self.stops().get(index + 1)?.position - start.position;
        (span > 0.).then_some(Midpoint {
            id: start.id,
            midpoint: start.midpoint,
            span,
            position: start.position + start.midpoint * span,
        })
    }
}

pub fn midpoint(original: f32, delta: f32, width: f32) -> f32 {
    (original + delta / width).clamp(0.01, 0.99)
}

pub fn seam(original: f32, delta: f32) -> f32 {
    (original + delta.round() / 100.).clamp(0., 0.5)
}

fn unit(value: f32, shift: bool) -> f32 {
    let value = value.clamp(0., 1.);
    if shift {
        (value * 20.).round() / 20.
    } else {
        value
    }
}

pub fn stop_position(original: f32, delta: f32, width: f32, shift: bool) -> f32 {
    unit(original + delta / width, shift)
}

impl GradientPoint {
    pub fn world_position(&self, rect: Rect, angle: f32) -> Point {
        around(
            point(
                rect.x + self.position.x * rect.width,
                rect.y + self.position.y * rect.height,
            ),
            center(rect),
            angle,
        )
    }
}

pub fn drag_point(
    original: Point,
    rect: Rect,
    angle: f32,
    zoom: f32,
    delta: Point,
    shift: bool,
) -> Point {
    let delta = vector(delta / zoom, -angle);
    point(
        unit(original.x + delta.x / rect.width, shift),
        unit(original.y + delta.y / rect.height, shift),
    )
}

pub struct Scrub {
    delta: f32,
    value: f32,
    started: bool,
}

impl Scrub {
    pub fn new(value: f32) -> Self {
        Self {
            delta: 0.,
            value,
            started: false,
        }
    }
    pub fn update(&mut self, angle: bool, delta: f32, shift: bool, fine: bool) -> Option<f32> {
        if !self.started && delta.abs() < 3. {
            return None;
        }
        if self.started && delta == self.delta {
            return None;
        }
        self.started = true;
        let property = if angle {
            Property::GradientAngle
        } else {
            Property::GradientPosition
        };
        let (min, max, step, _) = property.numeric_limits();
        let scale = if fine {
            0.1
        } else if shift {
            10.
        } else {
            1.
        };
        self.value = (self.value + (delta - self.delta) * step * scale).clamp(min, max);
        self.delta = delta;
        let quantum = if fine { 0.1 } else { 1. };
        let value = (self.value / quantum).round() * quantum;

        Some(value.clamp(min, max))
    }
}
