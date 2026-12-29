mod spacing;
use crate::geometry::{Point, Rect, point};
use crate::measurement::{Dimension, interval};
use crate::selection::{drag_rect, resize::Drag};
#[derive(Clone, Copy)]
struct Target {
    value: f32,
    low: f32,
    high: f32,
}
#[derive(Clone, Copy)]
pub struct Guide {
    pub axis: usize,
    pub value: f32,
    pub low: f32,
    pub high: f32,
}
pub struct Snapping {
    pub enabled: bool,
    pub bypass: bool,
    original: Option<Rect>,
    targets: [Vec<Target>; 2],
    guides: Vec<Guide>,
    neighbors: [Vec<Rect>; 2],
    gaps: Vec<Dimension>,
}
impl Default for Snapping {
    fn default() -> Self {
        Self {
            enabled: true,
            bypass: false,
            original: None,
            targets: Default::default(),
            guides: Vec::new(),
            neighbors: Default::default(),
            gaps: Vec::new(),
        }
    }
}
impl Snapping {
    pub fn clear_guides(&mut self) {
        self.guides.clear();
        self.gaps.clear();
    }

    pub fn clear(&mut self) {
        self.original = None;
        self.targets.iter_mut().for_each(Vec::clear);
        self.guides.clear();
        self.neighbors.iter_mut().for_each(Vec::clear);
        self.gaps.clear();
    }
}

impl Snapping {
    pub fn guides(&self) -> &[Guide] {
        &self.guides
    }
    pub fn gaps(&self) -> &[Dimension] {
        &self.gaps
    }

    /// Index stationary bounds once per gesture. Only siblings participate in spacing.
    pub fn begin(
        &mut self,
        original: Option<Rect>,
        targets: impl IntoIterator<Item = (Rect, bool)>,
    ) {
        self.clear();
        if !self.enabled {
            return;
        }
        self.original = original;
        for (r, sibling) in targets {
            if sibling {
                for neighbors in &mut self.neighbors {
                    neighbors.push(r);
                }
            }
            for (axis, values, low, high) in [
                (
                    0,
                    [r.x, r.x + r.width / 2., r.x + r.width],
                    r.y,
                    r.y + r.height,
                ),
                (
                    1,
                    [r.y, r.y + r.height / 2., r.y + r.height],
                    r.x,
                    r.x + r.width,
                ),
            ] {
                for value in values {
                    self.targets[axis].push(Target { value, low, high });
                }
            }
        }
        for targets in &mut self.targets {
            targets.sort_by(|a, b| a.value.total_cmp(&b.value));
        }
        for (axis, neighbors) in self.neighbors.iter_mut().enumerate() {
            neighbors.sort_by(|a, b| interval(*a, axis).0.total_cmp(&interval(*b, axis).0));
        }
    }
    fn nearest_target(&self, axis: usize, value: f32, tolerance: f32) -> Option<Target> {
        let targets = &self.targets[axis];
        let at = targets.partition_point(|t| t.value < value);
        [at.checked_sub(1), (at < targets.len()).then_some(at)]
            .into_iter()
            .flatten()
            .map(|i| targets[i])
            .filter(|t| (t.value - value).abs() <= tolerance)
            .min_by(|a, b| (a.value - value).abs().total_cmp(&(b.value - value).abs()))
    }

    /// Snap a moving corner or endpoint. A direction constrains every candidate
    /// to the same ray, preserving a square, aspect ratio, or line angle.
    pub fn snap_point(
        &mut self,
        zoom: f32,
        p: Point,
        axes: [bool; 2],
        direction: Option<Point>,
    ) -> Point {
        self.guides.clear();
        if !self.enabled || self.bypass {
            return p;
        }
        let tolerance = 6. / zoom;
        let mut result = p;
        let mut best: Option<Point> = None;
        for (axis, enabled) in axes.into_iter().enumerate() {
            if !enabled {
                continue;
            }
            let value = if axis == 0 { p.x } else { p.y };
            let Some(target) = self.nearest_target(axis, value, tolerance) else {
                continue;
            };
            let correction = target.value - value;
            if let Some(direction) = direction {
                let component = if axis == 0 { direction.x } else { direction.y };
                if component.abs() < 0.00001 {
                    continue;
                }
                let delta = direction * (correction / component);
                let distance = delta.x.hypot(delta.y);
                if distance <= tolerance && best.is_none_or(|old| distance < old.x.hypot(old.y)) {
                    best = Some(delta);
                }
            } else if axis == 0 {
                result.x = target.value;
            } else {
                result.y = target.value;
            }
        }
        if let Some(delta) = best {
            result = p + delta;
        }
        self.point_guides(zoom, result, axes);
        result
    }

