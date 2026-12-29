use super::{App, Canvas, Field, field, picker, properties, section as card};
use crate::ui::{Menu, alpha, button, hint, row, show};
use rovar_core::{
    paint::{FillMode, rgb},
    property::Property::*,
    text::StyleChange,
};
use rovar_i18n::t;
use solor::{
    Context, Div, SharedString, Signal, Styled, checkerboard, component, div, px, rgba, text,
};

#[derive(Clone, Copy, PartialEq, Eq)]
struct Stack {
    start: usize,
    end: usize,
    text: bool,
    align_stroke: bool,
}

fn stack(e: &Canvas, stroke: bool) -> Option<Stack> {
    properties::selected(e)?;
    let shape = e.selected_paint_shape();
    if let Some(s) = shape {
        if !stroke && !s.can_fill() {
            return None;
        }
    } else if stroke || (e.selected_text.is_none() && e.selected_board().is_none()) {
        return None;
    }
    let start = usize::from(Field::layer(stroke, 0).paint(e).is_none());
    Some(Stack {
        start,
        end: start + Field::paint_count(e, stroke),
        text: e.selected_text.is_some(),
        align_stroke: stroke
            && e.multi_selection.is_empty()
            && shape.is_some_and(|s| s.kind.supports_stroke_alignment()),
    })
}

pub(super) fn current(
    e: &Canvas,
    stroke: bool,
    entry: Option<(uuid::Uuid, Field)>,
) -> Option<Field> {
    let stack = stack(e, stroke)?;
    Some(
        entry
            .filter(|&(owner, f)| {
                Field::owner(e) == Some(owner) && (stack.start..stack.end).contains(&f.index)
            })
            .map_or(Field::layer(stroke, stack.start), |(_, f)| f),
    )
}

pub(super) fn active(app: App, cx: &mut Context<'_>, stroke: bool) -> Signal<Field> {
    cx.derived(move |r| {
        let entry = r.read(app.paint.active)?[stroke as usize];
        let index = r
            .read(app.state)?
            .editor()
            .and_then(|e| current(e, stroke, entry))
            .map_or(0, |f| f.index);
        Ok(Field::layer(stroke, index))
    })
    .expect("active paint layer")
}

pub fn section(app: App, cx: &mut Context<'_>, stroke: bool) -> Div {
    let stack = app
        .state
        .derived(cx, move |s| s.editor().and_then(|e| stack(e, stroke)))
        .expect("paint stack");
    let current = active(app, cx, stroke);
    div()
        .items_stretch()
        .flex_shrink(0.)
        .display(stack.map(|v| show(v.is_some())))
        .child_match(stack, move |&stack| {
            stack.map(|stack| {
                component(move |cx| {
                    let c = app.colors;
                    let mut header = row().gap(px(4.)).h(px(30.));
                    if stack.start < stack.end {
                        let linked = cx
                            .derived(move |r| {
                                let f = *r.read(current)?;
                                Ok(r.read(app.state)?
                                    .editor()
                                    .and_then(|e| f.paint(e))
                                    .is_some_and(|p| p.linked.is_some()))
                            })
                            .expect("linked color style");
                        header = header.child(picker::trigger(
                            app,
                            Menu::Styles(stroke),
                            button(cx, c, "palette", 15.).size(px(26.)).text_color(
                                linked.map(move |on| if *on { c.accent } else { c.muted }),
                            ),
                        ));
                    }
                    header = header.child(
                        text(t(if stroke { "stroke" } else { "fill" }))
                            .font_weight(600)
                            .flex_1(),
                    );
                    if stack.end > stack.start + 1 {
                        for up in [true, false] {
                            let allowed = move |f: &Field| {
                                if up {
                                    f.index + 1 < stack.end
                                } else {
                                    f.index > stack.start
                                }
                            };
                            header = header.child(
                                button(cx, c, if up { "chevron-up" } else { "chevron-down" }, 15.)
                                    .size(px(24.))
                                    .text_color(c.muted)
                                    .disabled(current.map(move |f| !allowed(f)))
                                    .opacity(
                                        current.map(move |f| if allowed(f) { 1. } else { 0.3 }),
                                    )
                                    .on_click(move |cx| {
                                        let from = cx.read(current)?.index;
                                        let to = if up { from + 1 } else { from.saturating_sub(1) };
                                        app.edit(cx, |e| {
                                            if !(stack.start..stack.end).contains(&to) || from == to
                                            {
                                                return;
                                            }
                                            if let Some(shape) = e.selected_paint_shape() {
                                                e.edit_shape_at(shape.id, |s| {
                                                    s.swap_paints(stroke, from, to)
                                                });
                                            } else {
                                                e.edit_board(None, |b| b.swap_fills(from, to));
                                            }
                                        })?;
                                        app.paint.activate(app, cx, Field::layer(stroke, to))
                                    }),
                            );
                        }
                    }
                    if !stack.text {
                        header =
                            header.child(button(cx, c, "plus", 16.).text_color(c.muted).on_click(
                                move |cx| {
                                    let mut index = 0;
                                    app.edit(cx, |e| {
                                        index = if let Some(shape) = e.selected_paint_shape() {
                                            e.edit_shape_at(shape.id, |s| s.add_paint(stroke))
                                        } else {
                                            e.edit_board(None, |b| b.add_fill())
                                        }
                                        .unwrap_or_default();
                                    })?;
                                    app.paint.activate(app, cx, Field::layer(stroke, index))
                                },
                            ));
                    }
                    let mut section = card(app).child(header);
                    for i in (stack.start..stack.end).rev() {
                        let field = Field::layer(stroke, i);
                        let mut content = paint(app, cx, field, stack);
                        if stack.end - stack.start > 1 {
                            content = content.p(px(4.)).rounded(px(8.)).bg(current.map(move |s| {
                                if *s == field {
                                    alpha(c.accent, 20)
                                } else {
                                    rgba(0)
                                }
                            }));
                        }
                        section = section.child(content);
                    }
                    section
                })
            })
        })
}

