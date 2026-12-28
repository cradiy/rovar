mod batch;
mod composition;
mod effects;
pub(crate) mod export;
pub(crate) mod field;
mod layout;
mod media;
mod paint;
mod paints;
mod picker;
mod properties;
mod prototype;
mod styles;
pub(crate) mod typography;
mod variants;
pub use batch::Batch;
pub use composition::{Composition, boolean_button};
pub use field::Scrub;
pub(crate) use field::{canvas_input, decimal, number_input};
pub use picker::PaintEditor;
pub(crate) use prototype::{ActionField, Popup as PrototypePopup, Prototype};
pub(crate) use styles::{StyleEditor, color_assets};

use crate::{
    app::App,
    canvas,
    document::Canvas,
    layers,
    ui::{self, Menu, alpha, button, center, empty, icon, menu_button, row, show},
};
use field::number;
pub(crate) use properties::{Field, Source};
use properties::{layer, selected};
use rovar_core::{arrangement::LayoutAction, blend::Mode, property::Property::*, shape::ShapeKind};
use rovar_i18n::t;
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
                return ("layers", t("multi-selection").to_owned(), false);
            };
            let kind = if let Some(shape) = e.selected_shape() {
                canvas::shape_label(shape.kind)
            } else if e.selected_text.is_some() {
                t("text")
            } else if let Some(op) = e.hierarchy.groups.get(&id).and_then(|g| g.boolean) {
                t(op.key())
            } else if e.selected_mask().is_some() {
                t("mask-group")
            } else if e.hierarchy.groups.contains_key(&id) {
                t("group-selection")
            } else {
                t("artboard")
            };
            (
                layers::symbol(e, id),
                kind.to_string(),
                e.board_by_id(id).is_some(),
            )
        })
        .expect("object header");
    let symbol = selection.derived(cx, |s| s.0).expect("kind");
    let hover = cx.signal(false);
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
                        .display(selection.map(|s| show(!s.2)))
                        .text_size(px(13.))
                        .font_weight(600)
                        .flex_1()
                        .truncate(),
                )
                .child(menu_button(
                    app,
                    Menu::FramePresets,
                    row()
                        .flex_1()
                        .h(px(30.))
                        .rounded(px(6.))
                        .px(px(6.))
                        .gap(px(8.))
                        .display(selection.map(|s| show(s.2)))
                        .on_hover(move |v, cx| cx.set(hover, v))
                        .bg(hover.map(move |&over| if over { c.hover } else { solor::rgba(0) }))
                        .child(text(t("artboard")).text_size(px(13.)).font_weight(600))
                        .child(icon("chevron-down", 12.).text_color(c.muted)),
                ))
                .child(
                    button(cx, c, "component", 16.)
                        .display(app.assets.can_create.map(|v| show(*v)))
                        .on_click(move |cx| crate::assets::create(app, cx)),
                ),
        )
}

