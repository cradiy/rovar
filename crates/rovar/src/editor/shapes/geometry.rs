use gpui::{
    FillOptions, FillRule, LineCap, LineJoin, Path, PathBuilder, PathStyle, Pixels, StrokeOptions,
    point, px,
};
use rovar_core::{
    geometry::Point,
    path::{Command, GeometryKey},
    shape::ShapeKind,
};

fn record(path: &mut PathBuilder) -> impl FnMut(Command) + '_ {
    let pixel = |p: Point| point(px(p.x), px(p.y));
    move |op| match op {
        Command::Move(p) => {
            path.move_to(pixel(p));
        }
        Command::Line(p) => {
            path.line_to(pixel(p));
        }
        Command::Arc { radii, end } => {
            path.arc_to(pixel(radii), px(0.), false, true, pixel(end));
        }
        Command::Cubic {
            control1,
            control2,
            end,
        } => {
            path.cubic_bezier_to(pixel(end), pixel(control1), pixel(control2));
        }
        Command::Close => {
            path.close();
        }
    }
}

pub(super) trait BuildGeometry {
    fn build(self) -> Geometry;
    fn build_single(self) -> Geometry;
    fn bezier_geometry(self) -> Geometry;
}

impl BuildGeometry for GeometryKey {
    fn bezier_geometry(self) -> Geometry {
        let mut tolerance = 0.1;
        // Retry with coarser tessellation if exceptionally complex curves exceed u16 indices.
        let (fill, stroke) = loop {
            let mut fill = PathBuilder::fill().with_style(PathStyle::Fill(
                FillOptions::default()
                    .with_fill_rule(FillRule::EvenOdd)
                    .with_tolerance(tolerance),
            ));
            if self.closed && (self.contours.is_some() || self.nodes.0.len() >= 2) {
                self.bezier_contour(record(&mut fill));
            }
            let mut stroke =
                PathBuilder::stroke(px(self.stroke_width)).with_style(PathStyle::Stroke(
                    StrokeOptions::default()
                        .with_line_width(self.stroke_width)
                        .with_line_cap(LineCap::Round)
                        .with_line_join(LineJoin::Round)
                        .with_tolerance(tolerance),
                ));
            if self.stroke_width > 0. && (self.contours.is_some() || self.nodes.0.len() >= 2) {
                self.bezier_contour(record(&mut stroke));
            }
            match (fill.build(), stroke.build()) {
                (Ok(fill), Ok(stroke)) => break (fill, stroke),
                _ if tolerance < 1_000_000. => tolerance *= 4.,
                _ => {
                    break (
                        Path::new(point(px(0.), px(0.))),
                        Path::new(point(px(0.), px(0.))),
                    );
                }
            }
        };
        let stroke = (self.stroke_width > 0.).then_some(stroke);
        Geometry {
            key: self,
            fill,
            stroke,
            layers: Vec::new(),
        }
    }
    fn build(self) -> Geometry {
        let layers = self
            .stroke_layers
            .iter()
            .map(|&(stroke_width, outset)| {
                Self {
                    stroke_width,
                    outset,
                    stroke_layers: Vec::new(),
                    ..self.clone()
                }
                .build_single()
            })
            .collect();
        let mut geometry = self.build_single();
        geometry.layers = layers;
        geometry
    }
    fn build_single(self) -> Geometry {
        if self.kind == ShapeKind::Bezier {
            return self.bezier_geometry();
        }
        if self.kind.is_path() {
            let stroke = (self.stroke_width > 0. && self.points.0.len() >= 2).then(|| {
                // Lyon's builder uses u16 indices. Reserve room for segment bodies
                // and round joins, increasing arc tolerance only for dense, wide paths.
                // The stored centerline points and editable geometry stay unchanged.
                let round_budget = (24_000. / self.points.0.len() as f32).max(4.);
                let tolerance = (self.stroke_width / 2.
                    * (1. - (std::f32::consts::PI / round_budget).cos()))
                .max(0.1);
                let mut path =
                    PathBuilder::stroke(px(self.stroke_width)).with_style(PathStyle::Stroke(
                        StrokeOptions::default()
                            .with_tolerance(tolerance)
                            .with_line_width(self.stroke_width)
                            .with_line_cap(LineCap::Round)
                            .with_line_join(LineJoin::Round),
                    ));
                self.open_path(record(&mut path));
                path.build().expect("bounded open path")
            });
            return Geometry {
                key: self,
                fill: Path::new(point(px(0.), px(0.))),
                stroke,
                layers: Vec::new(),
            };
        }
        let mut fill = PathBuilder::fill();
        self.contour(0., record(&mut fill));
        let fill = fill.build().expect("bounded shape contour");
        let stroke = (self.stroke_width > 0.).then(|| {
            // Two contours with even-odd fill leave a real transparent hole.
            // A background-colored inner shape would erase underlying objects.
            let mut ring = PathBuilder::fill().with_style(PathStyle::Fill(
                FillOptions::default().with_fill_rule(FillRule::EvenOdd),
            ));
            self.contour(self.outset, record(&mut ring));
            self.contour(self.outset - self.stroke_width, record(&mut ring));
            ring.build().expect("bounded shape stroke contours")
        });
        Geometry {
            key: self,
            fill,
            stroke,
            layers: Vec::new(),
        }
    }
}

pub(in crate::editor) struct Geometry {
    pub key: GeometryKey,
    pub fill: Path<Pixels>,
    pub stroke: Option<Path<Pixels>>,
    pub layers: Vec<Geometry>,
}

#[cfg(test)]
mod tests {
    use super::{BuildGeometry, GeometryKey};
    use crate::{
        scene::artboard::Rect,
        scene::shape::{Shape, ShapeExt, ShapeKind, StrokeAlign},
    };
    use gpui::{Path, Pixels};

