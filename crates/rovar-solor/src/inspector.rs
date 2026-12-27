mod field;
mod paints;
mod properties;
mod prototype;
pub use field::Scrub;

use crate::{
    app::App,
    canvas,
    document::Canvas,
    layers,
    ui::{self, Menu, alpha, button, center, empty, icon, menu_button, row, segment, show},
};
use field::{number, string};
use properties::{Field, layer, selected};
use rovar_core::{
    arrangement::{Arrangement, LayoutAction},
    blend::Mode,
    property::Property::*,
    shape::ShapeKind,
    text::TextFormat,
};
use rovar_i18n::{count, t};
use solor::{Context, Div, SharedString, Styled, component, div, px, text};
use solor_widgets::{Select, SelectOption};

fn section(app: App) -> Div {
    let c = app.colors;
    div()
        .items_stretch()
        .gap(px(8.))
        .p(px(12.))
        .flex_shrink(0.)
        .rounded(px(12.))
        .bg(alpha(c.text, 6))
        .border(px(1.))
        .border_color(alpha(c.text, 15))
}
fn heading(label: &'static str) -> Div {
    row()
        .h(px(20.))
        .gap(px(8.))
        .font_weight(600)
        .child(text(t(label)))
}

fn style_select(app: App, select: Select) -> Select {
    let c = app.colors;
    select.full_width().style_with(move |s, _| {
        s.height = px(32.);
        s.min_width = px(0.).into();
        s.radius = px(7.);
        s.bg = c.input.into();
        s.border_width = px(1.);
        s.border_color = c.border;
        s.font_size = px(12.);
        s.value_fg = c.text;
        s.placeholder_fg = c.muted;
        s.chevron_fg = c.muted;
        s.padding_x = px(8.);
        s.gap = px(4.);
        s.shadows = Default::default();
    })
}

fn title(app: App, cx: &mut Context<'_>) -> Div {
    let c = app.colors;
    let selection = app
        .state
        .derived(cx, |s| {
            let Some(e) = s.editor() else {
                return ("layers", String::new(), false);
            };
            let Some(id) = selected(e) else {
                return (
                    "layers",
                    count("selection-count", e.multi_selection.len()),
                    false,
                );
            };
            let kind = if let Some(shape) = e.selected_shape() {
                canvas::shape_label(shape.kind)
            } else if e.selected_text.is_some() {
                t("text-box")
            } else if e.hierarchy.groups.contains_key(&id) {
                t("group")
            } else {
                t("artboard")
            };
            (layers::symbol(e, id), kind.to_string(), true)
        })
        .expect("object header");
    let symbol = selection.derived(cx, |s| s.0).expect("kind");
    div()
        .items_stretch()
        .gap(px(10.))
        .px(px(8.))
        .py(px(5.))
        .flex_shrink(0.)
        .child(
            row()
                .gap(px(8.))
                .child(
                    center()
                        .size(px(30.))
                        .bg(c.input)
                        .rounded(px(8.))
                        .text_color(c.accent)
                        .child(icon(symbol, 16.)),
                )
                .child(
                    text(selection.map(|s| SharedString::from(s.1.clone())))
                        .font_weight(600)
                        .flex_1()
                        .truncate(),
                ),
        )
        .child(
            row()
                .h(px(32.))
                .px(px(8.))
                .gap(px(10.))
                .rounded(px(8.))
                .bg(c.input)
                .border(px(1.))
                .border_color(c.border)
                .display(selection.map(|s| show(s.2)))
                .child(icon("pencil", 14.).text_color(c.muted))
                .child(string(app, Name)),
        )
}

fn arrangement(e: &Canvas) -> Arrangement {
    let ids = rovar_core::selection::roots(
        e.selection_ids(),
        |id| e.layer_editable(id),
        |id| e.ancestors(id),
    );
    let board = ids
        .first()
        .and_then(|id| e.object_rect(*id)?.0)
        .and_then(|id| e.board_by_id(id))
        .map(|b| b.rect);
    let items = ids
        .iter()
        .filter_map(|&id| Some((id, e.world_bounds(id)?)))
        .collect();
    Arrangement::new(items, board)
}

fn arrange(e: &mut Canvas, action: LayoutAction) {
    let set = arrangement(e);
    if !set.supports(action) {
        return;
    }
    let before = e.before_geometry();
    let mut changed = false;
    set.apply(action, |id, delta| {
        if delta == Default::default() {
            return;
        }
        let group = e.hierarchy.groups.contains_key(&id) && !e.hierarchy.layouts.contains_key(&id);
        let ids = if group {
            e.descendants(&std::collections::BTreeSet::from([id]))
        } else {
            std::collections::BTreeSet::from([id])
        };
        for &child in &ids {
            if let Some((parent, mut r)) = e.object_rect(child)
                && parent.is_none_or(|p| !ids.contains(&p))
            {
                r.x += delta.x;
                r.y += delta.y;
                e.set_object_rect(child, parent, r);
                changed = true;
            }
        }
    });
    if changed {
        e.history.borrow_mut().record(before, None);
    }
}