pub(crate) fn arrange(e: &mut Canvas, action: LayoutAction) {
    let set = e.layout_selection();
    if !set.supports(action) {
        return;
    }
    let before = e.before_geometry();
    set.apply(action, |id, delta| e.translate_root(id, delta));
    if e.batch_changed(&before, rovar_core::text::TextBuffer::snapshot) {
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
            let items = s.editor().map(Canvas::layout_selection);
            LayoutAction::ALL.map(|a| items.as_ref().is_some_and(|it| it.supports(a)))
        })
        .expect("alignments");
    for (i, (hint, name)) in ALIGNMENTS.into_iter().enumerate() {
        align = align.child(ui::hint(
            t(hint),
            button(cx, c, name, 14.)
                .size(px(28.))
                .opacity(enabled.map(move |v| if v[i] { 1. } else { 0.28 }))
                .on_click(move |cx| app.edit(cx, |e| arrange(e, LayoutAction::ALL[i]))),
        ));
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
            s.editor().is_some_and(|e| {
                e.multi_selection.is_empty()
                    || e.selected_boolean().is_some()
                    || e.has_auto_layout()
            })
        })
        .expect("editable layout");
    let line = app
        .state
        .derived(cx, |s| {
            s.editor()
                .and_then(Canvas::selected_shape)
                .is_some_and(|s| s.kind.is_line())
        })
        .expect("line endpoints");
    section(app)
        .child_match(line, |&yes| {
            Some(heading(if yes { "endpoints" } else { "layout" }))
        })
        .child(align)
        .child(
            div()
                .items_stretch()
                .gap(px(8.))
                .display(geometry.map(|v| show(*v)))
                .child_match(line, move |&yes| {
                    let fields = div().items_stretch().gap(px(8.));
                    Some(if yes {
                        let caption = |key| text(t(key)).text_size(px(11.)).text_color(c.muted);
                        fields
                            .child(caption("start-point"))
                            .child(field::pair(app, StartX, StartY, ["X", "Y"]))
                            .child(caption("end-point"))
                            .child(field::pair(app, EndX, EndY, ["X", "Y"]))
                    } else {
                        fields.child(field::pair(app, X, Y, ["X", "Y"]))
                    })
                })
                .child(
                    row()
                        .display(app.state.map(|s| {
                            show(!s.editor().is_some_and(|e| {
                                e.boolean_result_empty()
                                    || e.selected_shape().is_some_and(|s| s.kind.is_line())
                            }))
                        }))
                        .gap(px(8.))
                        .child(layout::dimension(app, cx, 0))
                        .child(layout::dimension(app, cx, 1))
                        .child(ui::hint(
                            link.map(|icon| {
                                SharedString::from(t(if *icon == "link" {
                                    "unlock-aspect"
                                } else {
                                    "lock-aspect"
                                }))
                            }),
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
                        )),
                )
                .child(layout::position(app, cx))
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
                        options = options.child(ui::hint(
                            t(if value {
                                "corners-independent"
                            } else {
                                "corners-unified"
                            }),
                            field::choice(app, cx, glyph, split == value)
                                .size(px(26.))
                                .rounded(px(4.))
                                .on_click(move |cx| {
                                    app.edit(cx, |e| {
                                        e.edit_shape(|s| s.set_independent_corners(value));
                                    })
                                }),
                        ));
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
                                        .child(ui::hint(t("corners-full-hint"), max)),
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
        s.editor()?
            .selection_blend()
            .map(|mode| SharedString::from(mode.css()))
    });
    let blend = field::select(
        app,
        current,
        Mode::ALL.map(|m| SelectOption::new(m.css(), t(m.key()))),
    )
    .placeholder(t("mixed"))
    .on_change(move |key, cx| {
        app.edit(cx, |e| {
            if let Some(mode) = Mode::ALL.into_iter().find(|m| m.css() == key.as_str()) {
                e.set_selection_blend(mode);
            }
        })
    });
    let batch = app
        .batch
        .derived(cx, Option::is_some)
        .expect("selection opacity");
    section(app)
        .child(heading("appearance"))
        .child(
            row()
                .gap(px(8.))
                .child(div().w(px(158.)).child(blend))
                .child_match(batch, move |&multiple| {
                    Some(number(
                        app,
                        if multiple {
                            Field::batch(LayerOpacity)
                        } else {
                            LayerOpacity.into()
                        },
                        "%",
                    ))
                }),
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

fn nodes(app: App, cx: &mut Context<'_>) -> Div {
    use canvas::vector;
    use rovar_core::drawing::nodes::NodeAction;
    let mut actions = row().gap(px(5.));
    for (action, key, glyph) in vector::ACTIONS {
        let active = app.nodes.map(move |p| {
            p.is_some_and(|v| match action {
                NodeAction::Corner => v.selected && !v.smooth,
                NodeAction::Smooth => v.smooth,
                NodeAction::ToggleClosed => v.closed,
                _ => false,
            })
        });
        let enabled = app.nodes.map(move |p| p.is_some_and(|v| v.enabled(action)));
        let control = if matches!(action, NodeAction::ToggleClosed) {
            field::choice(
                app,
                cx,
                app.nodes.map(|p| {
                    if p.is_some_and(|v| v.closed) {
                        "link"
                    } else {
                        "unlink"
                    }
                }),
                active,
            )
        } else {
            field::choice(app, cx, glyph, active)
        };
        let button = control
            .opacity(enabled.map(|on| if on { 1. } else { 0.35 }))
            .on_click(move |cx| vector::perform(app, cx, action));
        let key = match action {
            NodeAction::Corner => "corner-node-hint",
            NodeAction::Delete => "delete-node-hint",
            _ => key,
        };
        actions = actions.child(ui::hint(
            app.nodes.map(move |&v| vector::label(action, key, v)),
            button,
        ));
    }
    section(app)
        .display(app.nodes.map(|p| show(p.is_some())))
        .child(heading("path-nodes"))
        .child(actions)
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
                let scroll = solor::ScrollHandle::new();
                let batch = app
                    .batch
                    .derived(cx, Option::is_some)
                    .expect("batch controls");
                let properties =
                    div()
                        .items_stretch()
                        .flex_1()
                        .min_h(px(0.))
                        .overflow_y_scroll()
                        .track_scroll(&scroll)
                        .gap(px(8.))
                        .pb(px(8.))
                        .child(
                            div()
                                .px(px(8.))
                                .pb(px(2.))
                                .items_stretch()
                                .flex_shrink(0.)
                                .display(
                                    app.state
                                        .map(|s| show(s.editor().and_then(selected).is_some())),
                                )
                                .child(
                                    field::frame(app, cx)
                                        .px(px(8.))
                                        .gap(px(10.))
                                        .child(icon("pencil", 14.).text_color(c.muted))
                                        .child(field::string(app, Name)),
                                ),
                        )
                        .child(batch::actions(app, cx))
                        .child(composition::controls(app, cx))
                        .child(layout(app, cx))
                        .child_match(batch, move |&enabled| {
                            enabled.then(|| batch::dimensions(app))
                        })
                        .child(variants::controls(app, cx))
                        .child(nodes(app, cx))
                        .child(appearance(app, cx))
                        .child_when_some(app.state.map(media::selected_asset), move |(id, file)| {
                            let (id, file) = (*id, file.clone());
                            component(move |cx| media::source(app, cx, id, &file))
                        })
                        .child(typography::view(app, cx).display(
                            app.state.map(|s| {
                                show(s.editor().is_some_and(|e| e.selected_text.is_some()))
                            }),
                        ))
                        .child(paints::section(app, cx, false))
                        .child_match(batch, move |&enabled| enabled.then(|| batch::color(app)))
                        .child(paints::highlight(app, cx))
                        .child(paints::section(app, cx, true))
                        .child(layout::controls(app, cx))
                        .child(effects::controls(app, cx))
                        .child(export::controls(app, cx, scroll));
                div()
                    .items_stretch()
                    .flex_1()
                    .min_h(px(0.))
                    .gap(px(8.))
                    .child(title(app, cx))
                    .child(properties)
            })
        })
}

