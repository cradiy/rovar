use crate::{
    geometry::{MAX_SIZE, MIN_SIZE, Point, Rect, around, bounds, center, point, vector},
    property::Property,
};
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

    pub fn resize(self, start: Rect, delta: Point, limits: (Point, Point)) -> Rect {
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

fn handle_point(rect: Rect, handle: Handle) -> Point {
    point(
        rect.x + (handle.0 as f32 + 1.) * rect.width / 2.,
        rect.y + (handle.1 as f32 + 1.) * rect.height / 2.,
    )
}

fn resize(
    original: Rect,
    handle: Handle,
    delta: Point,
    proportional: bool,
    limits: (Point, Point),
) -> Rect {
    let (min, max) = limits;
    if !proportional || original.width <= 0. || original.height <= 0. {
        return handle.resize(original, delta, limits);
    }
    let sx = 1. + delta.x * handle.0 as f32 / original.width;
    let sy = 1. + delta.y * handle.1 as f32 / original.height;
    let scale = if handle.1 == 0 || (handle.0 != 0 && (sx - 1.).abs() > (sy - 1.).abs()) {
        sx
    } else {
        sy
    };
    let min_scale = (min.x / original.width).max(min.y / original.height);
    let max_scale = (max.x / original.width).min(max.y / original.height);
    let scale = scale.clamp(min_scale, max_scale);
    let width = original.width * scale;
    let height = original.height * scale;
    Rect {
        x: if handle.0 < 0 {
            original.x + original.width - width
        } else if handle.0 == 0 {
            original.x + (original.width - width) / 2.
        } else {
            original.x
        },
        y: if handle.1 < 0 {
            original.y + original.height - height
        } else if handle.1 == 0 {
            original.y + (original.height - height) / 2.
        } else {
            original.y
        },
        width,
        height,
    }
}

pub struct Drag {
    pub original: Rect,
    pub handle: Handle,
    pub angle: f32,
    pub proportional: bool,
    pub limits: (Point, Point),
}

pub struct Guides {
    pub endpoint: Point,
    pub axes: [bool; 2],
    pub bounds: Rect,
}
impl Drag {
    pub fn single(original: Rect, handle: Handle, angle: f32, shift: bool, locked: bool) -> Self {
        Self {
            original,
            handle,
            angle,
            proportional: locked || (shift && handle.0 != 0 && handle.1 != 0),
            limits: (point(MIN_SIZE, MIN_SIZE), point(MAX_SIZE, MAX_SIZE)),
        }
    }
    pub fn selection(original: Rect, handle: Handle, proportional: bool, items: &[Item]) -> Self {
        let (min, max) = scale_limits(items);
        let limits = (
            point(
                (original.width * min.x).max(MIN_SIZE.min(original.width)),
                (original.height * min.y).max(MIN_SIZE.min(original.height)),
            ),
            point(original.width * max.x, original.height * max.y),
        );
        Self {
            original,
            handle,
            angle: 0.,
            proportional,
            limits,
        }
    }
    fn build(&self, delta: Point) -> Rect {
        if self.angle == 0. {
            return resize(
                self.original,
                self.handle,
                delta,
                self.proportional,
                self.limits,
            );
        }
        let pivot = center(self.original);
        let mut r = resize(
            self.original,
            self.handle,
            vector(delta, -self.angle),
            self.proportional,
            self.limits,
        );
        let c = pivot + vector(center(r) - pivot, self.angle);
        r.x = c.x - r.width / 2.;
        r.y = c.y - r.height / 2.;
        r
    }
    fn endpoint(&self, rect: Rect) -> Point {
        let p = handle_point(rect, self.handle);
        if self.angle == 0. {
            p
        } else {
            around(p, center(rect), self.angle)
        }
    }
    pub fn apply(
        &self,
        delta: Point,
        zoom: f32,
        snap: impl FnOnce(Point, [bool; 2], Option<Point>) -> Point,
    ) -> (Rect, Option<Guides>) {
        let rect = self.build(delta);
        let rotated = self.angle != 0.;
        let distance = if rotated {
            delta.x.hypot(delta.y)
        } else {
            delta.x.abs() + delta.y.abs()
        };
        if distance * zoom < 3. {
            return (rect, None);
        }
        let Handle(x, y) = self.handle;
        let axes = [rotated || x != 0, rotated || y != 0];
        let direction = if self.proportional {
            let axis = point(
                x as f32 * self.original.width,
                y as f32 * self.original.height,
            );
            Some(if rotated {
                vector(axis, self.angle)
            } else {
                axis
            })
        } else if rotated && (x == 0 || y == 0) {
            Some(vector(point(x as f32, y as f32), self.angle))
        } else {
            None
        };
        let corner = snap(self.endpoint(rect), axes, direction);
        // Clamping can reject a target. Report guides for the final geometry.
        let rect = self.build(corner - self.endpoint(self.original));
        (
            rect,
            Some(Guides {
                endpoint: self.endpoint(rect),
                axes,
                bounds: if rotated {
                    bounds(rect, self.angle)
                } else {
                    rect
                },
            }),
        )
    }
}

pub struct Item {
    pub id: usize,
    pub parent: Option<usize>,
    pub local: Rect,
    pub world: Rect,
    pub proportional: bool,
}

impl Item {
    pub fn transformed(&self, original: Rect, rect: Rect, scale: Point, origin: Point) -> Rect {
        Rect {
            x: rect.x + (self.world.x - original.x) * scale.x - origin.x,
            y: rect.y + (self.world.y - original.y) * scale.y - origin.y,
            width: self.world.width * scale.x,
            height: self.world.height * scale.y,
        }
    }
}

pub fn numeric(
    items: &[Item],
    original: Rect,
    property: Property,
    value: f32,
) -> Option<(Rect, Point)> {
    use Property::*;
    let mut rect = original;
    let mut scale = point(1., 1.);
    match property {
        X => rect.x = value,
        Y => rect.y = value,
        Width | Height if original.width > 0. && original.height > 0. => {
            let (min, max) = scale_limits(items);
            let proportional = items.iter().any(|item| item.proportional);
            if proportional {
                let factor = (value
                    / if property == Width {
                        original.width
                    } else {
                        original.height
                    })
                .clamp(min.x.max(min.y), max.x.min(max.y));
                scale = point(factor, factor);
            } else if property == Width {
                scale.x = (value / original.width).clamp(min.x, max.x);
            } else {
                scale.y = (value / original.height).clamp(min.y, max.y);
            }
            rect.width *= scale.x;
            rect.height *= scale.y;
        }
        _ => return None,
    }

    Some((rect, scale))
}

fn scale_limits(items: &[Item]) -> (Point, Point) {
    let mut min = point(0., 0.);
    let mut max = point(f32::INFINITY, f32::INFINITY);
    for item in items {
        // Horizontal/vertical paths can legitimately have a zero-size axis.
        if item.local.width > 0. {
            min.x = f32::max(min.x, MIN_SIZE.min(item.local.width) / item.local.width);
            max.x = max.x.min(MAX_SIZE.max(item.local.width) / item.local.width);
        }
        if item.local.height > 0. {
            min.y = f32::max(min.y, MIN_SIZE.min(item.local.height) / item.local.height);
            max.y = max
                .y
                .min(MAX_SIZE.max(item.local.height) / item.local.height);
        }
    }
    (min, max)
}

#[cfg(test)]
mod tests {
    use super::*;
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
}