fn layout(app: App, cx: &mut Context<'_>) -> Div {
    let c = app.colors;
    let mut align = row().justify_between();
    let enabled = app
        .state
        .derived(cx, |s| {
            let items = s.editor().map(arrangement);
            LayoutAction::ALL.map(|a| items.as_ref().is_some_and(|it| it.supports(a)))
        })
        .expect("alignments");
    for (i, name) in [
        "align-start-vertical",
        "align-center-vertical",
        "align-end-vertical",
        "align-start-horizontal",
        "align-center-horizontal",
        "align-end-horizontal",
        "move-horizontal",
        "move-vertical",
    ]
    .into_iter()
    .enumerate()
    {
        align = align.child(
            button(cx, c, name, 14.)
                .size(px(28.))
                .opacity(enabled.map(move |v| if v[i] { 1. } else { 0.28 }))
                .on_click(move |cx| app.edit(cx, |e| arrange(e, LayoutAction::ALL[i]))),
        );
    }
    let link = app
        .state
        .derived(cx, |s| {
            if s.editor()
                .and_then(|e| e.layer_info(selected(e)?))
                .is_some_and(|(l, _)| l.aspect_locked)
            {
                "link"
            } else {
                "unlink"
            }
        })
        .expect("aspect lock");
    let geometry = app
        .state
        .derived(cx, |s| {
            s.editor().is_some_and(|e| e.multi_selection.is_empty())
        })
        .expect("editable layout");
    section(app).child(heading("layout")).child(align).child(
        div()
            .items_stretch()
            .gap(px(8.))
            .display(geometry.map(|v| show(*v)))
            .child(
                row()
                    .gap(px(8.))
                    .child(number(app, X, "X"))
                    .child(number(app, Y, "Y")),
            )
            .child(
                row()
                    .gap(px(8.))
                    .child(number(app, Width, "W"))
                    .child(number(app, Height, "H"))
                    .child(
                        center()
                            .size(px(24.))
                            .cursor_pointer()
                            .child(icon(link, 14.))
                            .on_click(move |cx| {
                                app.edit(cx, |e| {
                                    if let Some(id) = selected(e) {
                                        layer(e, id, |l| l.aspect_locked = !l.aspect_locked);
                                    }
                                })
                            }),
                    ),
            )
            .child(
                row()
                    .w(px(123.))
                    .display(app.state.map(|s| {
                        show(s.editor().is_some_and(|e| {
                            e.selected_shape.is_some() || e.selected_text.is_some()
                        }))
                    }))
                    .child(number(app, Rotation, "↻")),
            ),
    )
}

fn appearance(app: App) -> Div {
    let current = app.state.map(|s| {
        s.editor().and_then(|e| {
            Some(SharedString::from(
                e.layer_info(selected(e)?)?.0.blend.css(),
            ))
        })
    });
    let blend = Select::new(
        current,
        Mode::ALL.map(|m| SelectOption::new(m.css(), t(m.key()))),
    )
    .on_change(move |key, cx| {
        app.edit(cx, |e| {
            if let Some(id) = selected(e)
                && let Some(mode) = Mode::ALL.into_iter().find(|m| m.css() == key.as_str())
            {
                layer(e, id, |l| l.blend = mode);
            }
        })
    });
    section(app)
        .display(
            app.state
                .map(|s| show(s.editor().and_then(selected).is_some())),
        )
        .child(heading("appearance"))
        .child(
            row()
                .gap(px(8.))
                .child(div().w(px(156.)).child(style_select(app, blend)))
                .child(number(app, LayerOpacity, "%")),
        )
        .child(
            row()
                .gap(px(8.))
                .display(app.state.map(|s| {
                    show(
                        s.editor()
                            .and_then(|e| e.selected_shape())
                            .is_some_and(|s| s.kind.supports_corners()),
                    )
                }))
                .child(number(app, Radius, "R"))
                .child(
                    center()
                        .h(px(32.))
                        .px(px(12.))
                        .rounded(px(8.))
                        .cursor_pointer()
                        .bg(app.colors.input)
                        .child(text(t("corners-full")))
                        .on_click(move |cx| {
                            app.edit(cx, |e| {
                                e.edit_shape(|s| {
                                    s.radius = s.rect.width.min(s.rect.height) / 2.;
                                    s.corners = None;
                                });
                            })
                        }),
                ),
        )
        .child(
            row()
                .gap(px(8.))
                .display(app.state.map(|s| {
                    show(
                        s.editor()
                            .and_then(|e| e.selected_shape())
                            .is_some_and(|s| s.kind.is_polygon()),
                    )
                }))
                .child(number(app, Vertices, "N"))
                .child(
                    row()
                        .flex_1()
                        .display(app.state.map(|s| {
                            show(
                                s.editor()
                                    .and_then(|e| e.selected_shape())
                                    .is_some_and(|s| s.kind == ShapeKind::Star),
                            )
                        }))
                        .child(number(app, InnerRadius, "%")),
                ),
        )
}

