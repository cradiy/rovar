mod numbers;
pub(super) use numbers::Value;

use super::{
    App, Canvas, Menu, button, canvas::Edit, center, field, heading, icon, icons, menu_button, row,
    section, show, ui,
};
use rovar_core::{
    auto_layout::{Align, Axis, Constraint, Container, Mode},
    geometry::MAX_SIZE,
    property::Property,
};
use rovar_i18n::t;
use solor::{Context, Div, SharedString, Signal, Styled, component, div, px, text};
use solor_widgets::SelectOption;

fn container(e: &Canvas) -> Option<&Container> {
    e.hierarchy.layouts.get(&e.layout_target()?)
}

pub(super) fn dimension(app: App, cx: &mut Context<'_>, axis: usize) -> Div {
    let c = app.colors;
    let mode = app
        .state
        .derived(cx, move |s| {
            let e = s.editor()?;
            let id = e.layout_target()?;
            (e.hierarchy.layouts.contains_key(&id)
                || e.is_auto_layout_child(id)
                || e.selected_text == Some(id))
            .then(|| e.sizing(id).mode(axis))
        })
        .expect("dimension sizing");
    let (property, label) = [(Property::Width, "W"), (Property::Height, "H")][axis];
    field::frame(app, cx)
        .flex_1()
        .child(field::inline_number(app, property, label))
        .child(menu_button(
            app,
            Menu::Sizing(axis),
            button(cx, c, icons::CHEVRON_DOWN, 12.)
                .w(px(22.))
                .display(mode.map(|m| show(m.is_some())))
                .text_color(mode.map(move |v| {
                    if *v == Some(Mode::Fixed) {
                        c.muted
                    } else {
                        c.accent
                    }
                })),
        ))
}

pub(super) fn position(app: App, cx: &mut Context<'_>) -> Div {
    let state = app
        .state
        .derived(cx, |s| {
            let e = s.editor()?;
            let id = e.layout_target()?;
            e.is_auto_layout_child(id).then(|| e.sizing(id).absolute)
        })
        .expect("layout position");
    let active = state
        .derived(cx, |v| v.unwrap_or(false))
        .expect("absolute positioning");
    field::toggle(app, t("layout-absolute"), active, move |_, cx| {
        app.edit(cx, |e| {
            if let Some(id) = e.layout_target() {
                e.toggle_layout_absolute(id);
            }
        })
    })
    .display(state.map(|v| show(v.is_some())))
}

fn toggle(app: App, enabled: bool) -> Div {
    row()
        .h(px(24.))
        .gap(px(6.))
        .cursor_pointer()
        .text_size(px(11.))
        .text_color(app.colors.muted)
        .child(icon(if enabled { icons::MINUS } else { icons::PLUS }, 13.))
        .child(text(t(if enabled {
            "layout-disable"
        } else {
            "layout-enable"
        })))
        .on_click(move |cx| Edit::AutoLayout.run(app, cx))
}

fn directions(app: App, cx: &mut Context<'_>, axis: Signal<Axis>) -> Div {
    let mut buttons = row().gap(px(6.));
    for (value, glyph, key) in [
        (Axis::Horizontal, icons::ARROW_RIGHT, "layout-horizontal"),
        (Axis::Vertical, icons::ARROW_DOWN, "layout-vertical"),
        (Axis::Grid, icons::GRID_2X2, "layout-grid"),
    ] {
        let active = axis
            .derived(cx, move |a| *a == value)
            .expect("layout direction");
        buttons = buttons.child(
            ui::segment(cx, app.colors, active, Some(glyph), t(key))
                .rounded(px(6.))
                .h(px(28.))
                .gap(px(4.))
                .text_size(px(11.))
                .on_click(move |cx| app.edit(cx, |e| e.edit_layout(|l| l.axis = value))),
        );
    }
    buttons
}

