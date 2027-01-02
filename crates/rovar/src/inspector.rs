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
pub(crate) mod zoom;
pub use batch::Batch;
pub use composition::{Composition, boolean_button, boolean_menu};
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
    ui::{self, Menu, alpha, button, center, empty, icon, icons, menu_button, row, show},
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
        .rounded(px(13.))
        .bg(alpha(c.text, 6))
        .border(px(1.))
        .border_color(alpha(c.text, 12))
}
fn heading(label: &'static str) -> Div {
    row()
        .h(px(16.))
        .gap(px(8.))
        .font_weight(600)
        .child(text(t(label)))
}

fn title(app: App, cx: &mut Context<'_>, count: solor::Signal<usize>) -> Div {
    let c = app.colors;
    let selection = app
        .state
        .derived(cx, |s| {
            let Some(e) = s.editor() else {
                return (icons::LAYERS, "", false);
            };
            let Some(id) = selected(e) else {
                return (icons::LAYERS, t("multi-selection"), false);
            };
            if !e.multi_selection.is_empty() {
                let label = match e.hierarchy.groups.get(&id).and_then(|g| g.boolean) {
                    Some(op) => t(op.key()),
                    None if e.selected_mask().is_some() => t("mask-group"),
                    None => t("group-selection"),
                };
                return (icons::LAYERS, label, false);
            }
            let kind = if let Some(shape) = e.selected_shape() {
                if shape.kind == ShapeKind::Bezier {
                    t("path")
                } else {
                    canvas::shape_label(shape.kind)
                }
            } else if e.selected_text.is_some() {
                t("text")
            } else {
                t("artboard")
            };
            (layers::symbol(e, id), kind, e.board_by_id(id).is_some())
        })
        .expect("object header");
    let hover = cx.signal(false);
    row()
        .h(px(52.))
        .px(px(8.))
        .gap(px(8.))
        .flex_shrink(0.)
        .child(
            center()
                .size(px(30.))
                .bg(alpha(c.accent, 20))
                .rounded(px(10.))
                .text_color(c.accent)
                .child(icon(selection.map(|s| s.0.name()), 15.)),
        )
        .child(
            text(selection.map(|s| SharedString::from(s.1)))
                .display(selection.map(|s| show(!s.2)))
                .text_size(px(13.))
                .font_weight(600)
                .flex_1()
                .truncate(),
        )
        .child(
            row()
                .flex_1()
                .display(selection.map(|s| show(s.2)))
                .child(menu_button(
                    app,
                    Menu::FramePresets,
                    row()
                        .h(px(30.))
                        .rounded(px(6.))
                        .px(px(6.))
                        .gap(px(8.))
                        .on_hover(move |v, cx| cx.set(hover, v))
                        .bg(hover.map(move |&over| if over { c.border } else { solor::rgba(0) }))
                        .child(text(t("artboard")).text_size(px(13.)).font_weight(600))
                        .child(icon(icons::CHEVRON_DOWN, 12.).text_color(c.muted)),
                )),
        )
        .child(
            text(count.map(|n| SharedString::from(n.to_string())))
                .display(count.map(|&n| show(n > 1)))
                .text_size(px(10.))
                .text_color(c.muted),
        )
        .child(ui::hint(
            t("component-create"),
            button(cx, c, icons::COMPONENT, 16.)
                .display(app.assets.can_create.map(|v| show(*v)))
                .on_click(move |cx| crate::assets::create(app, cx)),
        ))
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

pub(crate) const ALIGNMENTS: [(&str, solor::EmbeddedSvg); 8] = [
    ("align-left", icons::ALIGN_START_VERTICAL),
    ("align-center-x", icons::ALIGN_CENTER_VERTICAL),
    ("align-right", icons::ALIGN_END_VERTICAL),
    ("align-top", icons::ALIGN_START_HORIZONTAL),
    ("align-center-y", icons::ALIGN_CENTER_HORIZONTAL),
    ("align-bottom", icons::ALIGN_END_HORIZONTAL),
    ("distribute-x", icons::COLUMNS_3),
    ("distribute-y", icons::ROWS_3),
];

fn alignments(app: App, cx: &mut Context<'_>) -> Div {
    let c = app.colors;
    let mut align = row().justify_between().flex_shrink(0.);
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
    align
}

fn size_fields(app: App, cx: &mut Context<'_>) -> Div {
    let c = app.colors;
    let locked = app
        .state
        .derived(cx, |s| {
            s.editor()
                .and_then(|e| e.layer_info(selected(e)?))
                .is_some_and(|(l, _)| l.aspect_locked)
        })
        .expect("aspect lock");
    let hover = cx.signal(false);
    row()
        .gap(px(8.))
        .child(layout::dimension(app, cx, 0))
        .child(layout::dimension(app, cx, 1))
        .child(ui::hint(
            locked.map(|&locked| {
                SharedString::from(t(if locked {
                    "unlock-aspect"
                } else {
                    "lock-aspect"
                }))
            }),
            center()
                .w(px(26.))
                .h(px(30.))
                .rounded(px(5.))
                .cursor_pointer()
                .on_hover(move |over, cx| cx.set(hover, over))
                .bg(locked.map(move |&on| alpha(c.accent, if on { 40 } else { 0 })))
                .bind_style(hover, false, move |&over, style| {
                    style.when(over, |s| s.bg(alpha(c.accent, 51)))
                })
                .child(icon(
                    locked.map(|&on| if on { icons::LINK } else { icons::UNLINK }.name()),
                    14.,
                ))
                .on_click(move |cx| {
                    app.edit(cx, |e| {
                        if let Some(id) = selected(e) {
                            layer(e, id, |l| l.aspect_locked = !l.aspect_locked);
                        }
                    })
                }),
        ))
}

fn layout(app: App, cx: &mut Context<'_>) -> Div {
    let c = app.colors;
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
        .child(alignments(app, cx))
        .child_match(line, move |&yes| {
            Some(if yes {
                let caption = |key| text(t(key)).text_size(px(11.)).text_color(c.muted);
                div()
                    .items_stretch()
                    .gap(px(8.))
                    .child(caption("start-point"))
                    .child(field::pair(app, StartX, StartY, ["X", "Y"]))
                    .child(caption("end-point"))
                    .child(field::pair(app, EndX, EndY, ["X", "Y"]))
            } else {
                field::pair(app, X, Y, ["X", "Y"])
            })
        })
        .child(size_fields(app, cx).display(line.map(|&line| show(!line))))
        .child(
            row()
                .w(solor::percent(50.))
                .display(app.state.map(|s| {
                    show(
                        s.editor().is_some_and(|e| {
                            e.selected_shape.is_some() || e.selected_text.is_some()
                        }),
                    )
                }))
                .child(number(app, Rotation, t("rotation"))),
        )
        .child(layout::position(app, cx))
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
                    for (value, glyph) in [(false, icons::LINK), (true, icons::SCAN)] {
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
        .gap(px(10.))
        .child(heading("appearance"))
        .child(
            row()
                .gap(px(8.))
                .child(div().flex_1().min_w(px(0.)).child(blend))
                .child(
                    row()
                        .w(px(78.))
                        .flex_shrink(0.)
                        .child_match(batch, move |&multiple| {
                            let field = if multiple {
                                Field::batch(LayerOpacity)
                            } else {
                                LayerOpacity.into()
                            };
                            Some(number(app, field, "%"))
                        }),
                ),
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
                        icons::LINK.name()
                    } else {
                        icons::UNLINK.name()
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
    let selection = app
        .state
        .derived(cx, |s| {
            let e = s.editor()?;
            let grouped = !e.multi_selection.is_empty();
            if !grouped {
                e.single_selection()?;
            }
            Some((s.tab()?.token, grouped))
        })
        .expect("selection");
    div()
        .items_stretch()
        .flex_1()
        .min_h(px(0.))
        .child_match(selection, move |&grouped| {
            Some(component(move |cx| match grouped {
                Some((_, grouped)) => properties(app, cx, grouped),
                None => empty(app.colors, icons::SLIDERS_HORIZONTAL, t("inspector-empty")),
            }))
        })
}

fn properties(app: App, cx: &mut Context<'_>, grouped: bool) -> Div {
    let c = app.colors;
    let (scroll, metrics) = solor::ScrollHandle::with_metrics_signal(cx);
    if let Some(tab) = cx.read(app.state).expect("workspace").tab() {
        let cache = tab.panel_cache.clone();
        scroll
            .scroll_to_offset(cache.inspector_offset.get())
            .expect("inspector offset");
        cx.subscribe(metrics, move |metrics| {
            if let Some(metrics) = metrics {
                cache.inspector_offset.set(metrics.offset);
            }
        })
        .expect("inspector scroll position");
    }
    let text_layer = app
        .state
        .derived(cx, |s| {
            s.editor().is_some_and(|e| e.selected_text.is_some())
        })
        .expect("text selection");
    let count = app
        .state
        .derived(cx, |s| s.editor().map_or(0, |e| e.multi_selection.len()))
        .expect("selection count");
    let batch = app
        .batch
        .derived(cx, Option::is_some)
        .expect("batch controls");
    let properties = div()
        .items_stretch()
        .flex_1()
        .min_h(px(0.))
        .overflow_y_scroll()
        .track_scroll(&scroll)
        .gap(px(8.))
        .pb(px(8.));
    let properties = if grouped {
        properties
            .child(batch::actions(app, cx, count))
            .child(layout::controls(app, cx))
            .child(variants::controls(app, cx))
            .child(composition::controls(app, cx))
            .child(alignments(app, cx).px(px(6.)))
            .child_match(batch, move |&enabled| {
                Some(component(move |cx| batch::dimensions(app, cx, enabled)))
            })
    } else {
        properties
            .pt(text_layer.map(|&is_text| px(if is_text { 4. } else { 0. })))
            .child(
                field::frame(app, cx)
                    .display(text_layer.map(|&is_text| show(!is_text)))
                    .flex_shrink(0.)
                    .mx(px(12.))
                    .mt(px(2.))
                    .mb(px(6.))
                    .px(px(8.))
                    .gap(px(10.))
                    .child(icon(icons::PENCIL, 14.).text_color(c.muted))
                    .child(field::string(app, Name)),
            )
            .child(layout(app, cx))
            .child(variants::controls(app, cx))
            .child(nodes(app, cx))
    };
    let properties = properties
        .child(appearance(app, cx))
        .when(!grouped, |panel| {
            panel
                .child_when_some(app.state.map(media::selected_asset), move |(id, file)| {
                    let (id, file) = (*id, file.clone());
                    component(move |cx| media::source(app, cx, id, &file))
                })
                .child(typography::view(app, cx).display(text_layer.map(|&is_text| show(is_text))))
        })
        .child(paints::section(app, cx, false))
        .child_match(batch, move |&enabled| enabled.then(|| batch::color(app)))
        .when(!grouped, |panel| panel.child(paints::highlight(app, cx)))
        .child(paints::section(app, cx, true))
        .when(!grouped, |panel| panel.child(layout::controls(app, cx)))
        .child(effects::controls(app, cx))
        .child(export::controls(app, cx, scroll));
    div()
        .items_stretch()
        .flex_1()
        .min_h(px(0.))
        .child(title(app, cx, count))
        .child(properties)
}

pub fn sidebar(app: App, cx: &mut Context<'_>) -> Div {
    use rovar_core::panels::Side;

    let c = app.colors;
    let proto = app.prototype.enabled;
    let designing = proto.derived(cx, |v| !*v).expect("design");
    let presentable = app
        .state
        .derived(cx, |s| {
            s.editor()
                .is_some_and(|e| e.boards.iter().any(|b| !b.layer.hidden))
        })
        .expect("visible frame");
    let present_hover = cx.signal(false);
    let mode_tab = |cx: &mut Context<'_>, is_proto| {
        let active = if is_proto { proto } else { designing };
        let label = t(if is_proto { "prototype" } else { "design" });
        ui::segment(cx, c, active, None, label)
            .when(app.home.mobile(), |b| b.h(px(40.)))
            .bind_style(proto, true, move |&on, style| {
                style.when(on, |s| {
                    s.h(px(38.))
                        .rounded(px(0.))
                        .bg(solor::rgba(0))
                        .border(px(0.))
                        .when(is_proto, |s| s.border_b(px(2.)).border_color(c.accent))
                })
            })
            .on_click(move |cx| {
                if is_proto {
                    canvas::choose(app, cx, rovar_core::tools::Tool::Move)?;
                } else {
                    cx.focus(app.focus)?;
                }
                app.update_panels(cx, |s| s.prototype = is_proto)
            })
    };
    ui::floating_layer()
        .child({
            ui::panels::sidebar(app, cx, Side::Right)
                .pt(px(0.))
                .child(
                    row()
                        .gap(px(6.))
                        .mx(proto.map(|&on| px(if on { 8. } else { 0. })))
                        .px(proto.map(|&on| px(if on { 0. } else { 4. })))
                        .h(proto.map(|&on| px(if on { 52. } else { 60. })))
                        .flex_shrink(0.)
                        .border_b(px(1.))
                        .border_color(
                            proto.map(move |on| if *on { c.border } else { solor::rgba(0) }),
                        )
                        .child(
                            row()
                                .flex_1()
                                .p(proto.map(|&on| px(if on { 0. } else { 3. })))
                                .gap(px(2.))
                                .bg(proto.map(move |on| {
                                    if *on {
                                        solor::rgba(0)
                                    } else {
                                        alpha(c.workspace, 128)
                                    }
                                }))
                                .rounded(px(12.))
                                .child(mode_tab(cx, false))
                                .child(mode_tab(cx, true)),
                        )
                        .child(ui::hint(
                            t("collapse-properties"),
                            button(cx, c, icons::CHEVRONS_RIGHT, 16.)
                                .size(px(if app.home.mobile() { 42. } else { 28. }))
                                .text_color(c.muted)
                                .on_click(move |cx| app.toggle_panel(Side::Right, cx)),
                        )),
                )
                .child(
                    row()
                        .px(px(8.))
                        .mt(proto.map(|&on| px(if on { 12. } else { 0. })))
                        .mb(proto.map(|&on| px(if on { 0. } else { 6. })))
                        .h(px(if app.home.mobile() { 42. } else { 28. }))
                        .flex_shrink(0.)
                        .justify_between()
                        .child(zoom::trigger(app, cx))
                        .child(
                            row()
                                .gap(px(6.))
                                .cursor_pointer()
                                .disabled(presentable.map(|&ready| !ready))
                                .h(px(if app.home.mobile() { 40. } else { 28. }))
                                .px(px(8.))
                                .rounded(px(8.))
                                .on_hover(move |over, cx| cx.set(present_hover, over))
                                .bg(present_hover
                                    .map(move |&over| alpha(c.accent, if over { 38 } else { 20 })))
                                .text_color(c.accent)
                                .opacity(presentable.map(|&ready| if ready { 1. } else { 0.4 }))
                                .child(icon(icons::PLAY, 13.))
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
        .child(zoom::floating(app, cx, presentable))
        .child(ui::panels::expand(app, cx, Side::Right))
}