fn typography(app: App) -> Div {
    let c = app.colors;
    let mut styles = row().gap(px(6.));
    for (label, format) in [
        ("B", TextFormat::Bold),
        ("I", TextFormat::Italic),
        ("U", TextFormat::Underline),
        ("S", TextFormat::Strikethrough),
    ] {
        let active = move |e: &Canvas| {
            e.selected_text()
                .is_some_and(|t| t.editor.format_active(format))
        };
        styles = styles.child(
            center()
                .flex_1()
                .h(px(30.))
                .rounded(px(6.))
                .cursor_pointer()
                .bg(app.state.map(move |s| {
                    if s.editor().is_some_and(active) {
                        c.selected
                    } else {
                        c.input
                    }
                }))
                .child(text(label))
                .on_click(move |cx| {
                    app.edit(cx, |e| properties::style(e, format.change(!active(e))))
                }),
        );
    }
    section(app)
        .child(heading("typography"))
        .child(
            row()
                .gap(px(8.))
                .child(number(app, FontSize, "T"))
                .child(number(app, FontWeight, "W")),
        )
        .child(
            row()
                .gap(px(8.))
                .child(number(app, LineHeight, "↕"))
                .child(number(app, LetterSpacing, "↔")),
        )
        .child(styles)
}
fn design(app: App, cx: &mut Context<'_>) -> Div {
    let c = app.colors;
    let selection = app
        .state
        .derived(cx, |s| {
            s.editor().is_some_and(|e| !e.selection_ids().is_empty())
        })
        .expect("selection");
    div()
        .items_stretch()
        .flex_1()
        .min_h(px(0.))
        .child(
            empty(c, "sliders-horizontal", t("inspector-empty"))
                .display(selection.map(|v| show(!v))),
        )
        .child_when(selection, move || {
            component(move |cx| {
                div()
                    .items_stretch()
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .gap(px(8.))
                    .pb(px(8.))
                    .child(title(app, cx))
                    .child(layout(app, cx))
                    .child(appearance(app))
                    .child(
                        typography(app).display(
                            app.state.map(|s| {
                                show(s.editor().is_some_and(|e| e.selected_text.is_some()))
                            }),
                        ),
                    )
                    .child(paints::section(app, cx, false))
                    .child(paints::section(app, cx, true))
            })
        })
}

pub fn sidebar(app: App, cx: &mut Context<'_>) -> Div {
    let c = app.colors;
    let open = cx.signal(true);
    let proto = cx.signal(false);
    let designing = proto.derived(cx, |v| !*v).expect("design");
    ui::floating_layer()
        .child({
            ui::sidebar(app, 288.)
                .display(open.map(|v| ui::show(*v)))
                .right(px(14.))
                .gap(px(10.))
                .child(
                    row()
                        .gap(px(6.))
                        .px(px(4.))
                        .h(px(42.))
                        .flex_shrink(0.)
                        .child(
                            row()
                                .flex_1()
                                .p(px(3.))
                                .gap(px(2.))
                                .bg(alpha(c.workspace, 118))
                                .rounded(px(12.))
                                .child(
                                    segment(cx, c, designing, "", t("design"))
                                        .on_click(move |cx| cx.set(proto, false)),
                                )
                                .child(
                                    segment(cx, c, proto, "", t("prototype"))
                                        .on_click(move |cx| cx.set(proto, true)),
                                ),
                        )
                        .child(
                            button(cx, c, "chevrons-right", 16.)
                                .text_color(c.muted)
                                .on_click(move |cx| cx.set(open, false)),
                        ),
                )
                .child(
                    row()
                        .px(px(8.))
                        .h(px(30.))
                        .flex_shrink(0.)
                        .justify_between()
                        .child(menu_button(
                            app,
                            Menu::Zoom,
                            row()
                                .gap(px(6.))
                                .h(px(28.))
                                .px(px(4.))
                                .child(text(app.state.map(|s| {
                                    SharedString::from(format!(
                                        "{:.0}%",
                                        100. * s.editor().map_or(1., |e| e.view.zoom)
                                    ))
                                })))
                                .child(icon("chevron-down", 12.).text_color(c.muted)),
                        ))
                        .child(
                            row()
                                .gap(px(6.))
                                .cursor_pointer()
                                .h(px(28.))
                                .px(px(8.))
                                .rounded(px(8.))
                                .bg(c.input)
                                .text_color(c.accent)
                                .opacity(app.state.map(|s| {
                                    if s.editor().is_some_and(|e| !e.boards.is_empty()) {
                                        1.
                                    } else {
                                        0.4
                                    }
                                }))
                                .child(icon("play", 14.))
                                .child(text(t("present")).text_size(px(11.)))
                                .on_click(move |cx| crate::present::start(app, cx)),
                        ),
                )
                .child_match(proto, move |&prototype| {
                    Some(component(move |cx| {
                        if prototype {
                            prototype::view(app, cx)
                        } else {
                            design(app, cx)
                        }
                    }))
                })
        })
        .child(
            button(cx, c, "chevrons-left", 16.)
                .absolute()
                .display(open.map(|v| ui::show(!*v)))
                .top(px(14.))
                .right(px(14.))
                .size(px(38.))
                .rounded(px(16.))
                .bg(c.panel)
                .on_click(move |cx| cx.set(open, true)),
        )
}
