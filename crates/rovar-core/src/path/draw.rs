use super::{PathPoints, arrow_wings};
use crate::{
    geometry::{Point, point},
    shape::{Shape, ShapeKind},
};
use Command::*;

/// Screen-space path operations, emitted directly into the renderer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Command {
    Move(Point),
    Line(Point),
    /// Clockwise arc of at most half a turn, with axis-aligned radii.
    Arc {
        radii: Point,
        end: Point,
    },
    Cubic {
        control1: Point,
        control2: Point,
        end: Point,
    },
    Close,
}

/// Screen-space geometry only: moving, changing colors or toggling fill reuses it.
#[derive(Clone, Debug, PartialEq)]
pub struct GeometryKey {
    pub kind: ShapeKind,
    pub width: f32,
    pub height: f32,
    pub radii: [f32; 4],
    pub stroke_width: f32,
    pub stroke_layers: Vec<(f32, f32)>,
    pub outset: f32,
    pub points: PathPoints,
    pub nodes: crate::bezier::Nodes,
    pub closed: bool,
    pub zoom: f32,
    pub contours: Option<crate::boolean::Contours>,
}

impl GeometryKey {
    pub fn outset<A>(shape: &Shape<A>, zoom: f32) -> f32 {
        std::iter::once(&shape.stroke)
            .chain(&shape.stroke_layers)
            .map(|stroke| Self::stroke_outset(shape.kind, stroke, zoom))
            .fold(0., f32::max)
    }

    fn stroke_outset(kind: ShapeKind, stroke: &crate::paint::Stroke, zoom: f32) -> f32 {
        if kind == ShapeKind::Arrow {
            (stroke.width * 4.).max(12.) * zoom + 6.
        } else if kind.is_path() || kind.is_polygon() {
            (stroke.width * zoom / 2.).max(6.)
        } else {
            stroke.outset() * zoom
        }
    }

    pub fn new<A>(shape: &Shape<A>, zoom: f32) -> Self {
        Self {
            kind: if shape.kind.is_polygon() {
                ShapeKind::Bezier
            } else {
                shape.kind
            },
            width: shape.rect.width * zoom,
            height: shape.rect.height * zoom,
            radii: shape.displayed_radii().map(|r| r * zoom),
            stroke_width: if shape.stroke.enabled {
                shape.stroke.width * zoom
            } else {
                0.
            },
            outset: Self::stroke_outset(shape.kind, &shape.stroke, zoom),
            stroke_layers: shape
                .stroke_layers
                .iter()
                .map(|s| {
                    (
                        if s.enabled { s.width * zoom } else { 0. },
                        Self::stroke_outset(shape.kind, s, zoom),
                    )
                })
                .collect(),
            points: shape.points.clone(),
            nodes: if shape.kind.is_polygon() {
                crate::bezier::Nodes(std::sync::Arc::new(
                    shape
                        .polygon_points()
                        .into_iter()
                        .map(crate::bezier::Node::corner)
                        .collect(),
                ))
            } else {
                shape.nodes.clone()
            },
            closed: shape.editable_closed(),
            zoom,
            contours: None,
        }
    }

    /// Emit an outside or inside contour for a primitive's even-odd stroke.
    pub fn contour(&self, offset: f32, mut emit: impl FnMut(Command)) {
        let x = self.outset - offset;
        let y = x;
        let w = self.width + offset * 2.;
        let h = self.height + offset * 2.;
        if w <= 0. || h <= 0. {
            return;
        }
        if self.kind == ShapeKind::Ellipse {
            let right = point(x + w, y + h / 2.);
            let radii = point(w / 2., h / 2.);
            emit(Move(right));
            emit(Arc {
                radii,
                end: point(x, y + h / 2.),
            });
            emit(Arc { radii, end: right });
        } else {
            let [tl, tr, br, bl] = self.radii.map(|r| {
                if r == 0. {
                    0.
                } else {
                    (r + offset).max(0.).min(w / 2.).min(h / 2.)
                }
            });
            emit(Move(point(x + tl, y)));
            emit(Line(point(x + w - tr, y)));
            corner(&mut emit, tr, x + w, y + tr);
            emit(Line(point(x + w, y + h - br)));
            corner(&mut emit, br, x + w - br, y + h);
            emit(Line(point(x + bl, y + h)));
            corner(&mut emit, bl, x, y + h - bl);
            emit(Line(point(x, y + tl)));
            corner(&mut emit, tl, x + tl, y);
        }
        emit(Close);
    }

    fn pixel(&self, p: Point) -> Point {
        point(
            self.outset + p.x * self.width,
            self.outset + p.y * self.height,
        )
    }

    pub fn bezier_contour(&self, mut emit: impl FnMut(Command)) {
        let to_pixel = |p| self.pixel(p);
        if let Some(contours) = &self.contours {
            for contour in contours.iter() {
                if let Some(first) = contour.first() {
                    emit(Move(to_pixel(*first)));
                    for p in &contour[1..] {
                        emit(Line(to_pixel(*p)));
                    }
                    emit(Close);
                }
            }
            return;
        }
        let Some(first) = self.nodes.0.first() else {
            return;
        };
        emit(Move(to_pixel(first.anchor)));
        let segments = self.nodes.0.len().saturating_sub(1)
            + usize::from(self.closed && self.nodes.0.len() > 1);
        for i in 0..segments {
            let a = self.nodes.0[i];
            let b = self.nodes.0[(i + 1) % self.nodes.0.len()];
            emit(Cubic {
                control1: to_pixel(a.outgoing),
                control2: to_pixel(b.incoming),
                end: to_pixel(b.anchor),
            });
        }
        if self.closed {
            emit(Close);
        }
    }

    pub fn open_path(&self, mut emit: impl FnMut(Command)) {
        let Some((first, rest)) = self.points.0.split_first() else {
            return;
        };
        emit(Move(self.pixel(*first)));
        for &p in rest {
            emit(Line(self.pixel(p)));
        }
        if self.kind == ShapeKind::Arrow
            && let Some(second) = rest.first()
        {
            let local =
                |p: Point| point(p.x * self.width / self.zoom, p.y * self.height / self.zoom);
            let b = local(*second);
            let [left, right] = arrow_wings(local(*first), b, self.stroke_width / self.zoom);
            let pixel =
                |p: Point| point(self.outset + p.x * self.zoom, self.outset + p.y * self.zoom);
            emit(Move(pixel(left)));
            emit(Line(pixel(b)));
            emit(Line(pixel(right)));
        }
    }
}

fn corner(emit: &mut impl FnMut(Command), radius: f32, x: f32, y: f32) {
    let end = point(x, y);
    emit(if radius > 0. {
        Arc {
            radii: point(radius, radius),
            end,
        }
    } else {
        Line(end)
    });
}
