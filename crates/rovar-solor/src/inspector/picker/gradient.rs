use super::{App, Field, field, paints, styles};
use crate::{
    canvas::render::{color, origin, size},
    ui::{alpha, button, center, row, show},
};
use anyhow::Result;
use rovar_core::{
    drawing::gradient::{self, Track},
    geometry::point,
    paint::{FillMode, GradientKind, LinearGradient},
    property::Property::*,
};
use rovar_i18n::t;
use solor::{Context, Div, SharedString, Styled, checkerboard, component, div, px, text};
use solor_widgets::SelectOption;
use std::{cell::Cell, rc::Rc};

fn edit(
    app: App,
    cx: &mut Context<'_>,
    field: Field,
    change: impl FnOnce(&mut LinearGradient),
) -> Result<()> {
    cx.focus(app.focus)?;
    app.edit(cx, |e| field.gradient(e, change))?;
    app.paint.sync(app, cx)
}

#[derive(Clone, Copy)]
pub(in crate::inspector) enum Target {
    Layer(Field),
    Style,
}

impl Target {
    fn preview(
        self,
        app: App,
        cx: &mut Context<'_>,
        change: impl FnOnce(&mut LinearGradient),
    ) -> Result<()> {
        match self {
            Self::Layer(field) => {
                cx.update_in_place(app.state, |s| {
                    s.preview_property(field, |e| field.gradient(e, change))
                })?;
                app.paint.sync(app, cx)
            }
            Self::Style => app.assets.styles.edit_gradient(cx, change),
        }
    }
}

fn kind(app: App, cx: &mut Context<'_>, field: Field) -> Div {
    use GradientKind::*;
    let c = app.colors;
    let choices = [Linear, Radial, Angular, Diamond];
    let kind = app
        .state
        .derived(cx, move |s| {
            s.editor()
                .and_then(|e| Some(field.paint(e)?.gradient.kind))
                .unwrap_or_default()
        })
        .expect("gradient type");
    let select = field::select(
        app,
        kind.map(|kind| Some(SharedString::from(styles::gradient_name(*kind)))),
        choices.map(|kind| {
            let key = styles::gradient_name(kind);
            SelectOption::new(key, t(key))
        }),
    )
    .on_change(move |key, cx| {
        if let Some(kind) = choices
            .into_iter()
            .find(|v| styles::gradient_name(*v) == key.as_str())
        {
            edit(app, cx, field, |g| g.kind = kind)?;
        }
        Ok(())
    });
    row()
        .gap(px(6.))
        .flex_shrink(0.)
        .child(div().flex_1().min_w(px(0.)).child(select))
        .child(
            row()
                .w(px(74.))
                .display(kind.map(|k| show(*k != Radial)))
                .child(field::inline_number(app, field.with(GradientAngle), "∠")),
        )
        .child(
            button(cx, c, "arrow-left-right", 16.)
                .text_color(c.muted)
                .on_click(move |cx| edit(app, cx, field, LinearGradient::reverse)),
        )
        .child(
            button(cx, c, "rotate-cw", 16.)
                .text_color(c.muted)
                .display(kind.map(|k| show(*k != Radial)))
                .on_click(move |cx| {
                    edit(app, cx, field, |g| {
                        g.angle = (g.angle + 90.).rem_euclid(360.)
                    })
                }),
        )
}