    fn covers(path: &Path<Pixels>, x: f32, y: f32) -> bool {
        path.vertices.as_chunks::<3>().0.iter().any(|triangle| {
            let sides: Vec<_> = (0..3)
                .map(|i| {
                    let a = triangle[i].xy_position;
                    let b = triangle[(i + 1) % 3].xy_position;
                    (f32::from(b.x - a.x) * (y - f32::from(a.y)))
                        - (f32::from(b.y - a.y) * (x - f32::from(a.x)))
                })
                .collect();
            sides.iter().all(|s| *s >= 0.) || sides.iter().all(|s| *s <= 0.)
        })
    }

    #[test]
    fn stroke_mesh_has_transparent_hole_and_correct_placement_even_when_inner_contour_collapses() {
        for kind in [ShapeKind::Rectangle, ShapeKind::Ellipse] {
            let mut shape = Shape::new(
                1,
                None,
                kind,
                Rect {
                    x: 0.,
                    y: 0.,
                    width: 200.,
                    height: 100.,
                },
            );
            shape.stroke.enabled = true;
            shape.stroke.width = 20.;
            for (align, outset) in [
                (StrokeAlign::Inside, 0.),
                (StrokeAlign::Center, 10.),
                (StrokeAlign::Outside, 20.),
            ] {
                shape.stroke.align = align;
                let geometry = GeometryKey::new(&shape, 1.).build();
                let stroke = geometry.stroke.unwrap();
                assert_eq!(f32::from(stroke.bounds.left()), 0.);
                assert!((f32::from(stroke.bounds.right()) - (200. + outset * 2.)).abs() < 0.1);
                assert!((f32::from(geometry.fill.bounds.left()) - outset).abs() < 0.1);
                assert!(covers(&stroke, 1., 50. + outset));
                assert!(!covers(&stroke, 21., 50. + outset));
                assert!(!covers(&stroke, 100. + outset, 50. + outset));
            }
            shape.stroke.align = StrokeAlign::Inside;
            shape.stroke.width = 60.;
            assert!(covers(
                &GeometryKey::new(&shape, 1.).build().stroke.unwrap(),
                100.,
                50.
            ));
            shape.stroke.width = 0.;
            assert!(GeometryKey::new(&shape, 1.).build().stroke.is_none());
        }
    }

    #[test]
    fn bezier_mesh_follows_curve_and_closes_fill_without_using_control_hull() {
        use crate::scene::bezier::Node;
        use rovar_core::geometry::point;
        let mut shape = Shape::new(
            1,
            None,
            ShapeKind::Bezier,
            Rect {
                x: 0.,
                y: 0.,
                width: 1.,
                height: 1.,
            },
        );
        let nodes = [
            Node {
                smooth: false,
                anchor: point(0., 0.),
                incoming: point(0., 0.),
                outgoing: point(0., 100.),
            },
            Node {
                smooth: false,
                anchor: point(200., 0.),
                incoming: point(200., 100.),
                outgoing: point(200., 0.),
            },
        ];
        shape.set_bezier(&nodes, false);
        shape.stroke.enabled = true;
        shape.stroke.width = 2.;
        assert!((shape.rect.height - 75.).abs() < 0.001);
        for zoom in [0.5, 1., 2.] {
            let key = GeometryKey::new(&shape, zoom);
            let padding = key.outset;
            let geometry = key.build();
            let stroke = geometry.stroke.unwrap();
            assert!(covers(&stroke, padding + 100. * zoom, padding + 75. * zoom));
            assert!(!covers(&stroke, padding + 100. * zoom, padding));
            assert!(geometry.fill.vertices.is_empty());
        }
        shape.set_bezier(&nodes, true);
        let key = GeometryKey::new(&shape, 1.);
        let padding = key.outset;
        let fill = key.build().fill;
        assert!(covers(&fill, padding + 100., padding + 35.));
        assert!(!covers(&fill, padding + 100., padding + 90.));
    }

    #[test]
    fn long_wide_pen_stroke_keeps_renderable_geometry() {
        let mut shape = Shape::new(
            1,
            None,
            ShapeKind::Pen,
            Rect {
                x: 0.,
                y: 0.,
                width: 1.,
                height: 1.,
            },
        );
        let points: Vec<_> = (0..4096)
            .map(|i| gpui::point(i as f32 * 2., if i % 2 == 0 { 0. } else { 10. }))
            .collect();
        shape.set_path(points.into_iter().map(crate::scene::bezier::local));
        shape.stroke.enabled = true;
        shape.stroke.width = 50_000.;
        let geometry = GeometryKey::new(&shape, 4.).build();
        let stroke = geometry.stroke.unwrap();
        assert!(!stroke.vertices.is_empty());
        assert!(f32::from(stroke.bounds.size.width) >= 8190. * 4.);
    }

    #[test]
    fn independent_corner_mesh_rounds_only_requested_corners_and_scales_with_zoom() {
        let mut shape = Shape::new(
            1,
            None,
            ShapeKind::Rectangle,
            Rect {
                x: 0.,
                y: 0.,
                width: 200.,
                height: 100.,
            },
        );
        shape.set_independent_corners(true);
        shape.corners = Some([0., 40., 0., 20.]);
        for zoom in [0.5, 1., 2.] {
            let mesh = GeometryKey::new(&shape, zoom).build().fill;
            assert!(covers(&mesh, 1. * zoom, 1. * zoom));
            assert!(!covers(&mesh, 199. * zoom, 1. * zoom));
            assert!(covers(&mesh, 199. * zoom, 99. * zoom));
            assert!(!covers(&mesh, 1. * zoom, 99. * zoom));
            assert!(covers(&mesh, 100. * zoom, 50. * zoom));
        }
    }
}
