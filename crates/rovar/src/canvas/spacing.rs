use super::{
    Gesture, Inline,
    interaction::Action,
    render::{origin, size},
    typography,
};
use crate::{
    document::{Asset, Canvas},
    ui::{Palette, alpha},
};
use rovar_core::{
    arrangement::SpacingPlan,
    geometry::{MAX_SIZE, Point, point},
    history::Change,
    text::TextBuffer,
};
use solor::{PaintContext, px, style::Cursor};

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Handle {
    pub(super) index: usize,
    horizontal: bool,
    pos: Point,
    gap: f32,
}

impl Handle {
    fn label(self) -> Point {
        self.pos
            + if self.horizontal {
                point(-26., -36.)
            } else {
                point(14., -12.)
            }
    }

    fn cursor(self, p: Point) -> Option<Cursor> {
        let offset = p - self.pos;
        let label = p - self.label();
        if offset.x.abs() <= 9. && offset.y.abs() <= 9. {
            Some(if self.horizontal {
                Cursor::EwResize
            } else {
                Cursor::NsResize
            })
        } else if (0. ..=52.).contains(&label.x) && (0. ..=24.).contains(&label.y) {
            Some(Cursor::EwResize)
        } else {
            None
        }
    }
}

fn handles<'a>(e: &'a Canvas, plan: &'a SpacingPlan) -> impl Iterator<Item = Handle> + 'a {
    plan.handles()
        .enumerate()
        .map(|(index, (pos, gap))| Handle {
            index,
            horizontal: plan.axis() == 0,
            pos: e.view.project(pos),
            gap,
        })
}

pub(super) fn hit(e: &Canvas, p: Point) -> Option<(Handle, Cursor)> {
    if e.tools.hand || e.tools.drawing.is_some() {
        return None;
    }
    let plan = e.spacing_plan()?;
    handles(e, &plan).find_map(|h| Some((h, h.cursor(p)?)))
}

pub(super) struct Drag {
    plan: SpacingPlan,
    before: Vec<Change<Asset>>,
    handle: Handle,
    label: bool,
}

impl Drag {
    pub fn begin(e: &Canvas, p: Point) -> Option<Box<Self>> {
        let (handle, _) = hit(e, p)?;
        let d = p - handle.pos;
        Some(Box::new(Self {
            plan: e.spacing_plan()?,
            before: e.before_geometry(),
            handle,
            label: d.x.abs().max(d.y.abs()) > 9.,
        }))
    }

    pub fn update(&self, e: &mut Canvas, delta: Point, shift: bool) {
        let gap = if self.label {
            (delta.x.abs() >= 3.).then(|| {
                (self.handle.gap + delta.x.round() * if shift { 10. } else { 1. })
                    .clamp(0., MAX_SIZE)
            })
        } else {
            self.plan.dragged_gap(self.handle.gap, delta, e.view.zoom)
        };
        if let Some(gap) = gap {
            e.apply_spacing(&self.plan, gap);
        } else {
            e.restore_batch(&self.before, TextBuffer::restore);
        }
    }

    pub fn finish(self, e: &mut Canvas, commit: bool, moved: bool) -> Option<Inline> {
        if !commit {
            e.restore_batch(&self.before, TextBuffer::restore);
        } else if self.label && !moved {
            return Some(Inline::Gap {
                index: self.handle.index,
                pos: self.handle.label() - point(12., 1.),
                horizontal: self.handle.horizontal,
            });
        } else if e.batch_changed(&self.before, TextBuffer::snapshot) {
            e.history.borrow_mut().record(self.before, None);
        }
        None
    }
}

pub(super) fn paint(
    cx: &mut PaintContext<'_>,
    e: &Canvas,
    g: &Gesture,
    c: Palette,
) -> anyhow::Result<()> {
    if g.space
        || e.tools.hand
        || e.tools.drawing.is_some()
        || g.drag
            .as_ref()
            .is_some_and(|d| !matches!(d.action, Action::Spacing(_)))
    {
        return Ok(());
    }
    let Some(plan) = e.spacing_plan() else {
        return Ok(());
    };
    for h in handles(e, &plan) {
        let active = g.gap_hover == Some(h.index);
        let border = if active {
            c.component
        } else {
            alpha(c.component, 85)
        };
        let bg = if active { c.hover } else { c.selected };
        cx.fill_rounded_rect(
            origin(h.pos - point(9., 9.)),
            size(18., 18.),
            px(5.),
            border,
        )?;
        cx.fill_rounded_rect(origin(h.pos - point(8., 8.)), size(16., 16.), px(4.), bg)?;
        let (width, height) = if h.horizontal { (2., 10.) } else { (10., 2.) };
        cx.fill_rounded_rect(
            origin(h.pos - point(width, height) * 0.5),
            size(width, height),
            px(1.),
            c.component,
        )?;
        if !matches!(g.inline, Some(Inline::Gap { index, .. }) if index == h.index) {
            let value = crate::inspector::decimal(h.gap).to_string();
            cx.fill_rounded_rect(origin(h.label()), size(52., 24.), px(5.), c.selected)?;
            typography::centered(cx, value, h.label() + point(26., 4.), c.text)?;
        }
    }
    Ok(())
}