fn stop_row(app: App, cx: &mut Context<'_>, field: Field, id: usize) -> Div {
    let c = app.colors;
    let target = field.at(id);
    let active = app.paint.stop;
    let removable = app
        .state
        .derived(cx, move |s| {
            s.editor()
                .and_then(|e| field.paint(e))
                .is_some_and(|p| p.gradient.stops().len() > 2)
        })
        .expect("removable gradient stop");
    row()
        .flex_shrink(0.)
        .h(px(38.))
        .rounded(px(6.))
        .bg(active.map(move |s| if *s == Some(id) { c.selected } else { c.input }))
        .on_pointer_down(move |_, cx| app.paint.select(app, cx, Some(id)))
        .on_focus_within(move |focus, cx| {
            if focus {
                app.paint.select(app, cx, Some(id))
            } else {
                Ok(())
            }
        })
        .child(row().w(px(85.)).child(field::inline_number(
            app,
            target.with(GradientPosition),
            "%",
        )))
        .child(paints::inline_values(app, target))
        .child(
            button(cx, c, "minus", 14.)
                .text_color(c.muted)
                .opacity(removable.map(|v| if *v { 1. } else { 0.35 }))
                .disabled(removable.map(|v| !*v))
                .on_click(move |cx| {
                    edit(app, cx, field, |g| {
                        g.remove_stop(id);
                    })
                }),
        )
}

pub(super) fn view(app: App, cx: &mut Context<'_>, field: Field) -> Div {
    let c = app.colors;
    div()
        .items_stretch()
        .gap(px(8.))
        .child(kind(app, cx, field))
        .child(
            row()
                .display(app.state.map(move |s| {
                    show(
                        s.editor()
                            .and_then(|e| field.paint(e))
                            .is_some_and(|p| p.gradient.kind == GradientKind::Angular),
                    )
                }))
                .child(field::number(
                    app,
                    field.with(GradientSeam),
                    t("gradient-seam-width"),
                )),
        )
        .child(track(app, Target::Layer(field)))
        .child(
            row()
                .h(px(30.))
                .justify_between()
                .text_color(c.muted)
                .child(text(t("stops")).text_size(px(11.)))
                .child(button(cx, c, "plus", 16.).on_click(move |cx| {
                    let mut id = None;
                    edit(app, cx, field, |g| id = g.add_stop())?;
                    app.paint.select(app, cx, id)
                })),
        )
        .child(
            div()
                .gap(px(4.))
                .items_stretch()
                .max_h(px(164.))
                .overflow_y_scroll()
                .keyed_children(app.paint.stops, move |s| {
                    component(move |cx| {
                        let id = *cx.read(s).expect("gradient stop");
                        stop_row(app, cx, field, id)
                    })
                }),
        )
}

pub(super) fn points(app: App, field: Field) -> Div {
    let c = app.colors;
    let mut tabs = row().gap(px(6.));
    for id in 0..4 {
        tabs = tabs.child(
            center()
                .flex_1()
                .cursor_pointer()
                .h(px(34.))
                .rounded(px(7.))
                .gap(px(8.))
                .bg(app.paint.stop.map(move |stop| {
                    if *stop == Some(id) {
                        c.selected
                    } else {
                        c.input
                    }
                }))
                .child(paints::swatch(app, field.at(id), false).size(px(16.)))
                .child(text((id + 1).to_string()))
                .on_click(move |cx| app.paint.select(app, cx, Some(id))),
        );
    }
    div()
        .items_stretch()
        .gap(px(8.))
        .child(tabs)
        .child_match(app.paint.stop, move |&id| {
            id.map(|id| {
                let f = field.at(id);
                row()
                    .gap(px(6.))
                    .child(field::number(app, f.with(PointX), "X"))
                    .child(field::number(app, f.with(PointY), "Y"))
                    .child(field::number(app, f.with(PointRadius), "R"))
            })
        })
}

#[derive(Clone, Copy)]
enum Drag {
    Stop { id: usize, initial: f32 },
    Midpoint { id: usize, initial: f32, span: f32 },
}

