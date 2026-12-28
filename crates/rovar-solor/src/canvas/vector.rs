use crate::{
    app::{App, Studio},
    document::{Asset, Canvas},
    ui::{self, icon, row},
};
use anyhow::Result;
use rovar_core::{
    bezier::{Node, nearest_segment},
    drawing::{
        PathDrag, edit_path,
        nodes::{EditablePath, NodeAction},
    },
    geometry::{Point, around, center, vector},
    shape::Shape,
};
use rovar_i18n::t;
use solor::{Context, Div, SharedString, Styled, div, px, rgba, text};
use solor_widgets::MenuItem;

pub(super) fn midpoint(nodes: &[Node], i: usize) -> Option<Point> {
    let a = nodes.get(i)?;
    let b = nodes.get(i + 1).unwrap_or(&nodes[0]);
    Some((a.anchor + b.anchor) * 0.125 + (a.outgoing + b.incoming) * 0.375)
}

pub(super) enum Hit {
    Handle(usize, usize, Point),
    Midpoint(usize),
    Segment(usize, f32),
}

pub(super) fn hit(e: &Canvas, world: Point) -> Option<Hit> {
    let shape = e.vector_shape()?;
    let angle = shape.layer.rotation;
    let p = around(
        world - e.board_origin(shape.board),
        center(shape.rect),
        -angle,
    );
    let nodes = shape.editable_nodes();
    let near = |at: Point| {
        let d = p - at;
        d.x.abs().max(d.y.abs()) * e.view.zoom <= 6.
    };
    for (index, node) in nodes.iter().enumerate().rev() {
        for (part, at) in [(0, node.anchor), (1, node.incoming), (2, node.outgoing)] {
            if near(at) {
                return Some(Hit::Handle(index, part, vector(at - p, angle)));
            }
        }
    }
    if let Some((id, i)) = e.vector_hover
        && id == shape.id
        && !e.vector_bend
        && midpoint(&nodes, i).is_some_and(near)
    {
        return Some(Hit::Midpoint(i));
    }
    let (i, t) = nearest_segment(&nodes, shape.editable_closed(), p, 8. / e.view.zoom)?;
    if !e.vector_bend && midpoint(&nodes, i).is_some_and(near) {
        return Some(Hit::Midpoint(i));
    }
    Some(Hit::Segment(i, t))
}

enum DragKind {
    Endpoint,
    Handle(usize, Point),
    Segment(Option<f32>),
}

pub(super) struct Drag {
    before: Shape<Asset>,
    index: usize,
    kind: DragKind,
}

impl Drag {
    pub fn endpoint(e: &Canvas, screen: Point) -> Option<usize> {
        let shape = e.selected_shape()?;
        if e.vector_edit.is_some()
            || !shape.kind.is_line()
            || shape.points.0.len() < 2
            || !e.layer_editable(shape.id)
        {
            return None;
        }
        let offset = e.board_origin(shape.board);
        (0..2).find(|&i| {
            let d = e.view.project(shape.display_path_point(i) + offset) - screen;
            d.x.abs().max(d.y.abs()) <= 6.
        })
    }

    pub fn line(shape: &Shape<Asset>, index: usize) -> Box<Self> {
        Box::new(Self {
            before: shape.clone(),
            index,
            kind: DragKind::Endpoint,
        })
    }

    pub fn begin(e: &mut Canvas, hit: Hit, double: bool) -> Option<Box<Self>> {
        let id = e.vector_edit?;
        e.vector_hover = None;
        let (index, kind) = match hit {
            Hit::Handle(i, part, offset) => {
                e.selected_node = Some((id, i));
                (i, DragKind::Handle(part, offset))
            }
            Hit::Segment(i, t) if !double => {
                e.selected_node = None;
                (
                    i,
                    DragKind::Segment(e.vector_bend.then_some(t.clamp(0.05, 0.95))),
                )
            }
            Hit::Midpoint(i) => {
                edit(e, |p| p.split(i, 0.5));
                return None;
            }
            Hit::Segment(i, t) => {
                edit(e, |p| p.split(i, t));
                return None;
            }
        };
        Some(Box::new(Self {
            before: e.vector_shape()?.clone(),
            index,
            kind,
        }))
    }

    pub fn update(
        &self,
        e: &mut Canvas,
        start: Point,
        world: Point,
        shift: bool,
        snapping: &mut rovar_core::snapping::Snapping,
    ) {
        let origin = e.board_origin(self.before.board);
        let Some(shape) = e.shapes.iter_mut().find(|s| s.id == self.before.id) else {
            return;
        };
        if world == start {
            snapping.clear_guides();
            shape.clone_from(&self.before);
            return;
        }
        let (mode, pos) = match self.kind {
            DragKind::Endpoint => {
                shape.clone_from(&self.before);
                let mut p = self.before.display_path_point(self.index) + (world - start);
                let anchor = self.before.display_path_point(1 - self.index);
                if shift {
                    p = rovar_core::geometry::snap_line(anchor, p);
                }
                p = snapping.snap_point(
                    e.view.zoom,
                    p + origin,
                    [true; 2],
                    shift.then_some(p - anchor),
                ) - origin;
                rovar_core::drawing::move_endpoint(shape, self.index, p);
                return;
            }
            DragKind::Handle(part, offset) => (PathDrag::Handle(part), world + offset),
            DragKind::Segment(t) => (
                PathDrag::Segment {
                    start: start - origin,
                    t,
                },
                world,
            ),
        };
        edit_path(shape, &self.before, self.index, mode, pos - origin, shift);
    }