fn alignment(app: App, cx: &mut Context<'_>, axis: Signal<Axis>, cross: bool) -> Div {
    let label = axis.map(move |a| {
        SharedString::from(t(match (*a == Axis::Grid, cross) {
            (true, false) => "layout-align-horizontal",
            (true, true) => "layout-align-vertical",
            (false, false) => "layout-main",
            (false, true) => "layout-cross",
        }))
    });
    let mut controls = row()
        .gap(px(6.))
        .child(text(label).flex_1().truncate().text_color(app.colors.muted));
    for (index, align) in [Align::Start, Align::Center, Align::End]
        .into_iter()
        .enumerate()
    {
        let glyph = axis
            .derived(cx, move |axis| {
                let direction = usize::from((*axis == Axis::Vertical) != cross);
                super::ALIGNMENTS[3 * direction + index].1.name()
            })
            .expect("alignment axis");
        let c = app.colors;
        let selected = app
            .state
            .derived(cx, move |s| {
                s.editor()
                    .and_then(container)
                    .is_some_and(|l| (if cross { l.cross } else { l.main }) == align)
            })
            .expect("layout alignment");
        controls = controls.child(
            center()
                .size(px(26.))
                .rounded(px(5.))
                .cursor_pointer()
                .bg(selected.map(move |&active| if active { c.selected } else { c.input }))
                .text_color(selected.map(move |&active| if active { c.accent } else { c.muted }))
                .child(icon(glyph, 14.))
                .on_click(move |cx| {
                    app.edit(cx, |e| {
                        e.edit_layout(|l| {
                            if cross {
                                l.cross = align
                            } else {
                                l.main = align
                            }
                        })
                    })
                }),
        );
    }
    controls
}

fn grid(app: App, cx: &mut Context<'_>) -> Div {
    let c = app.colors;
    let fixed = app
        .state
        .derived(cx, |s| {
            s.editor()
                .and_then(container)
                .is_some_and(|l| l.column_width.is_some())
        })
        .expect("fixed grid columns");
    let mut widths = row()
        .gap(px(6.))
        .child(text(t("layout-column-width")).flex_1().text_color(c.muted));
    for (value, key) in [(false, "layout-equal-columns"), (true, "layout-fixed")] {
        let active = fixed
            .derived(cx, move |&v| v == value)
            .expect("column mode");
        widths = widths.child(
            ui::segment(cx, c, active, None, t(key))
                .flex_grow(0.)
                .flex_basis(px(50.))
                .h(px(26.))
                .rounded(px(5.))
                .on_click(move |cx| {
                    app.edit(cx, |e| {
                        let Some(bounds) = e.layout_target().and_then(|id| e.world_rect(id)) else {
                            return;
                        };
                        e.edit_layout(|l| {
                            if l.column_width.is_some() == value {
                                return;
                            }
                            l.column_width = value.then(|| {
                                let available = bounds.width
                                    - l.padding[1]
                                    - l.padding[3]
                                    - l.gap * f32::from(l.columns - 1);
                                (available / f32::from(l.columns)).clamp(1., MAX_SIZE)
                            });
                        });
                    })
                }),
        );
    }
    let guides = app
        .state
        .derived(cx, |s| s.grid_guides)
        .expect("grid guides");
    let glyph = guides
        .derived(cx, |&on| icons::visibility(on))
        .expect("guide icon");
    div()
        .items_stretch()
        .gap(px(6.))
        .child(Value::Columns.row(app))
        .child(widths)
        .child(
            Value::ColumnWidth
                .row(app)
                .display(fixed.map(|&on| show(on))),
        )
        .child(
            row()
                .h(px(26.))
                .gap(px(6.))
                .cursor_pointer()
                .text_color(guides.map(move |&on| if on { c.accent } else { c.muted }))
                .child(icon(glyph, 14.))
                .child(text(t("layout-grid-guides")))
                .on_click(move |cx| {
                    cx.update_in_place(app.state, |s| s.grid_guides = !s.grid_guides)
                }),
        )
}