pub(in crate::inspector) fn track(app: App, source: Target) -> Div {
    const INSET: f32 = 9.;
    let c = app.colors;
    let drag = Rc::new(Cell::new(None));
    let press = drag.clone();
    let motion = drag.clone();
    let cancel = drag.clone();
    let editor = app.assets.styles;
    let active = match source {
        Target::Layer(_) => app.paint.stop,
        Target::Style => editor.stop,
    };
    div()
        .h(px(60.))
        .flex_shrink(0.)
        .cursor_pointer()
        .paint(move |cx| {
            let width = (cx.size.width.get() - INSET * 2.).max(1.);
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
            let offset = origin(point(INSET, 17.));
            let extent = size(width, 22.);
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
            for m in g.midpoints() {
                let x = INSET + m.position * width;
                cx.stroke_polygon(
                    [(x, 3.), (x + 4., 7.), (x, 11.), (x - 4., 7.)]
                        .map(|(x, y)| origin(point(x, y)))
                        .to_vec(),
                    px(1.),
                    c.text,
                )?;
            }
            for stop in g
                .stops()
                .iter()
                .filter(|s| Some(s.id) != active)
                .chain(active.and_then(|id| g.stop(id)))
            {
                let x = INSET + width * stop.position;
                if Some(stop.id) == active {
                    cx.fill_rounded_rect(
                        origin(point(x - 8., 37.)),
                        size(16., 22.),
                        px(5.),
                        c.accent,
                    )?;
                }
                cx.fill_rounded_rect(
                    origin(point(x - 6., 39.)),
                    size(12., 18.),
                    px(3.),
                    c.workspace,
                )?;
                cx.fill_rect(
                    origin(point(x - 4., 41.)),
                    size(8., 14.),
                    color::rgba(stop.color),
                )?;
            }
            Ok(())
        })
        .on_pointer_down(move |event, cx| {
            if !event.is_primary_action() {
                return Ok(());
            }
            let pos = event.content_position();
            let width = event.bounds().size.width.get() - 2. * INSET;
            if width <= 0. {
                return Ok(());
            }
            let x = pos.x.get() - INSET;
            let mut g = match source {
                Target::Layer(field) => {
                    cx.focus(app.focus)?;
                    let Some(p) = cx.read(app.state)?.editor().and_then(|e| field.paint(e)) else {
                        return Ok(());
                    };
                    p.gradient.clone()
                }
                Target::Style => {
                    editor.begin_drag(cx)?;
                    cx.read(editor.gradient)?.clone()
                }
            };
            let next = if pos.y.get() < 15. {
                let Some(m) = g.midpoints().find(|m| (m.position * width - x).abs() <= 8.) else {
                    return Ok(());
                };
                Drag::Midpoint {
                    id: m.id,
                    initial: m.midpoint,
                    span: m.span,
                }
            } else {
                let Some(stop) = Track::Fill.press(&mut g, None, x, width) else {
                    return Ok(());
                };
                if stop.inserted {
                    source.preview(app, cx, |gradient| *gradient = g)?;
                }
                match source {
                    Target::Layer(_) => app.paint.select(app, cx, Some(stop.id))?,
                    Target::Style => editor.select(cx, stop.id)?,
                }
                Drag::Stop {
                    id: stop.id,
                    initial: stop.original,
                }
            };
            cx.capture_pointer();
            press.set(Some((next, x, width)));
            Ok(())
        })
        .on_pointer_move(move |event, cx| {
            let Some((target, start, width)) = motion.get() else {
                return Ok(());
            };
            let delta = event.content_position().x.get() - INSET - start;
            source.preview(app, cx, |g| match target {
                Drag::Stop { id, initial } => {
                    g.set_position(
                        id,
                        gradient::stop_position(
                            initial,
                            delta,
                            width,
                            event.sample.modifiers.shift,
                        ),
                    );
                }
                Drag::Midpoint { id, initial, span } => {
                    g.set_midpoint(id, gradient::midpoint(initial, delta, width * span));
                }
            })
        })
        .on_pointer_up(move |_, cx| {
            if drag.take().is_some() {
                match source {
                    Target::Layer(field) => field::finish(app, cx, field, true)?,
                    Target::Style => editor.end_drag(cx, true)?,
                }
            }
            Ok(())
        })
        .on_pointer_cancel(move |_, cx| {
            cancel.take();
            match source {
                Target::Layer(field) => field::finish(app, cx, field, false),
                Target::Style => editor.end_drag(cx, false),
            }
        })
}