    pub fn cancel(self, e: &mut Canvas) {
        if let Some(shape) = e.shapes.iter_mut().find(|s| s.id == self.before.id) {
            *shape = self.before;
        }
    }

    pub fn finish(self, e: &mut Canvas) {
        e.finish_path_change(self.before, e.selected_node);
    }
}

fn edit(e: &mut Canvas, change: impl FnOnce(&mut EditablePath) -> bool) {
    if let Some(mut path) = e.node_path()
        && change(&mut path)
    {
        e.seal_text_edits();
        e.apply_node_path(&path);
    }
}

pub(super) fn nudge(e: &mut Canvas, delta: Point) {
    let Some(shape) = e.vector_shape() else {
        return;
    };
    let rotation = shape.layer.rotation;
    edit(e, |path| {
        path.nudge(delta, rotation);
        path.selected().is_some()
    });
}

pub fn perform(app: App, cx: &mut Context<'_>, action: NodeAction) -> Result<()> {
    if cx.read(app.nodes)?.is_some_and(|c| c.enabled(action)) {
        cx.focus(app.focus)?;
        app.edit(cx, |e| edit(e, |p| p.perform(action)))?;
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq)]
pub struct Controls {
    pub selected: bool,
    pub smooth: bool,
    pub closed: bool,
    pub bend: bool,
    removable: bool,
    idle: bool,
}

impl Controls {
    pub fn read(s: &Studio) -> Option<Self> {
        let e = s.editor()?;
        let p = e.node_path()?;
        Some(Self {
            selected: p.selected().is_some(),
            smooth: p.smooth(),
            closed: p.closed(),
            bend: e.vector_bend,
            removable: p.enabled(NodeAction::Delete),
            idle: s.gesture.idle(),
        })
    }

    pub fn enabled(self, action: NodeAction) -> bool {
        self.idle
            && match action {
                NodeAction::ToggleClosed => true,
                NodeAction::Delete => self.removable,
                _ => self.selected,
            }
    }
}

pub const ACTIONS: [(NodeAction, &str, &str); 5] = [
    (NodeAction::Insert, "insert-node", "plus"),
    (NodeAction::Delete, "delete-node", "trash-2"),
    (NodeAction::Corner, "corner-node", "diamond"),
    (NodeAction::Smooth, "smooth-node", "circle"),
    (NodeAction::ToggleClosed, "close-path", "unlink"),
];

pub fn label(action: NodeAction, key: &'static str, c: Option<Controls>) -> SharedString {
    SharedString::from(t(
        if matches!(action, NodeAction::ToggleClosed) && c.is_some_and(|v| v.closed) {
            "open-path"
        } else {
            key
        },
    ))
}

pub(super) fn menu(app: App) -> MenuItem {
    let items = ACTIONS
        .into_iter()
        .map(|(action, key, glyph)| {
            MenuItem::action(app.nodes.map(move |&v| label(action, key, v)), move |cx| {
                perform(app, cx, action)
            })
            .icon(glyph)
            .disabled(
                app.nodes
                    .map(move |v| !v.is_some_and(|c| c.enabled(action))),
            )
        })
        .collect();
    MenuItem::submenu(t("path-nodes"), items).icon("pen-tool")
}

pub fn toolbar(app: App, cx: &mut Context<'_>) -> Div {
    let c = app.colors;
    let mut bar = row()
        .p(px(6.))
        .gap(px(6.))
        .rounded(px(12.))
        .bg(c.panel)
        .border(px(1.))
        .border_color(ui::alpha(c.text, 36))
        .on_pointer_down(|_, _| Ok(()));
    for (mode, title, glyph, hint) in [
        (Some(false), "nodes", "mouse-pointer-2", "nodes-hint"),
        (Some(true), "bend", "spline", "bend-hint"),
        (None, "done", "check", "done"),
    ] {
        if mode.is_none() {
            bar = bar.child(div().w(px(1.)).h(px(20.)).bg(c.border));
        }
        let hover = cx.signal(false);
        let bg = cx
            .derived(move |r| {
                Ok(
                    if r.read(app.nodes)?.is_some_and(|v| Some(v.bend) == mode) {
                        c.selected
                    } else if *r.read(hover)? {
                        c.hover
                    } else {
                        rgba(0)
                    },
                )
            })
            .expect("node tool state");
        let button = row()
            .gap(px(6.))
            .px(px(10.))
            .h(px(32.))
            .rounded(px(6.))
            .bg(bg)
            .cursor_pointer()
            .text_size(px(12.))
            .text_color(c.text)
            .child(icon(glyph, 16.))
            .child(text(t(title)).whitespace_nowrap())
            .on_hover(move |over, cx| cx.set(hover, over))
            .on_click(move |cx| {
                cx.focus(app.focus)?;
                cx.update_in_place(app.state, |s| {
                    if let Some(e) = s.editor_mut() {
                        if let Some(bend) = mode {
                            e.vector_bend = bend;
                            e.vector_hover = None;
                        } else {
                            e.end_vector_edit();
                        }
                    }
                })
            });
        bar = bar.child(crate::ui::hint(t(hint), button));
    }
    div()
        .absolute()
        .inset_x(px(0.))
        .bottom(px(94.))
        .flex_row()
        .justify_center()
        .pointer_events(solor::style::PointerEvents::None)
        .child(bar)
}
