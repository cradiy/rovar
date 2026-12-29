use super::{Canvas, Gesture, PaintContext, Point, Result, Rgba, origin, point, px, rgb, size};
use crate::canvas::vector::midpoint;
use kurbo::{BezPath, PathEl};
use rovar_core::{
    bezier::Node,
    geometry::{around, center},
};

pub(super) fn paint(cx: &mut PaintContext<'_>, e: &Canvas, g: &Gesture, color: Rgba) -> Result<()> {
    if let Some(shape) = e.vector_shape() {
        let offset = e.board_origin(shape.board);
        let pivot = center(shape.rect);
        let screen = |p| {
            e.view
                .project(offset + around(p, pivot, shape.layer.rotation))
        };
        let mut nodes = shape.editable_nodes();
        for n in &mut nodes {
            *n = n.map(screen);
        }
        curve(cx, &nodes, shape.editable_closed(), color)?;
        handles(
            cx,
            &nodes,
            e.selected_node
                .filter(|(id, _)| *id == shape.id)
                .map(|(_, i)| i),
            color,
        )?;
        if let Some((id, i)) = e.vector_hover
            && id == shape.id
            && !g.space
            && g.drag.is_none()
            && !e.vector_bend
            && let Some(p) = midpoint(&nodes, i)
        {
            dot(cx, p, 4., color, true, false)?;
        }
    }
    if let Some(pen) = &g.pen {
        let screen = |p| e.view.project(p);
        let nodes: Vec<_> = pen.nodes().iter().map(|n| n.map(screen)).collect();
        if g.drag.is_none()
            && !g.space
            && let Some(hover) = pen.hover
            && let Some(edge) = pen.preview(hover, e.view.zoom)
        {
            curve(cx, &edge.map(|n| n.map(screen)), false, color)?;
        }
        handles(cx, &nodes, None, color)?;
    }
    Ok(())
}

fn curve(cx: &mut PaintContext<'_>, nodes: &[Node], closed: bool, color: Rgba) -> Result<()> {
    if nodes.len() < 2 {
        return Ok(());
    }
    let xy = |p: Point| (p.x as f64, p.y as f64);
    let mut path = BezPath::new();
    path.move_to(xy(nodes[0].anchor));
    for i in 0..nodes.len() - 1 + usize::from(closed) {
        let next = nodes[(i + 1) % nodes.len()];
        path.curve_to(xy(nodes[i].outgoing), xy(next.incoming), xy(next.anchor));
    }
    let mut line = Vec::new();
    kurbo::flatten(path, 0.2, |cmd| {
        if let PathEl::MoveTo(p) | PathEl::LineTo(p) = cmd {
            line.push(origin(point(p.x as f32, p.y as f32)));
        }
    });
    cx.stroke_polyline(line, px(1.), color)
}

fn handles(
    cx: &mut PaintContext<'_>,
    nodes: &[Node],
    selected: Option<usize>,
    color: Rgba,
) -> Result<()> {
    for n in nodes {
        if n.incoming != n.anchor || n.outgoing != n.anchor {
            cx.stroke_polyline(
                [origin(n.incoming), origin(n.anchor), origin(n.outgoing)],
                px(1.),
                color,
            )?;
        }
    }
    for (i, n) in nodes.iter().enumerate() {
        for p in [n.incoming, n.outgoing] {
            if p != n.anchor {
                dot(cx, p, 3., color, true, false)?;
            }
        }
        dot(cx, n.anchor, 4., color, n.smooth, selected == Some(i))?;
    }
    Ok(())
}

pub(super) fn dot(
    cx: &mut PaintContext<'_>,
    p: Point,
    r: f32,
    color: Rgba,
    round: bool,
    active: bool,
) -> Result<()> {
    if p.x < -r || p.y < -r || p.x > cx.size.width.get() + r || p.y > cx.size.height.get() + r {
        return Ok(());
    }
    let mut fill = |radius: f32, ink| {
        if round {
            cx.fill_circle(origin(p), px(radius), ink)
        } else {
            cx.fill_rect(
                origin(p - point(radius, radius)),
                size(2. * radius, 2. * radius),
                ink,
            )
        }
    };
    fill(r, color)?;
    if !active {
        fill(r - 1., rgb(0xffffff))?;
    }
    Ok(())
}
