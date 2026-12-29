use super::{
    Canvas, Gesture, PaintContext, Palette, Result, Viewport, alpha, origin, outline, point,
    project, size, typography,
};
use rovar_core::{
    geometry::union,
    measurement::{Dimension, distances},
};

pub(super) fn paint(cx: &mut PaintContext<'_>, e: &Canvas, g: &Gesture, c: Palette) -> Result<()> {
    for guide in g.snapping.guides() {
        let start = if guide.axis == 0 {
            point(guide.value, guide.low)
        } else {
            point(guide.low, guide.value)
        };
        let length = (guide.high - guide.low) * e.view.zoom;
        let extent = if guide.axis == 0 {
            size(1., length)
        } else {
            size(length, 1.)
        };
        cx.fill_rect(
            origin(e.view.project(start)),
            extent,
            alpha(c.component, 204),
        )?;
    }
    for gap in g.snapping.gaps() {
        dimension(cx, e.view, *gap, c)?;
    }
    if let Some(id) = g.measure_target
        && g.idle()
        && !g.space
        && !e.is_selected(id)
        && let Some(target) = e.world_bounds(id)
        && let Some(source) = e
            .selection_ids()
            .into_iter()
            .filter_map(|i| e.world_bounds(i))
            .reduce(union)
    {
        outline(cx, project(e.view, target), 0., c.guide, false)?;
        for gap in distances(source, target) {
            dimension(cx, e.view, gap, c)?;
        }
    }
    Ok(())
}

fn dimension(cx: &mut PaintContext<'_>, view: Viewport, d: Dimension, c: Palette) -> Result<()> {
    let h = d.axis == 0;
    let at = |v| {
        view.project(if h {
            point(v, d.cross)
        } else {
            point(d.cross, v)
        })
    };
    let (a, b) = (at(d.start), at(d.end));
    let (offset, tick) = if h {
        (point(0., -3.), size(1., 7.))
    } else {
        (point(-3., 0.), size(7., 1.))
    };
    cx.fill_rect(
        origin(a),
        size((b.x - a.x).max(1.), (b.y - a.y).max(1.)),
        c.guide,
    )?;
    for p in [a, b] {
        cx.fill_rect(origin(p + offset), tick, c.guide)?;
    }
    let n = (d.end - d.start).abs();
    let label = if (n - n.round()).abs() < 0.05 {
        format!("{n:.0}")
    } else {
        format!("{n:.1}")
    };
    let center = (a + b) * 0.5;
    typography::badge(cx, label, c.guide, c.selected, |w| {
        if h {
            center - point(w / 2., 23.)
        } else {
            center + point(5., -10.)
        }
    })
}
