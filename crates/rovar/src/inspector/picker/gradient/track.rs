use super::{App, Target, field};
use crate::{
    canvas::render::{color, origin, size},
    ui::{self, alpha, center, icon, row, show},
};
use anyhow::Result;
use rovar_core::{
    drawing::gradient::{self, Track},
    geometry::point,
    paint::{FillMode, GradientKind, GradientStop, LinearGradient, default_seam_width},
    property::Property::GradientSeam,
};
use rovar_i18n::t;
use solor::{
    Context, Div, ReadContext, SharedString, Signal, Styled, checkerboard, component, div,
    keyboard::{FocusHandle, Key},
    percent,
    pointer::{PointerDownContext, PointerEvent, PointerId},
    px,
    style::Cursor,
};
use std::{cell::Cell, rc::Rc};

const INSET: f32 = 9.;
const RAMP_TOP: f32 = 17.;
const STOP_TOP: f32 = 37.;
const HEIGHT: f32 = 22.;
const STOP_HALF_WIDTH: f32 = 8.;

fn painted_stops(
    gradient: &LinearGradient,
    active: Option<usize>,
) -> impl DoubleEndedIterator<Item = &GradientStop> {
    gradient
        .stops()
        .iter()
        .filter(move |s| Some(s.id) != active)
        .chain(active.and_then(|id| gradient.stop(id)))
}

#[derive(Clone, Copy, PartialEq)]
enum Handle {
    Stop {
        id: usize,
        initial: f32,
        width: f32,
    },
    Midpoint {
        value: gradient::Midpoint,
        width: f32,
    },
    Seam(f32),
}

#[derive(Clone, Copy, PartialEq)]
struct Drag {
    pointer: PointerId,
    handle: Handle,
    start: f32,
}

#[derive(Clone, Copy)]
struct Controls {
    app: App,
    source: Target,
    drag: Signal<Option<Drag>>,
    focus: FocusHandle,
}

impl Controls {
    fn new(app: App, cx: &mut Context<'_>, source: Target) -> Self {
        Self {
            app,
            source,
            drag: cx.signal(None),
            focus: FocusHandle::new(),
        }
    }

    fn start(
        self,
        event: &PointerEvent,
        cx: &mut PointerDownContext<'_>,
        handle: Handle,
    ) -> Result<()> {
        cx.focus(self.focus)?;
        if matches!(self.source, Target::Style) {
            self.app.assets.styles.begin_drag(cx)?;
        }
        cx.capture_pointer();
        cx.set(
            self.drag,
            Some(Drag {
                pointer: event.pointer_id(),
                handle,
                start: event.sample.position.x.get(),
            }),
        )
    }

    fn end(self, cx: &mut Context<'_>, commit: bool) -> Result<()> {
        cx.set(self.drag, None)?;
        self.source.finish(self.app, cx, commit)
    }

    fn root(self, node: Div) -> Div {
        node.track_focus(self.focus)
            .focusable()
            .on_key_down(move |event, cx| {
                if event.key == Key::Escape && cx.read(self.drag)?.is_some() {
                    self.end(cx, false)?;
                    cx.prevent_default();
                }
                Ok(())
            })
    }

    fn bind(self, node: Div) -> Div {
        node.on_pointer_move(move |event, cx| {
            let Some(d) = *cx.read(self.drag)? else {
                return Ok(());
            };
            if d.pointer != event.pointer_id() {
                return Ok(());
            }
            let delta = event.sample.position.x.get() - d.start;
            let shift = event.sample.modifiers.shift;
            self.source.preview(self.app, cx, |g| match d.handle {
                Handle::Stop { id, initial, width } => {
                    g.set_position(id, gradient::stop_position(initial, delta, width, shift));
                }
                Handle::Midpoint { value, width } => {
                    g.set_midpoint(
                        value.id,
                        gradient::midpoint(value.midpoint, delta, width * value.span),
                    );
                }
                Handle::Seam(initial) => {
                    g.seam_width = gradient::seam(initial, if shift { delta * 10. } else { delta });
                }
            })
        })
        .on_pointer_up(move |event, cx| {
            if event.is_primary_action()
                && cx
                    .read(self.drag)?
                    .is_some_and(|d| d.pointer == event.pointer_id())
            {
                self.end(cx, true)?;
            }
            Ok(())
        })
        .on_pointer_cancel(move |pointer, cx| {
            if cx.read(self.drag)?.is_some_and(|d| d.pointer == pointer) {
                self.end(cx, false)?;
            }
            Ok(())
        })
    }
}

impl Target {
    fn read<'a>(self, app: App, r: &'a ReadContext<'_>) -> Result<Option<&'a LinearGradient>> {
        Ok(match self {
            Self::Layer(field) => r
                .read(app.state)?
                .editor()
                .and_then(|e| Some(field.paint(e)?.gradient)),
            Self::Style => Some(r.read(app.assets.styles.gradient)?),
        })
    }