pub fn sidebar(app: App, cx: &mut Context<'_>) -> Div {
    let c = app.colors;
    let open = app.assets.inspector;
    let proto = app.prototype.enabled;
    let designing = proto.derived(cx, |v| !*v).expect("design");
    let mode_tab = |cx: &mut Context<'_>, is_proto| {
        let active = if is_proto { proto } else { designing };
        let hover = cx.signal(false);
        let background = cx
            .derived(move |r| {
                Ok(if *r.read(hover)? {
                    c.hover
                } else if !*r.read(proto)? && !is_proto {
                    c.surface
                } else {
                    solor::rgba(0)
                })
            })
            .expect("inspector tab");
        let edge = proto.map(move |on| if *on { px(0.) } else { px(1.) });
        center()
            .flex_1()
            .h(px(32.))
            .cursor_pointer()
            .rounded(proto.map(|on| if *on { px(0.) } else { px(9.) }))
            .border(edge)
            .border_b(proto.map(move |on| if *on { px(2.) } else { px(1.) }))
            .border_color(active.map(move |selected| match (*selected, is_proto) {
                (true, true) => c.accent,
                (true, false) => alpha(c.accent, 54),
                _ => solor::rgba(0),
            }))
            .text_color(active.map(move |on| if *on { c.accent } else { c.muted }))
            .font_weight(500)
            .bg(background)
            .child(text(t(if is_proto { "prototype" } else { "design" })))
            .on_hover(move |v, cx| cx.set(hover, v))
            .on_click(move |cx| cx.set(proto, is_proto))
    };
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
                        .border_b(px(1.))
                        .border_color(
                            proto.map(move |on| if *on { c.border } else { solor::rgba(0) }),
                        )
                        .child(
                            row()
                                .flex_1()
                                .p(px(3.))
                                .gap(px(2.))
                                .bg(proto.map(move |on| {
                                    if *on {
                                        solor::rgba(0)
                                    } else {
                                        alpha(c.workspace, 118)
                                    }
                                }))
                                .rounded(px(12.))
                                .child(mode_tab(cx, false))
                                .child(mode_tab(cx, true)),
                        )
                        .child(ui::hint(
                            t("collapse-properties"),
                            button(cx, c, "chevrons-right", 16.)
                                .text_color(c.muted)
                                .on_click(move |cx| cx.set(open, false)),
                        )),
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
        .child(ui::expand_sidebar(cx, c, open, false))
}