fn panel(app: App, cx: &mut Context<'_>) -> Div {
    let axis = app
        .state
        .derived(cx, |s| {
            s.editor()
                .and_then(container)
                .map(|l| l.axis)
                .unwrap_or_default()
        })
        .expect("flow direction");
    let wrap = app
        .state
        .derived(cx, |s| {
            s.editor().and_then(container).is_some_and(|l| l.wrap)
        })
        .expect("wrap lines");
    let c = app.colors;
    let glyph = wrap
        .derived(cx, |&v| if v { icons::CHECK } else { icons::PLUS }.name())
        .expect("wrap icon");
    let body = section(app)
        .child(heading("auto-layout"))
        .child(toggle(app, true))
        .child(directions(app, cx, axis))
        .child(grid(app, cx).display(axis.map(|a| show(*a == Axis::Grid))))
        .child(
            row()
                .justify_between()
                .h(px(28.))
                .px(px(8.))
                .rounded(px(6.))
                .cursor_pointer()
                .display(axis.map(|a| show(*a != Axis::Grid)))
                .bg(wrap.map(move |&on| if on { c.selected } else { c.input }))
                .text_color(wrap.map(move |&on| if on { c.accent } else { c.text }))
                .child(text(t("layout-wrap")))
                .child(icon(glyph, 14.))
                .on_click(move |cx| app.edit(cx, |e| e.edit_layout(|l| l.wrap = !l.wrap))),
        )
        .child(alignment(app, cx, axis, false))
        .child(alignment(app, cx, axis, true));
    let mut spacing = div()
        .items_stretch()
        .gap(px(6.))
        .child(Value::Gap.row(app))
        .child(Value::LineGap.row(app).display(app.state.map(|s| {
            show(
                s.editor()
                    .and_then(container)
                    .is_some_and(|l| l.wrap || l.axis == Axis::Grid),
            )
        })));
    for index in 0..4 {
        spacing = spacing.child(Value::Padding(index).row(app));
    }
    body.child(spacing)
}

fn constraints(app: App) -> Div {
    let mut body = section(app).child(heading("layout-constraints"));
    for axis in 0..2 {
        let labels = [
            (
                Constraint::Start,
                ["constraint-left", "constraint-top"][axis],
            ),
            (
                Constraint::End,
                ["constraint-right", "constraint-bottom"][axis],
            ),
            (Constraint::Center, "constraint-center"),
            (
                Constraint::Stretch,
                ["constraint-left-right", "constraint-top-bottom"][axis],
            ),
            (Constraint::Scale, "constraint-scale"),
        ];
        let current = app.state.map(move |s| {
            let e = s.editor()?;
            let mode = e.sizing(e.layout_target()?).constraint(axis);
            labels
                .into_iter()
                .find(|(v, _)| *v == mode)
                .map(|(_, key)| SharedString::from(key))
        });
        let label = t(["layout-horizontal", "layout-vertical"][axis]);
        let select = field::select(
            app,
            current,
            labels.map(|(_, key)| SelectOption::new(key, t(key))),
        )
        .accessible_label(label)
        .on_change(move |key, cx| {
            app.edit(cx, |e| {
                if let Some(id) = e.layout_target()
                    && let Some((mode, _)) = labels.into_iter().find(|(_, k)| *k == key.as_str())
                {
                    e.choose_constraint(id, axis, mode);
                }
            })
        });
        body = body.child(
            row()
                .justify_between()
                .child(text(label).text_color(app.colors.muted))
                .child(div().w(px(136.)).child(select)),
        );
    }
    body
}

pub(super) fn controls(app: App, cx: &mut Context<'_>) -> Div {
    let active = app
        .state
        .derived(cx, |s| s.editor().is_some_and(Canvas::has_auto_layout))
        .expect("auto layout selection");
    div()
        .items_stretch()
        .gap(px(8.))
        .flex_shrink(0.)
        .child(toggle(app, false).mx(px(6.)).display(app.state.map(|s| {
            show(
                s.editor()
                    .is_some_and(|e| !e.has_auto_layout() && e.can_auto_layout()),
            )
        })))
        .child_when(active, move || component(move |cx| panel(app, cx)))
        .child(
            section(app)
                .display(
                    app.state
                        .map(|s| show(s.editor().and_then(Canvas::grid_item_target).is_some())),
                )
                .child(heading("layout-grid-cell"))
                .child(Value::Span(0).row(app))
                .child(Value::Span(1).row(app)),
        )
        .child(constraints(app).display(app.state.map(|s| {
            show(
                s.editor()
                    .and_then(|e| e.constraint_geometry(e.layout_target()?))
                    .is_some(),
            )
        })))
        .child(numbers::limits(app, cx))
}
