use super::{
    Action, App, Canvas, Gesture, Index, PaintContext, Point, Result, alpha, origin, point, project,
};
use kurbo::PathEl;
use rovar_core::presentation::Trigger;
use solor::{Stroke, px};

pub(super) fn paint(
    app: App,
    cx: &mut PaintContext<'_>,
    editor: &Canvas,
    index: &Index,
    gesture: &Gesture,
) -> Result<()> {
    let c = app.colors;
    let trigger = *cx.read(app.prototype.trigger)?;
    let drag = gesture
        .drag
        .as_ref()
        .and_then(|motion| match &motion.action {
            Action::Connect(drag, _) => Some(drag.as_ref()),
            _ => None,
        });
    let coords = |p: Point| kurbo::Point::new(p.x.into(), p.y.into());
    for wire in editor.connection_wires(index, trigger, drag) {
        if !wire.visible(cx.size.width.get(), cx.size.height.get()) {
            continue;
        }
        let width = px(if wire.active { 2. } else { 1.5 });
        let stroke = Stroke::new(width);
        let (stroke, color) = match wire.trigger {
            Trigger::Click => (stroke, c.accent),
            Trigger::Hover => (stroke.dashed(px(5.), px(4.)), c.text),
        };
        let color = if wire.active {
            color
        } else {
            alpha(color, 140)
        };
        let mut line = Vec::new();
        let path = [
            PathEl::MoveTo(coords(wire.from)),
            PathEl::CurveTo(coords(wire.first), coords(wire.last), coords(wire.to)),
        ];
        kurbo::flatten(path, 0.25, |segment| {
            if let PathEl::MoveTo(p) | PathEl::LineTo(p) = segment {
                line.push(origin(point(p.x as f32, p.y as f32)));
            }
        });
        cx.stroke_polyline(line, stroke, color)?;
        let arrow = 7. * wire.direction;
        cx.stroke_polyline(
            [
                origin(wire.to + point(arrow, -4.)),
                origin(wire.to),
                origin(wire.to + point(arrow, 4.)),
            ],
            width,
            color,
        )?;
    }
    if let Some(rect) = drag
        .and_then(|d| d.target.as_ref())
        .and_then(|(id, _)| editor.indexed_world_bounds(*id, index))
    {
        let r = project(editor.view, rect);
        let p = r.origin();
        cx.stroke_polygon(
            [
                origin(p),
                origin(p + point(r.width, 0.)),
                origin(p + point(r.width, r.height)),
                origin(p + point(0., r.height)),
            ],
            px(2.),
            c.accent,
        )?;
    }
    if let Some((_, p)) = gesture.port(editor, index) {
        cx.fill_circle(origin(p), px(8.), c.panel)?;
        cx.fill_circle(origin(p), px(6.), c.accent)?;
    }
    Ok(())
}