    fn point_guides(&mut self, zoom: f32, p: Point, axes: [bool; 2]) {
        self.guides.clear();
        if !self.enabled || self.bypass {
            return;
        }
        for (axis, enabled) in axes.into_iter().enumerate() {
            if !enabled {
                continue;
            }
            if let Some(target) =
                self.nearest_target(axis, if axis == 0 { p.x } else { p.y }, 0.01 / zoom)
            {
                let perpendicular = if axis == 0 { p.y } else { p.x };
                self.guides.push(Guide {
                    axis,
                    value: target.value,
                    low: target.low.min(perpendicular),
                    high: target.high.max(perpendicular),
                });
            }
        }
    }

    fn extend_snap_guides(&mut self, rect: Rect) {
        for guide in &mut self.guides {
            let (low, high) = if guide.axis == 0 {
                (rect.y, rect.y + rect.height)
            } else {
                (rect.x, rect.x + rect.width)
            };
            guide.low = guide.low.min(low);
            guide.high = guide.high.max(high);
        }
    }

    pub fn snap_delta(&mut self, zoom: f32, delta: Point) -> Point {
        self.snap_delta_on_axes(zoom, delta, [true; 2])
    }

    pub fn snap_delta_on_axes(&mut self, zoom: f32, delta: Point, axes: [bool; 2]) -> Point {
        self.guides.clear();
        self.gaps.clear();
        if (delta.x.abs() + delta.y.abs()) * zoom < 3. {
            return delta;
        }
        let Some(r) = self.original.filter(|_| self.enabled && !self.bypass) else {
            return delta;
        };
        let mut snapped = delta;
        for (axis, enabled) in axes.into_iter().enumerate() {
            if !enabled {
                continue;
            }
            let (start, len, offset) = if axis == 0 {
                (r.x, r.width, delta.x)
            } else {
                (r.y, r.height, delta.y)
            };
            let mut closest: Option<(f32, Target)> = None;
            for value in [
                start + offset,
                start + len / 2. + offset,
                start + len + offset,
            ] {
                if let Some(target) = self.nearest_target(axis, value, 6. / zoom) {
                    let correction = target.value - value;
                    if closest.is_none_or(|(old, _)| correction.abs() < old.abs()) {
                        closest = Some((correction, target));
                    }
                }
            }
            let moved = Rect {
                x: r.x + delta.x,
                y: r.y + delta.y,
                ..r
            };
            let gap = spacing::nearest(&self.neighbors[axis], moved, axis, 6. / zoom);
            if let Some(gap) = gap.filter(|g| {
                closest.is_none_or(|(correction, _)| g.correction.abs() <= correction.abs())
            }) {
                if axis == 0 {
                    snapped.x += gap.correction;
                } else {
                    snapped.y += gap.correction;
                }
            } else if let Some((correction, target)) = closest {
                if axis == 0 {
                    snapped.x += correction;
                } else {
                    snapped.y += correction;
                }
                self.guides.push(Guide {
                    axis,
                    value: target.value,
                    low: target.low,
                    high: target.high,
                });
            }
        }
        let moved = Rect {
            x: r.x + snapped.x,
            y: r.y + snapped.y,
            ..r
        };
        for axis in 0..2 {
            if let Some(gap) = spacing::nearest(&self.neighbors[axis], moved, axis, 0.01 / zoom) {
                self.gaps.extend(gap.dimensions);
            }
        }
        self.extend_snap_guides(moved);
        snapped
    }
    pub fn snap_box_rect(&mut self, zoom: f32, start: Point, mut end: Point, square: bool) -> Rect {
        if end == start {
            self.guides.clear();
            return drag_rect(start, end);
        }
        let sign = point(
            if end.x < start.x { -1. } else { 1. },
            if end.y < start.y { -1. } else { 1. },
        );
        if square {
            let side = (end.x - start.x).abs().max((end.y - start.y).abs());
            end = start + sign * side;
        }
        end = self.snap_point(zoom, end, [true, true], square.then_some(sign));
        let rect = drag_rect(start, end);
        // Size clamping can reject a reference beyond the supported dimensions.
        let endpoint = point(
            if end.x < start.x {
                rect.x
            } else {
                rect.x + rect.width
            },
            if end.y < start.y {
                rect.y
            } else {
                rect.y + rect.height
            },
        );
        self.point_guides(zoom, endpoint, [true, true]);
        self.extend_snap_guides(rect);
        rect
    }

    pub fn resize_bounds_with_snapping(&mut self, zoom: f32, drag: Drag, delta: Point) -> Rect {
        let (rect, guides) = drag.apply(delta, zoom, |end, axes, direction| {
            self.snap_point(zoom, end, axes, direction)
        });
        if let Some(guides) = guides {
            self.point_guides(zoom, guides.endpoint, guides.axes);
            self.extend_snap_guides(guides.bounds);
        }
        rect
    }
}
