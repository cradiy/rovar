use super::interaction::Action;
use crate::{
    app::Studio,
    document::{Asset, Canvas},
    ui,
};
use rovar_core::{
    drawing::corners::{self, Target},
    geometry::{Point, point},
    history::Change,
    shape::Shape,
};
use solor::px;

pub(super) type Edit = corners::Edit<Asset>;

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Input {
    pub target: Target,
    pub single: bool,
    pub limit: f32,
    pub(super) pos: Point,
}

fn selected(e: &Canvas) -> Option<&Shape<Asset>> {
    if e.vector_edit.is_some() || e.tools.hand || e.tools.drawing.is_some() {
        return None;
    }
    e.selected_shape()
        .filter(|s| corners::available(s, e.view.zoom) && e.layer_editable(s.id))
}

fn position(e: &Canvas, shape: &Shape<Asset>, corner: usize) -> Point {
    let world = corners::handle(shape, corner, e.board_origin(shape.board), e.view.zoom);
    e.view.project(world)
}

pub(super) fn near(e: &Canvas, screen: Point, hover: Option<Target>) -> Option<(Target, bool)> {
    let shape = selected(e)?;
    let target = corners::hit_test(shape.id, hover, screen, |i| position(e, shape, i))?;
    let at = position(e, shape, target.corner);
    if e.layers_at(e.view.unproject(at)).first() != Some(&shape.id) {
        return None;
    }
    let d = screen - at;
    Some((target, d.x.abs().max(d.y.abs()) <= 9.))
}

pub(super) fn update(e: &mut Canvas, edit: &mut Edit, delta: Point, alt: bool) {
    if let Some(shape) = e.shapes.iter_mut().find(|s| s.id == edit.target.id) {
        edit.drag(shape, delta, e.view.zoom, alt);
    }
}

pub(super) fn finish(e: &mut Canvas, edit: Edit, commit: bool) -> Option<Input> {
    let index = e.shapes.iter().position(|s| s.id == edit.target.id)?;
    if !commit || edit.is_click() {
        e.shapes[index] = edit.original;
        let shape = &e.shapes[index];
        return commit.then(|| Input {
            target: edit.target,
            single: edit.single,
            limit: shape.rect.width.min(shape.rect.height) * 0.5,
            pos: position(e, shape, edit.target.corner) + point(22., 20.),
        });
    }
    if e.shapes[index] != edit.original {
        e.history.borrow_mut().record(
            vec![Change::Shape {
                id: edit.target.id,
                index,
                value: Some(Box::new(edit.original)),
            }],
            None,
        );
    }
    None
}

struct Indicator {
    pos: Point,
    dragging: Option<f32>,
    editing: bool,
}

fn indicator(s: &Studio) -> Option<Indicator> {
    let g = &s.gesture;
    if g.space || g.crop.is_some() {
        return None;
    }
    let e = s.editor()?;
    let shape = selected(e)?;
    let (target, dragging) = match g.drag.as_ref().map(|d| &d.action) {
        Some(Action::Corner(d)) => (d.target, Some(shape.displayed_radii()[d.target.corner])),
        Some(_) => return None,
        None => (
            match g.inline {
                Some(super::Inline::Corner(input)) => input.target,
                _ => g.corner_hover?,
            },
            None,
        ),
    };
    (target.id == shape.id).then(|| Indicator {
        pos: position(e, shape, target.corner),
        dragging,
        editing: g.inline.is_some(),
    })
}

pub(super) fn paint(
    cx: &mut solor::PaintContext<'_>,
    s: &Studio,
    c: ui::Palette,
) -> anyhow::Result<()> {
    use super::render::origin;
    let Some(v) = indicator(s) else {
        return Ok(());
    };
    cx.fill_circle(origin(v.pos), px(3.5), c.accent)?;
    if let Some(r) = v.dragging {
        super::typography::badge(cx, r.to_string(), c.text, c.panel, |_| {
            v.pos + point(22., 20.)
        })?;
    } else if !v.editing {
        cx.fill_circle(origin(v.pos), px(2.5), solor::rgb(0xffffff))?;
    }
    Ok(())
}
