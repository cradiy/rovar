use super::{origin, size};
use anyhow::Result;
use kurbo::{Arc, BezPath, PathEl, SvgArc};
use rovar_core::{
    geometry::{Point, Rect, around, center, point},
    path::{Command, GeometryKey},
    shape::{ShapeKind, StrokeAlign},
};
use solor::{Fill, FillRule, Ink, PaintContext, StrokeSide, layout::Origin, px};
use std::rc::Rc;

pub struct Path {
    rect: Rect,
    pub rotation: f32,
    contours: Vec<Rc<[Origin]>>,
    closed: bool,
    radius: Option<f32>,
}

fn coords(p: Point) -> (f64, f64) {
    (p.x.into(), p.y.into())
}

impl Path {
    pub fn new(rect: Rect, rotation: f32, key: GeometryKey) -> Self {
        let mut path = BezPath::new();
        let mut cursor = Point::default();
        let mut record = |command| {
            match command {
                Command::Move(p) => path.move_to(coords(p)),
                Command::Line(p) => path.line_to(coords(p)),
                Command::Arc { radii, end } => {
                    let arc = SvgArc {
                        from: coords(cursor).into(),
                        to: coords(end).into(),
                        radii: coords(radii).into(),
                        x_rotation: 0.,
                        large_arc: false,
                        sweep: true,
                    };
                    if let Some(arc) = Arc::from_svg_arc(&arc) {
                        arc.to_cubic_beziers(0.1, |a, b, c| path.curve_to(a, b, c));
                    } else {
                        path.line_to(coords(end));
                    }
                }
                Command::Cubic {
                    control1,
                    control2,
                    end,
                } => path.curve_to(coords(control1), coords(control2), coords(end)),
                Command::Close => path.close_path(),
            }
            cursor = match command {
                Command::Move(p) | Command::Line(p) => p,
                Command::Arc { end, .. } | Command::Cubic { end, .. } => end,
                Command::Close => cursor,
            };
        };
        match key.kind {
            ShapeKind::Bezier => key.bezier_contour(&mut record),
            k if k.is_path() => key.open_path(&mut record),
            _ => key.contour(0., &mut record),
        }
        let mut contours = Vec::new();
        let mut line = Vec::new();
        let pivot = center(rect);
        kurbo::flatten(path, 0.2, |segment| {
            if matches!(segment, PathEl::MoveTo(_)) && !line.is_empty() {
                contours.push(Rc::from(std::mem::take(&mut line)));
            }
            if let PathEl::MoveTo(p) | PathEl::LineTo(p) = segment {
                let p = point(
                    p.x as f32 + rect.x - key.outset,
                    p.y as f32 + rect.y - key.outset,
                );
                line.push(origin(around(p, pivot, rotation)));
            }
        });
        if !line.is_empty() {
            contours.push(Rc::from(line));
        }
        let radius = (rotation == 0.
            && !key.kind.is_path()
            && key.kind != ShapeKind::Ellipse
            && key.radii.iter().all(|r| *r == key.radii[0]))
        .then_some(key.radii[0]);
        Self {
            rect,
            rotation,
            contours,
            closed: !key.kind.is_path() || key.closed,
            radius,
        }
    }

    pub fn fill(&self, cx: &mut PaintContext<'_>, fill: impl Into<Fill>) -> Result<()> {
        if let Some(radius) = self.radius {
            let r = self.rect;
            cx.fill_rounded_rect(
                origin(point(r.x, r.y)),
                size(r.width, r.height),
                px(radius),
                fill,
            )
        } else {
            cx.fill_contours(self.contours.iter().cloned(), fill, FillRule::EvenOdd)
        }
    }

    pub fn clip(
        &self,
        cx: &mut PaintContext<'_>,
        paint: impl FnOnce(&mut PaintContext<'_>) -> Result<()>,
    ) -> Result<()> {
        if self.radius == Some(0.) {
            let rect = self.rect;
            cx.with_clip(origin(rect.origin()), size(rect.width, rect.height), paint)
        } else {
            cx.with_alpha_mask(|cx| self.fill(cx, solor::rgb(0xffffff)), paint)
        }
    }

    pub fn stroke(
        &self,
        cx: &mut PaintContext<'_>,
        width: f32,
        align: StrokeAlign,
        ink: Ink,
    ) -> Result<()> {
        if !self.closed {
            for line in &self.contours {
                cx.stroke_polyline(line.clone(), px(width), ink.clone())?;
            }
            return Ok(());
        }
        let side = match align {
            StrokeAlign::Center => {
                return cx.stroke_contours(self.contours.iter().cloned(), px(width), ink);
            }
            StrokeAlign::Inside => StrokeSide::Inside,
            StrokeAlign::Outside => StrokeSide::Outside,
        };
        cx.stroke_aligned_contours(
            self.contours.iter().cloned(),
            px(width),
            side,
            FillRule::EvenOdd,
            ink,
        )
    }
}
