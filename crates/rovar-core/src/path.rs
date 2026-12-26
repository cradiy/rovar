mod draw;
use crate::{
    bezier::Node,
    geometry::{Point, Rect, point},
    shape::ShapeKind,
};
pub use draw::{Command, GeometryKey};
use std::sync::Arc;

/// Immutable normalized points shared by rendering and history snapshots.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct PathPoints(pub Arc<Vec<Point>>);
impl PartialEq for PathPoints {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0) || self.0 == other.0
    }
}
impl Point {
    pub fn in_rect(self, r: Rect) -> Self {
        point(r.x + self.x * r.width, r.y + self.y * r.height)
    }
    pub fn relative_to(self, r: Rect) -> Self {
        point(
            if r.width > 0. {
                (self.x - r.x) / r.width
            } else {
                0.
            },
            if r.height > 0. {
                (self.y - r.y) / r.height
            } else {
                0.
            },
        )
    }
}

impl PathPoints {
    pub fn normalize(points: impl Iterator<Item = Point>, line: bool) -> Option<(Rect, Self)> {
        let mut points: Vec<_> = points.collect();
        let mut min = *points.first()?;
        let mut max = min;
        for p in &points {
            min.x = min.x.min(p.x);
            min.y = min.y.min(p.y);
            max.x = max.x.max(p.x);
            max.y = max.y.max(p.y);
        }
        let floor = if line { 0. } else { 1. };
        let rect = Rect {
            x: min.x,
            y: min.y,
            width: (max.x - min.x).max(floor),
            height: (max.y - min.y).max(floor),
        };
        for p in &mut points {
            *p = p.relative_to(rect);
        }
        Some((rect, Self(Arc::new(points))))
    }
}

pub fn primitive(rect: Rect, kind: ShapeKind, radii: [f32; 4]) -> Vec<Node> {
    let Rect {
        x,
        y,
        width: w,
        height: h,
    } = rect;
    const K: f32 = 0.552_284_8;
    if kind == ShapeKind::Ellipse {
        let rx = w / 2.;
        let ry = h / 2.;
        return [
            (point(x + rx, y), point(K * rx, 0.)),
            (point(x + w, y + ry), point(0., K * ry)),
            (point(x + rx, y + h), point(-K * rx, 0.)),
            (point(x, y + ry), point(0., -K * ry)),
        ]
        .into_iter()
        .map(|(p, tangent)| Node {
            anchor: p,
            incoming: p - tangent,
            outgoing: p + tangent,
            smooth: true,
        })
        .collect();
    }
    let [tl, tr, br, bl] = radii;
    let mut nodes = Vec::new();
    for (a, b, ca, cb, radius) in [
        (
            point(x, y + tl),
            point(x + tl, y),
            point(x, y + tl * (1. - K)),
            point(x + tl * (1. - K), y),
            tl,
        ),
        (
            point(x + w - tr, y),
            point(x + w, y + tr),
            point(x + w - tr * (1. - K), y),
            point(x + w, y + tr * (1. - K)),
            tr,
        ),
        (
            point(x + w, y + h - br),
            point(x + w - br, y + h),
            point(x + w, y + h - br * (1. - K)),
            point(x + w - br * (1. - K), y + h),
            br,
        ),
        (
            point(x + bl, y + h),
            point(x, y + h - bl),
            point(x + bl * (1. - K), y + h),
            point(x, y + h - bl * (1. - K)),
            bl,
        ),
    ] {
        let mut start = Node::corner(a);
        if radius > 0. {
            let mut end = Node::corner(b);
            start.outgoing = ca;
            end.incoming = cb;
            nodes.extend([start, end]);
        } else {
            nodes.push(start);
        }
    }
    nodes
}

pub fn arrow_wings(a: Point, b: Point, width: f32) -> [Point; 2] {
    let d = b - a;
    let length = d.x.hypot(d.y);
    // A compact, right-angle chevron: each wing sits 45 degrees from the shaft.
    // Limit its depth on short arrows so the head does not dominate the line.
    let head = (width * 3.5).max(10.).min(length * 0.35);
    let d = d / length.max(0.001);
    let base = b - d * head;
    let normal = point(-d.y, d.x) * head;
    [base + normal, base - normal]
}

pub fn polygon_points(
    vertices: usize,
    star: bool,
    inner_radius: f32,
    mirrored: [bool; 2],
) -> Vec<Point> {
    let count = vertices.clamp(3, 60);

    let total = count * if star { 2 } else { 1 };
    let mut points: Vec<_> = (0..total)
        .map(|i| {
            let angle =
                std::f32::consts::TAU * i as f32 / total as f32 - std::f32::consts::FRAC_PI_2;
            let r = if star && i % 2 == 1 { inner_radius } else { 1. };
            point(angle.cos() * r, angle.sin() * r)
        })
        .collect();
    let min = points
        .iter()
        .fold(point(f32::INFINITY, f32::INFINITY), |a, p| {
            point(a.x.min(p.x), a.y.min(p.y))
        });
    let max = points
        .iter()
        .fold(point(f32::NEG_INFINITY, f32::NEG_INFINITY), |a, p| {
            point(a.x.max(p.x), a.y.max(p.y))
        });
    for p in &mut points {
        p.x = (p.x - min.x) / (max.x - min.x);
        p.y = (p.y - min.y) / (max.y - min.y);
        if mirrored[0] {
            p.x = 1. - p.x;
        }
        if mirrored[1] {
            p.y = 1. - p.y;
        }
    }
    points
}
