use super::{
    App, Field, button,
    field::{number, string},
    icon, row, show,
};
use crate::canvas::render::color;
use rovar_core::property::Property::{Color, Opacity, StrokeWidth};
use rovar_i18n::t;
use solor::{Context, Div, Styled, component, div, px, rgba, text};

pub fn section(app: App, cx: &mut Context<'_>, stroke: bool) -> Div {
    let c = app.colors;
    let count = app
        .state
        .derived(cx, move |s| {
            s.editor().map_or(0, |e| Field::paint_count(e, stroke))
        })
        .expect("paint count");
    let available = app.state.map(move |s| {
        show(s.editor().is_some_and(|e| {
            if let Some(shape) = e.selected_shape() {
                stroke || shape.can_fill()
            } else {
                !stroke && (e.selected_text.is_some() || e.selected_board().is_some())
            }
        }))
    });
    let name = if stroke { "stroke" } else { "fill" };
    super::section(app)
        .display(available)
        .child(
            row()
                .justify_between()
                .h(px(24.))
                .child(text(t(name)).font_weight(600))
                .child(
                    button(cx, c, "plus", 16.)
                        .text_color(c.muted)
                        .display(
                            app.state.map(|s| {
                                show(s.editor().is_some_and(|e| e.selected_text.is_none()))
                            }),
                        )
                        .on_click(move |cx| {
                            app.edit(cx, |e| {
                                if e.selected_shape.is_some() {
                                    e.edit_shape(|s| s.add_paint(stroke));
                                } else if !stroke {
                                    e.edit_board(None, |b| b.add_fill());
                                }
                            })
                        }),
                ),
        )
        .keyed_children(count, move |index| {
            component(move |cx| {
                paint(
                    app,
                    cx,
                    Field {
                        property: Color,
                        index,
                        stroke,
                    },
                )
            })
        })
}

fn paint(app: App, cx: &mut Context<'_>, field: Field) -> Div {
    let c = app.colors;
    let stroke = field.stroke;
    let visibility = app
        .state
        .derived(cx, move |s| {
            if s.editor()
                .and_then(|e| field.color(e))
                .is_some_and(|(_, _, hidden)| hidden)
            {
                "eye-off"
            } else {
                "eye"
            }
        })
        .expect("paint visibility");
    let controls = row()
        .display(
            app.state
                .map(|s| show(s.editor().is_some_and(|e| e.selected_text.is_none()))),
        )
        .child(
            button(cx, c, "minus", 14.)
                .size(px(24.))
                .text_color(c.muted)
                .on_click(move |cx| {
                    app.edit(cx, |e| {
                        if field.index >= Field::paint_count(e, stroke) {
                            return;
                        }
                        if e.selected_shape.is_some() {
                            e.edit_shape(|s| s.remove_paint(stroke, field.index));
                        } else if !stroke {
                            e.edit_board(None, |b| b.remove_fill(field.index));
                        }
                    })
                }),
        );
    let hex = row()
        .flex_1()
        .min_w(px(0.))
        .px(px(7.))
        .h(px(32.))
        .rounded(px(8.))
        .bg(c.input)
        .border(px(1.))
        .border_color(c.border)
        .gap(px(8.))
        .child(
            div()
                .size(px(18.))
                .rounded(px(4.))
                .flex_shrink(0.)
                .bg(app.state.map(move |s| {
                    s.editor()
                        .and_then(|e| field.color(e))
                        .map_or(rgba(0), |(value, _, _)| color::rgba(value))
                })),
        )
        .child(string(app, field));
    div()
        .items_stretch()
        .gap(px(6.))
        .flex_shrink(0.)
        .child(
            row()
                .gap(px(4.))
                .child(hex)
                .child(
                    row()
                        .w(px(73.))
                        .child(number(app, field.with(Opacity), "%")),
                )
                .child(
                    row()
                        .display(
                            app.state.map(|s| {
                                show(s.editor().is_some_and(|e| e.selected_text.is_none()))
                            }),
                        )
                        .child(
                            row()
                                .justify_center()
                                .size(px(24.))
                                .cursor_pointer()
                                .text_color(c.muted)
                                .child(icon(visibility, 14.))
                                .on_click(move |cx| {
                                    app.edit(cx, |e| {
                                        field.edit(
                                            e,
                                            |s| {
                                                if stroke {
                                                    s.stroke.hidden = !s.stroke.hidden
                                                } else {
                                                    s.fill_hidden = !s.fill_hidden
                                                }
                                            },
                                            |b| b.fill_hidden = !b.fill_hidden,
                                        )
                                    })
                                }),
                        )
                        .child(controls),
                ),
        )
        .when(stroke, |item| {
            item.child(row().child(number(
                app,
                field.with(StrokeWidth),
                t("stroke-width-short"),
            )))
        })
}
