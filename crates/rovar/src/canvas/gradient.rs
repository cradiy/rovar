use super::render::{color, origin};
use crate::{document::Canvas, inspector::Field, ui::Palette};
use rovar_core::{
    drawing::gradient::drag_point,
    geometry::{Point, Rect},
    paint::{FillMode, PointGradient},
    viewport::Viewport,
};
use solor::{PaintContext, px, rgb};

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Handles {
    pub field: Field,
    pub gradient: PointGradient,
    pub rect: Rect,
    pub angle: f32,
}

impl Handles {
    fn positions(self, view: Viewport) -> [Point; 4] {
        self.gradient
            .points
            .map(|p| view.project(p.world_position(self.rect, self.angle)))
    }

    pub(super) fn hit(self, view: Viewport, screen: Point) -> Option<Drag> {
        if self.rect.width <= 0. || self.rect.height <= 0. {
            return None;
        }
        let index = self
            .positions(view)
            .into_iter()
            .enumerate()
            .rev()
            .map(|(i, p)| (i, p - screen))
            .map(|(i, d)| (i, d.x.hypot(d.y)))
            .filter(|(_, d)| *d <= 9.)
            .min_by(|a, b| a.1.total_cmp(&b.1))?
            .0;
        Some(Drag {
            initial: self,
            index,
            zoom: view.zoom,
        })
    }

    pub(super) fn paint(
        self,
        cx: &mut PaintContext<'_>,
        view: Viewport,
        c: Palette,
    ) -> anyhow::Result<()> {
        for (i, p) in self.positions(view).into_iter().enumerate() {
            let border = if self.field.stop.unwrap_or(0) == i {
                c.accent
            } else {
                rgb(0xffffff)
            };
            cx.fill_circle(origin(p), px(9.), border)?;
            cx.fill_circle(origin(p), px(7.), c.panel)?;
            cx.fill_circle(
                origin(p),
                px(5.),
                color::rgba(self.gradient.points[i].color),
            )?;
        }
        Ok(())
    }
}

pub(super) struct Drag {
    initial: Handles,
    index: usize,
    zoom: f32,
}

impl Drag {
    pub fn field(&self) -> Field {
        self.initial.field.at(self.index)
    }

    pub fn update(&self, e: &mut Canvas, delta: Point, shift: bool) {
        let Handles {
            mut gradient,
            rect,
            angle,
            field,
        } = self.initial;
        let p = &mut gradient.points[self.index];
        p.position = drag_point(p.position, rect, angle, self.zoom, delta, shift);
        field.set_mode(e, FillMode::Points(gradient));
    }
}