fn paint(app: App, cx: &mut Context<'_>, field: Field, stack: Stack) -> Div {
    let c = app.colors;
    let stroke = field.stroke;
    let index = field.index;
    let mut entry = row()
        .on_focus_within(move |focus, cx| {
            if focus {
                app.paint.activate(app, cx, field)
            } else {
                Ok(())
            }
        })
        .child(values(
            app,
            field,
            if stack.text { Row::Text } else { Row::Layer },
        ));
    if !stack.text {
        let visibility = app
            .state
            .derived(cx, move |s| {
                if s.editor()
                    .and_then(|e| field.paint(e))
                    .is_some_and(|p| p.hidden)
                {
                    "eye-off"
                } else {
                    "eye"
                }
            })
            .expect("paint visibility");
        entry = entry
            .child(hint(
                visibility.map(|v| {
                    SharedString::from(t(if *v == "eye-off" {
                        "paint-enable"
                    } else {
                        "paint-hide"
                    }))
                }),
                button(cx, c, visibility, 15.)
                    .size(px(26.))
                    .ml(px(2.))
                    .text_color(c.muted)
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
            ))
            .child(
                button(cx, c, "minus", 15.)
                    .size(px(26.))
                    .text_color(c.muted)
                    .on_click(move |cx| {
                        app.edit(cx, |e| {
                            if field.paint(e).is_none() {
                                return;
                            }
                            if let Some(shape) = e.selected_paint_shape() {
                                e.edit_shape_at(shape.id, |s| s.remove_paint(stroke, index));
                            } else {
                                e.edit_board(None, |b| b.remove_fill(index));
                            }
                        })
                    }),
            );
    }
    div()
        .items_stretch()
        .gap(px(8.))
        .flex_shrink(0.)
        .child(entry)
        .when(stroke, |d| {
            d.child(stroke_controls(app, cx, field, stack.align_stroke))
        })
}

fn stroke_controls(app: App, cx: &mut Context<'_>, field: Field, alignable: bool) -> Div {
    use rovar_core::shape::StrokeAlign::*;
    let mut controls = row().gap(px(6.)).child(field::number(
        app,
        field.with(StrokeWidth),
        t("stroke-width"),
    ));
    if !alignable {
        return controls;
    }
    for (align, name, label) in [
        (Inside, "arrow-down-to-line", "stroke-inside"),
        (Center, "minus", "stroke-center"),
        (Outside, "arrow-up-from-line", "stroke-outside"),
    ] {
        controls = controls.child(hint(
            t(label),
            field::choice(
                app,
                cx,
                name,
                app.state.map(move |s| {
                    s.editor()
                        .and_then(|e| field.stroke_layer(e.selected_paint_shape()?))
                        .is_some_and(|p| p.align == align)
                }),
            )
            .on_click(move |cx| {
                app.edit(cx, |e| field.edit(e, |s| s.stroke.align = align, |_| {}))
            }),
        ));
    }
    controls
}

pub fn highlight(app: App, cx: &mut Context<'_>) -> Div {
    let field = Field::from(TextBackgroundColor);
    let enabled = app
        .state
        .derived(cx, move |s| {
            s.editor().and_then(|e| field.paint(e)).is_some()
        })
        .expect("text highlight");
    let symbol = enabled
        .derived(cx, |v| if *v { "minus" } else { "plus" })
        .expect("highlight icon");
    card(app)
        .display(
            app.state
                .map(|s| show(s.editor().is_some_and(|e| e.selected_text.is_some()))),
        )
        .child(
            row()
                .justify_between()
                .h(px(30.))
                .child(text(t("text-background")).font_weight(600))
                .child(hint(
                    enabled.map(|v| {
                        SharedString::from(t(if *v {
                            "text-background-remove"
                        } else {
                            "text-background-add"
                        }))
                    }),
                    button(cx, app.colors, symbol, 16.)
                        .text_color(app.colors.muted)
                        .on_click(move |cx| {
                            let color = (!*cx.read(enabled)?).then(|| rgb(0xffe066));
                            app.edit(cx, |e| properties::style(e, StyleChange::Background(color)))
                        }),
                )),
        )
        .child(
            row()
                .display(enabled.map(|v| show(*v)))
                .child(values(app, field, Row::Text)),
        )
}

