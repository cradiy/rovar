mod track;
use super::{App, Field, field, paints, styles};
use crate::ui::{button, center, hint, icons, row, show};
use anyhow::Result;
use rovar_core::{
    paint::{GradientKind, LinearGradient},
    property::Property::*,
};
use rovar_i18n::t;
use solor::{Context, Div, SharedString, Styled, component, div, px, text};
use solor_widgets::SelectOption;
pub(in crate::inspector) use track::{seam, track};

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
    fn edit(
        self,
        app: App,
        cx: &mut Context<'_>,
        change: impl FnOnce(&mut LinearGradient),
    ) -> Result<()> {
        match self {
            Self::Layer(field) => edit(app, cx, field, change),
            Self::Style => app.assets.styles.edit_gradient(cx, change),
        }
    }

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
        .child(hint(
            t("gradient-reverse"),
            button(cx, c, icons::ARROW_LEFT_RIGHT, 16.)
                .text_color(c.muted)
                .on_click(move |cx| edit(app, cx, field, LinearGradient::reverse)),
        ))
        .child(
            div().display(kind.map(|k| show(*k != Radial))).child(hint(
                t("rotate-quarter"),
                button(cx, c, icons::ROTATE_CW, 16.)
                    .text_color(c.muted)
                    .on_click(move |cx| {
                        edit(app, cx, field, |g| {
                            g.angle = (g.angle + 90.).rem_euclid(360.)
                        })
                    }),
            )),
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
            button(cx, c, icons::MINUS, 14.)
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
        .child(seam(app, cx, Target::Layer(field)))
        .child(track(app, cx, Target::Layer(field)))
        .child(
            row()
                .h(px(30.))
                .justify_between()
                .text_color(c.muted)
                .child(text(t("stops")).text_size(px(11.)))
                .child(hint(
                    t("stop-add"),
                    button(cx, c, icons::PLUS, 16.).on_click(move |cx| {
                        let mut id = None;
                        edit(app, cx, field, |g| id = g.add_stop())?;
                        app.paint.select(app, cx, id)
                    }),
                )),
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