    fn finish(self, app: App, cx: &mut Context<'_>, commit: bool) -> Result<()> {
        match self {
            Self::Layer(target) => {
                field::finish(app, cx, target, commit)?;
                app.paint.sync(app, cx)
            }
            Self::Style => app.assets.styles.end_drag(cx, commit),
        }
    }
}

fn midpoints(controls: Controls, cx: &mut Context<'_>, width: Rc<Cell<f32>>) -> Div {
    let Controls { app, source, .. } = controls;
    let count = cx
        .derived(move |r| {
            Ok(source
                .read(app, r)?
                .map_or(0, |g| g.stops().len().saturating_sub(1)))
        })
        .expect("gradient intervals");
    div()
        .absolute()
        .top(px(0.))
        .left(px(INSET))
        .right(px(INSET))
        .h(px(16.))
        .child_match(count, move |&n| {
            let width = width.clone();
            let handles = (0..n).map(move |index| {
                let width = width.clone();
                component(move |cx| midpoint(controls, cx, width, index))
            });
            Some(div().w_full().h_full().children(handles))
        })
}

fn midpoint(controls: Controls, cx: &mut Context<'_>, width: Rc<Cell<f32>>, index: usize) -> Div {
    let Controls {
        app, source, drag, ..
    } = controls;
    let c = app.colors;
    let position = cx
        .derived(move |r| Ok(source.read(app, r)?.and_then(|g| g.midpoint_at(index))))
        .expect("gradient midpoint");
    let hover = cx.signal(false);
    let tint = cx
        .derived(move |r| {
            let handle = r.read(drag)?.as_ref().map(|d| d.handle);
            let active = matches!(handle, Some(Handle::Midpoint { value, .. })
                if r.read(position)?.is_some_and(|p| p.id == value.id));
            Ok(if active {
                c.accent
            } else if *r.read(hover)? {
                c.text
            } else {
                c.muted
            })
        })
        .expect("midpoint color");
    let label = position.map(|m| match m {
        Some(m) => SharedString::from(format!(
            "{} {}% · {}",
            t("gradient-midpoint"),
            field::decimal(m.midpoint * 100.),
            t("gradient-midpoint-reset")
        )),
        None => SharedString::default(),
    });
    let clicks = ui::DoubleClick::default();
    let target = controls.bind(
        center()
            .w(px(18.))
            .h(px(16.))
            .cursor(Cursor::EwResize)
            .on_hover(move |over, cx| cx.set(hover, over))
            .child(icon(ui::icons::DIAMOND, 11.).text_color(tint))
            .on_pointer_down(move |event, cx| {
                if !event.is_primary_action() || cx.read(drag)?.is_some() || width.get() <= 0. {
                    return Ok(());
                }
                let Some(value) = *cx.read(position)? else {
                    return Ok(());
                };
                let p = event.sample.position;
                if clicks.press(value.id, point(p.x.get(), p.y.get())) {
                    if value.midpoint != 0.5 {
                        source.edit(app, cx, |g| {
                            g.set_midpoint(value.id, 0.5);
                        })?;
                    }
                    return Ok(());
                }
                controls.start(
                    event,
                    cx,
                    Handle::Midpoint {
                        value,
                        width: width.get(),
                    },
                )
            }),
    );
    div()
        .absolute()
        .top(px(0.))
        .ml(px(-9.))
        .left(position.map(|m| percent(m.map_or(0., |m| 100. * m.position))))
        .display(position.map(|m| show(m.is_some())))
        .child(ui::hint(label, target).disabled(drag.map(|d| d.is_some())))
}

pub(in crate::inspector) fn seam(app: App, cx: &mut Context<'_>, source: Target) -> Div {
    let c = app.colors;
    let controls = Controls::new(app, cx, source);
    let current = cx
        .derived(move |r| {
            Ok(source
                .read(app, r)?
                .filter(|g| g.kind == GradientKind::Angular)
                .map(|g| g.seam_width))
        })
        .expect("angular seam");
    let clicks = ui::DoubleClick::default();
    let label = row()
        .w_full()
        .h(px(30.))
        .pl(px(9.))
        .cursor(Cursor::EwResize)
        .text_color(c.muted)
        .child(
            solor::text(t("gradient-seam-width"))
                .text_size(px(11.))
                .truncate(),
        )
        .on_pointer_down(move |event, cx| {
            if !event.is_primary_action() || cx.read(controls.drag)?.is_some() {
                return Ok(());
            }
            let Some(initial) = *cx.read(current)? else {
                return Ok(());
            };
            let p = event.sample.position;
            if clicks.press(0, point(p.x.get(), p.y.get())) {
                if initial != default_seam_width() {
                    source.edit(app, cx, |g| g.seam_width = default_seam_width())?;
                }
                return Ok(());
            }
            controls.start(event, cx, Handle::Seam(initial))
        });
    let hint = ui::hint(t("gradient-seam-hint"), controls.bind(label))
        .disabled(controls.drag.map(|d| d.is_some()));
    let control = match source {
        Target::Layer(field) => field::inline_number(app, field.with(GradientSeam), "%"),
        Target::Style => div()
            .min_w(px(0.))
            .flex_1()
            .child(app.assets.styles.gradient_input(app, cx, GradientSeam, "%")),
    };
    controls.root(
        field::frame(app, cx)
            .display(current.map(|v| show(v.is_some())))
            .child(div().flex_1().items_stretch().min_w(px(0.)).child(hint))
            .child(row().w(px(82.)).child(control)),
    )
}

