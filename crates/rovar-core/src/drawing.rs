pub mod corners;
mod curve;
pub mod gradient;
pub mod nodes;
use crate::{
    bezier::distance_to_segment,
    geometry::{Point, around, center},
    shape::{Shape, StrokeAlign},
};
pub use curve::{BezierDraft, PathDrag, edit_path};

pub struct Draft<A> {
    pub shape: Shape<A>,
    points: Vec<Point>,
}

impl<A> Draft<A> {
    pub fn new(mut shape: Shape<A>, p: Point, previous: Option<&Shape<A>>) -> Self {
        let kind = shape.kind;
        if kind.is_path() {
            shape.fill_enabled = false;
            shape.stroke.enabled = true;
            shape.stroke.align = StrokeAlign::Center;
            shape.stroke.width = if kind.is_line() { 2. } else { 3. };
            if let Some(previous) = previous.filter(|s| s.kind == kind) {
                shape.stroke = previous.stroke.clone();
                shape.stroke.enabled = true;
            }
            shape.set_path([p, p].into_iter());
        }
        if kind.is_polygon() {
            shape.stroke.align = StrokeAlign::Center;
        }

        Self {
            shape,
            points: vec![p],
        }
    }

    pub fn start(&self) -> Point {
        self.points[0]
    }

    pub fn set_start(&mut self, start: Point) {
        self.points[0] = start;
        self.shape.rect.x = start.x;
        self.shape.rect.y = start.y;
        if self.shape.kind.is_line() {
            self.set_line_end(start);
        }
    }

    pub fn set_line_end(&mut self, end: Point) {
        self.shape.set_path([self.start(), end].into_iter());
    }

    pub fn sample(&mut self, p: Point, zoom: f32) {
        let last = *self.points.last().unwrap();
        if distance(last, p) * zoom < 0.75 {
            return;
        }
        // Discard only redundant middle samples, preserving reversals and corners.
        if self.points.len() >= 2 {
            let a = self.points[self.points.len() - 2];
            let ab = last - a;
            let bc = p - last;
            if ab.x * bc.x + ab.y * bc.y >= 0. && distance_to_segment(last, a, p) * zoom < 0.35 {
                self.points.pop();
            }
        }
        self.points.push(p);
        // Bound tessellation cost for exceptionally long uninterrupted strokes.
        if self.points.len() > 4096 {
            let last = *self.points.last().unwrap();
            self.points = self.points.iter().step_by(2).copied().collect();
            if self.points.last() != Some(&last) {
                self.points.push(last);
            }
        }

        self.shape.set_path(self.points.iter().copied());
    }

    pub fn large_enough(&self, zoom: f32) -> bool {
        let shape = &self.shape;
        let length = if !shape.kind.is_path() {
            shape.rect.width.min(shape.rect.height)
        } else if shape.kind.is_line() {
            distance(shape.path_point(0), shape.path_point(1))
        } else {
            self.points.windows(2).map(|p| distance(p[0], p[1])).sum()
        };

        length * zoom >= 2.
    }
}

pub fn move_endpoint<A>(shape: &mut Shape<A>, end: usize, position: Point) {
    let pivot = center(shape.rect);
    shape.set_endpoint(end, around(position, pivot, -shape.layer.rotation));
    shape.preserve_rotation_pivot(pivot);
}

fn distance(a: Point, b: Point) -> f32 {
    (a.x - b.x).hypot(a.y - b.y)
}