pub(super) fn swatch(app: App, field: Field, layer: bool) -> Div {
    let c = app.colors;
    div()
        .size(px(18.))
        .flex_shrink(0.)
        .bg(checkerboard(alpha(c.text, 49), px(4.)).expect("checkerboard"))
        .child(component(move |cx| {
            let fill = if field.source == super::Source::Batch {
                app.batch.derived(cx, |batch| {
                    batch
                        .and_then(super::Batch::color)
                        .map(|color| alpha(crate::canvas::render::color::rgba(color), 255))
                        .unwrap_or_else(|| rgba(0))
                        .into()
                })
            } else {
                app.state.derived(cx, move |s| {
                    let Some(p) = s.editor().and_then(|e| field.paint(e)) else {
                        return rgba(0).into();
                    };
                    if p.mode == FillMode::Image {
                        rgba(0).into()
                    } else if layer || field.stop.is_none() {
                        p.fill()
                    } else {
                        crate::canvas::render::color::rgba(p.sample(field.stop)).into()
                    }
                })
            }
            .expect("paint swatch");
            div()
                .w_full()
                .h_full()
                .bg(fill)
                .overflow_hidden()
                .when(layer && !field.solid_only(), |node| {
                    node.child(
                        div()
                            .w_full()
                            .h_full()
                            .paint(move |cx| picker::image::preview(app, field, cx)),
                    )
                })
                .border(px(1.))
                .border_color(alpha(c.text, 32))
        }))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Row {
    Layer,
    Text,
    Inline,
}

pub(super) fn inline_values(app: App, field: Field) -> Div {
    values(app, field, Row::Inline)
}

pub(super) fn solid_values(app: App, field: Field) -> Div {
    values(app, field, Row::Layer)
}

fn values(app: App, field: Field, kind: Row) -> Div {
    row()
        .min_w(px(0.))
        .flex_1()
        .child(component(move |cx| value_row(app, cx, field, kind)))
}

fn value_row(app: App, cx: &mut Context<'_>, field: Field, kind: Row) -> Div {
    let inspector = kind != Row::Inline;
    let entry = if inspector {
        field::frame(app, cx)
    } else {
        row().h(px(30.))
    };
    let preview = swatch(app, field, inspector);
    let entry = entry
        .flex_1()
        .min_w(px(0.))
        .px(px(7.))
        .gap(px(if inspector { 6. } else { 9. }));
    let entry = if inspector {
        entry.child(hint(
            t("edit-color"),
            picker::trigger(app, Menu::Picker(field), preview),
        ))
    } else {
        entry.child(preview)
    };
    let (value, opacity) = if !inspector {
        (
            entry.child(field::string(app, field)),
            field::inline_number(app, field.alpha(), "%"),
        )
    } else if field.solid_only() {
        (
            entry.child(field::string(app, field)),
            field::number(app, field.alpha(), "%"),
        )
    } else {
        let target = cx
            .derived(move |r| {
                let Some(e) = r.read(app.state)?.editor() else {
                    return Ok(None);
                };
                let Some(p) = field.paint(e).filter(|p| p.mode != FillMode::Image) else {
                    return Ok(None);
                };
                let last = r.read(app.paint.active)?[field.stroke as usize]
                    .filter(|&(owner, f)| Field::owner(e) == Some(owner) && field.index == f.index)
                    .and_then(|(_, f)| f.stop);
                Ok(Some(Field {
                    stop: p.stop(last),
                    ..field
                }))
            })
            .expect("paint color target");
        let value = entry.child_match(target, move |&target| {
            Some(match target {
                Some(color) => field::string(app, color),
                None => row().child(text(t("shape-image"))),
            })
        });
        // Text has no separate paint layer opacity. Its alpha follows the active stop.
        let opacity = if kind == Row::Text {
            row().flex_1().child_match(target, move |&target| {
                target.map(|color| field::number(app, color.alpha(), "%"))
            })
        } else {
            field::number(app, field.alpha(), "%")
        };
        (value, opacity)
    };
    row()
        .min_w(px(0.))
        .flex_1()
        .h(px(if inspector { 32. } else { 30. }))
        .flex_shrink(0.)
        .gap(px(4.))
        .child(value)
        .child(
            row()
                .w(px(82.))
                .when(inspector, |d| d.w(solor::percent(38.)).max_w(px(76.)))
                .flex_shrink(0.)
                .child(opacity),
        )
}