pub(in crate::inspector) fn track(app: App, cx: &mut Context<'_>, source: Target) -> Div {
    let c = app.colors;
    let controls = Controls::new(app, cx, source);
    let track_width = Rc::new(Cell::new(0.));
    let handles = midpoints(controls, cx, track_width.clone());
    let editor = app.assets.styles;
    let active = match source {
        Target::Layer(_) => app.paint.stop,
        Target::Style => editor.stop,
    };
    let body = div()
        .relative()
        .h(px(60.))
        .flex_shrink(0.)
        .cursor(controls.drag.map(|d| {
            if d.is_some() {
                Cursor::EwResize
            } else {
                Cursor::Pointer
            }
        }))
        .paint(move |cx| {
            let width = (cx.size.width.get() - INSET * 2.).max(1.);
            track_width.set(width);
            let mut g = match source {
                Target::Layer(field) => {
                    let Some(p) = cx.read(app.state)?.editor().and_then(|e| field.paint(e)) else {
                        return Ok(());
                    };
                    p.gradient.clone()
                }
                Target::Style => cx.read(editor.gradient)?.clone(),
            };
            g.kind = GradientKind::Linear;
            g.angle = 90.;
            let active = *cx.read(active)?;
            let offset = origin(point(INSET, RAMP_TOP));
            let extent = size(width, HEIGHT);
            cx.fill_rounded_rect(
                offset,
                extent,
                px(5.),
                checkerboard(alpha(c.text, 50), px(5.))?,
            )?;
            cx.fill_rounded_rect(
                offset,
                extent,
                px(5.),
                color::fill(FillMode::Linear, g.stops()[0].color, &g, 1.),
            )?;
            for stop in painted_stops(&g, active) {
                let x = INSET + width * stop.position;
                cx.fill_rounded_rect(
                    origin(point(x - STOP_HALF_WIDTH, STOP_TOP)),
                    size(STOP_HALF_WIDTH * 2., HEIGHT),
                    px(5.),
                    if Some(stop.id) == active {
                        c.accent
                    } else {
                        c.border
                    },
                )?;
                cx.fill_rounded_rect(
                    origin(point(x - 6., STOP_TOP + 2.)),
                    size(12., 18.),
                    px(3.),
                    c.workspace,
                )?;
                cx.fill_rect(
                    origin(point(x - 4., STOP_TOP + 4.)),
                    size(8., 14.),
                    color::rgba(stop.color),
                )?;
            }
            Ok(())
        })
        .child(handles)
        .on_pointer_down(move |event, cx| {
            if !event.is_primary_action() || cx.read(controls.drag)?.is_some() {
                return Ok(());
            }
            let pos = event.content_position();
            let width = event.content_size().width.get() - 2. * INSET;
            let y = pos.y.get();
            if width <= 0. || !(RAMP_TOP..STOP_TOP + HEIGHT).contains(&y) {
                return Ok(());
            }
            let x = pos.x.get() - INSET;
            let (mut g, track) = match source {
                Target::Layer(field) => {
                    let Some(p) = cx.read(app.state)?.editor().and_then(|e| field.paint(e)) else {
                        return Ok(());
                    };
                    (p.gradient.clone(), Track::Fill)
                }
                Target::Style => (cx.read(editor.gradient)?.clone(), Track::Style),
            };
            let handle = painted_stops(&g, *cx.read(active)?)
                .rfind(|s| y >= STOP_TOP && (x - width * s.position).abs() < STOP_HALF_WIDTH)
                .map(|s| s.id);
            if handle.is_none() && (y >= RAMP_TOP + HEIGHT || !(0.0..width).contains(&x)) {
                return Ok(());
            }
            let Some(stop) = track.press(&mut g, handle, x, width) else {
                return Ok(());
            };
            controls.start(
                event,
                cx,
                Handle::Stop {
                    id: stop.id,
                    initial: stop.original,
                    width,
                },
            )?;
            if stop.inserted {
                source.preview(app, cx, |gradient| *gradient = g)?;
            }
            match source {
                Target::Layer(_) => app.paint.select(app, cx, Some(stop.id)),
                Target::Style => editor.select(cx, stop.id),
            }
        });
    controls.root(controls.bind(body))
}
