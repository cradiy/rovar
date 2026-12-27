mod composition;
mod field;
mod paint;
mod paints;
mod picker;
mod properties;
mod prototype;
mod styles;
pub(crate) mod typography;
pub use composition::{Composition, boolean_button};
pub use field::Scrub;
pub use picker::PaintEditor;

use crate::{
    app::App,
    canvas,
    document::Canvas,
    layers,
    ui::{self, Menu, alpha, button, center, empty, icon, menu_button, row, segment, show},
};
use field::number;
pub(crate) use properties::Field;
use properties::{layer, selected};
use rovar_core::{
    arrangement::{Arrangement, LayoutAction},
    blend::Mode,
    property::Property::*,
    shape::ShapeKind,
};
use rovar_i18n::{count, t};
use solor::{Context, Div, SharedString, Styled, component, div, px, text};
use solor_widgets::SelectOption;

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
            } else if e.selected_boolean().is_some() {
                t("boolean-operations")
            } else if e.selected_mask().is_some() {
                t("mask-group")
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
            field::frame(app, cx)
                .px(px(8.))
                .gap(px(10.))
                .display(selection.map(|s| show(s.2)))
                .child(icon("pencil", 14.).text_color(c.muted))
                .child(field::string(app, Name)),
        )
}

pub(crate) fn arrangement(e: &Canvas) -> Arrangement {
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

pub(crate) fn arrange(e: &mut Canvas, action: LayoutAction) {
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

pub(crate) const ALIGNMENTS: [(&str, &str); 8] = [
    ("align-left", "align-start-vertical"),
    ("align-center-x", "align-center-vertical"),
    ("align-right", "align-end-vertical"),
    ("align-top", "align-start-horizontal"),
    ("align-center-y", "align-center-horizontal"),
    ("align-bottom", "align-end-horizontal"),
    ("distribute-x", "columns-3"),
    ("distribute-y", "rows-3"),
];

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
    for (i, (_, name)) in ALIGNMENTS.into_iter().enumerate() {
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
            s.editor()
                .is_some_and(|e| e.multi_selection.is_empty() || e.selected_boolean().is_some())
        })
        .expect("editable layout");
    section(app).child(heading("layout")).child(align).child(
        div()
            .items_stretch()
            .gap(px(8.))
            .display(geometry.map(|v| show(*v)))
            .child(field::pair(app, X, Y, ["X", "Y"]))
            .child(
                row()
                    .display(
                        app.state
                            .map(|s| show(!s.editor().is_some_and(Canvas::boolean_result_empty))),
                    )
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
                    .child(number(app, Rotation, t("rotation"))),
            ),
    )
}

fn corners(app: App, cx: &mut Context<'_>) -> Div {
    use rovar_core::property::Corner::*;
    let c = app.colors;
    let independent = app
        .state
        .derived(cx, |s| {
            s.editor()?
                .selected_shape()
                .filter(|s| s.kind.supports_corners())
                .map(|s| s.independent_corners)
        })
        .expect("corner controls");
    let full = app
        .state
        .derived(cx, |s| {
            s.editor()
                .and_then(|e| e.selected_shape())
                .is_some_and(|s| {
                    let limit = s.rect.width.min(s.rect.height) / 2.;
                    s.displayed_radii().iter().all(|&r| r == limit)
                })
        })
        .expect("full corners");
    div()
        .items_stretch()
        .display(independent.map(|v| show(v.is_some())))
        .child_match(independent, move |&state| {
            state.map(|split| {
                component(move |cx| {
                    let mut options = row()
                        .p(px(3.))
                        .gap(px(2.))
                        .bg(c.workspace)
                        .rounded(px(6.))
                        .flex_shrink(0.);
                    for (value, glyph) in [(false, "link"), (true, "scan")] {
                        options = options.child(
                            field::choice(app, cx, glyph, split == value)
                                .size(px(26.))
                                .rounded(px(4.))
                                .on_click(move |cx| {
                                    app.edit(cx, |e| {
                                        e.edit_shape(|s| s.set_independent_corners(value));
                                    })
                                }),
                        );
                    }
                    let radius = if split {
                        row().pl(px(10.)).flex_1().child(
                            text(t("corner-radius"))
                                .text_color(c.muted)
                                .text_size(px(11.)),
                        )
                    } else {
                        field::inline_number(app, Radius, t("corner-radius"))
                    };
                    let max = center()
                        .h(px(22.))
                        .px(px(6.))
                        .rounded(px(4.))
                        .flex_shrink(0.)
                        .cursor_pointer()
                        .text_size(px(10.))
                        .font_weight(500)
                        .text_color(full.map(move |&v| if v { c.accent } else { c.muted }))
                        .bg(full.map(move |&v| alpha(c.accent, if v { 24 } else { 0 })))
                        .child(text(t("corners-full")))
                        .on_click(move |cx| {
                            if *cx.read(full)? {
                                return Ok(());
                            }
                            app.edit(cx, |e| {
                                e.edit_shape(|s| {
                                    let radius = s.rect.width.min(s.rect.height) / 2.;
                                    if s.independent_corners {
                                        s.corners = Some([radius; 4])
                                    } else {
                                        s.radius = radius
                                    }
                                });
                            })
                        });
                    div()
                        .items_stretch()
                        .gap(px(8.))
                        .child(
                            row()
                                .gap(px(6.))
                                .child(
                                    field::frame(app, cx)
                                        .flex_1()
                                        .pr(px(3.))
                                        .child(radius)
                                        .child(max),
                                )
                                .child(options),
                        )
                        .when(split, |d| {
                            d.child(field::pair(
                                app,
                                Corner(TopLeft),
                                Corner(TopRight),
                                [t("top-left"), t("top-right")],
                            ))
                            .child(field::pair(
                                app,
                                Corner(BottomLeft),
                                Corner(BottomRight),
                                [t("bottom-left"), t("bottom-right")],
                            ))
                        })
                })
            })
        })
}

fn appearance(app: App, cx: &mut Context<'_>) -> Div {
    let current = app.state.map(|s| {
        s.editor().and_then(|e| {
            Some(SharedString::from(
                e.layer_info(selected(e)?)?.0.blend.css(),
            ))
        })
    });
    let blend = field::select(
        app,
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
                .child(div().w(px(158.)).child(blend))
                .child(number(app, LayerOpacity, "%")),
        )
        .child(corners(app, cx))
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
                    .child(composition::controls(app, cx))
                    .child(layout(app, cx))
                    .child(appearance(app, cx))
                    .child(
                        typography::view(app, cx).display(
                            app.state.map(|s| {
                                show(s.editor().is_some_and(|e| e.selected_text.is_some()))
                            }),
                        ),
                    )
                    .child(paints::section(app, cx, false))
                    .child(paints::highlight(app, cx))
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
