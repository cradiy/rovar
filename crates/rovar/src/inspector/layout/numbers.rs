use super::*;
use rovar_core::auto_layout::{Limits, MAX_GRID_TRACKS};
use solor::style::PointerEvents;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::inspector) enum Value {
    Gap,
    LineGap,
    Padding(usize),
    Columns,
    ColumnWidth,
    Span(usize),
    Limit(usize, Signal<Option<usize>>),
}

impl Value {
    fn key(self, grid: bool) -> &'static str {
        match self {
            Self::Gap if grid => "layout-column-gap",
            Self::LineGap if grid => "layout-row-gap",
            Self::Gap => "layout-gap",
            Self::LineGap => "layout-line-gap",
            Self::Padding(index) => [
                "layout-padding-top",
                "layout-padding-right",
                "layout-padding-bottom",
                "layout-padding-left",
            ][index],
            Self::Columns => "layout-columns",
            Self::ColumnWidth => "layout-column-width",
            Self::Span(axis) => ["layout-column-span", "layout-row-span"][axis],
            Self::Limit(index, _) => ["layout-minimum", "layout-maximum"][index % 2],
        }
    }

    fn read(self, e: &Canvas) -> Option<f32> {
        Some(match self {
            Self::Gap => container(e)?.gap,
            Self::LineGap => container(e)?.line_gap,
            Self::Padding(i) => container(e)?.padding[i],
            Self::Columns => container(e)?.columns.into(),
            Self::ColumnWidth => container(e)?.column_width?,
            Self::Span(axis) => {
                let sizing = e.sizing(e.grid_item_target()?);
                [sizing.column_span, sizing.row_span][axis].into()
            }
            Self::Limit(index, _) => {
                let id = e.size_limit_target()?;
                let rect = e.world_rect(id)?;
                limit(e, index).unwrap_or([rect.width, rect.height][index / 2])
            }
        })
    }

    fn write(self, e: &mut Canvas, value: f32) {
        match self {
            Self::Gap => e.edit_layout(|l| l.gap = value),
            Self::LineGap => e.edit_layout(|l| l.line_gap = value),
            Self::Padding(i) => e.edit_layout(|l| l.padding[i] = value),
            Self::Columns => e.edit_layout(|l| l.columns = value.round() as u16),
            Self::ColumnWidth => e.edit_layout(|l| l.column_width = Some(value)),
            Self::Span(axis) => e.set_grid_span(axis, value.round() as u16),
            Self::Limit(index, _) => {
                // Reflow may already have clamped the object. Moving back must
                // constrain its starting dimensions, not the previous preview.
                if e.history.borrow().is_previewing() && e.history.borrow().can_merge(None) {
                    super::super::properties::finish(e, false);
                    e.history.borrow_mut().begin_preview();
                }
                set_limit(e, index, Some(value));
            }
        }
    }

    pub(in crate::inspector) fn accepts(
        self,
        app: App,
        value: f32,
        cx: &mut Context<'_>,
    ) -> anyhow::Result<bool> {
        let Self::Limit(index, invalid) = self else {
            return Ok(true);
        };
        let valid = cx
            .read(app.state)?
            .editor()
            .and_then(|e| proposed(e, index, Some(value)))
            .is_some_and(|(_, limits)| limits.validate().is_ok());
        cx.set(invalid, (!valid).then_some(index))?;
        Ok(valid)
    }

    pub(in crate::inspector) fn unset(self, e: &Canvas) -> bool {
        matches!(self,Self::Limit(index,_) if limit(e,index).is_none() && e.size_limit_target().is_some())
    }

    pub(super) fn row(self, app: App) -> Div {
        let label = app.state.map(move |s| {
            let grid = s
                .editor()
                .and_then(container)
                .is_some_and(|l| l.axis == Axis::Grid);
            SharedString::from(t(self.key(grid)))
        });
        let (min, max, sensitivity) = match self {
            Self::Columns | Self::Span(_) => (1., f32::from(MAX_GRID_TRACKS), 8.),
            Self::ColumnWidth => (1., MAX_SIZE, 1.),
            _ => (0., MAX_SIZE, 1.),
        };
        field::labeled_number(app, label.clone(), min, max, move |input| {
            let input = input.accessible_label(label).scrub_sensitivity(sensitivity);
            let input = if sensitivity == 8. {
                input.precision(0)
            } else {
                input
            };
            field::bind_number(
                app,
                field::Target::Layout(self),
                None,
                input,
                move |e| self.read(e),
                move |e, v| self.write(e, v),
            )
        })
    }
}

fn limit(e: &Canvas, index: usize) -> Option<f32> {
    let limits = e.sizing(e.size_limit_target()?).limits;
    [
        limits.min_width,
        limits.max_width,
        limits.min_height,
        limits.max_height,
    ][index]
}

fn proposed(e: &Canvas, index: usize, value: Option<f32>) -> Option<(usize, Limits)> {
    let id = e.size_limit_target()?;
    let mut limits = e.sizing(id).limits;
    match index {
        0 => limits.min_width = value,
        1 => limits.max_width = value,
        2 => limits.min_height = value,
        _ => limits.max_height = value,
    }
    Some((id, limits))
}

fn set_limit(e: &mut Canvas, index: usize, value: Option<f32>) {
    if let Some((id, limits)) = proposed(e, index, value) {
        e.set_size_limits(id, limits);
    }
}

fn limit_field(
    app: App,
    cx: &mut Context<'_>,
    index: usize,
    invalid: Signal<Option<usize>>,
) -> Div {
    let field = Value::Limit(index, invalid);
    let c = app.colors;
    let active = app
        .state
        .derived(cx, move |s| {
            s.editor().and_then(|e| limit(e, index)).is_some()
        })
        .expect("bound dimension");
    let focused = cx.signal(false);
    let empty = cx
        .derived(move |r| Ok(!*r.read(active)? && !*r.read(focused)?))
        .expect("unbounded dimension");
    let label = ["W", "H"][index / 2];
    let input = field::number_input(app, label, (index % 2) as f32, MAX_SIZE, 1.)
        .invalid(invalid.map(move |&i| i == Some(index)))
        .accessible_label(format!("{} {label}", t(field.key(false))));
    let control = field::bind_number(
        app,
        field::Target::Layout(field),
        None,
        input,
        move |e| field.read(e),
        move |e, v| field.write(e, v),
    );
    let border = cx
        .derived(move |r| {
            Ok(if *r.read(invalid)? == Some(index) {
                c.danger
            } else if *r.read(focused)? {
                c.accent
            } else {
                c.border
            })
        })
        .expect("size limit border");
    div()
        .relative()
        .flex_1()
        .min_w(px(0.))
        .items_stretch()
        .on_focus_within(move |v, cx| {
            if v {
                cx.set(invalid, None)?;
            }
            cx.set(focused, v)
        })
        .child(
            field::frame(app, cx)
                .border_color(border)
                .child(div().flex_1().min_w(px(0.)).child(control))
                .child(
                    button(cx, c, "x", 11.)
                        .w(px(19.))
                        .text_color(c.muted)
                        .display(active.map(|&on| show(on)))
                        .on_click(move |cx| {
                            cx.set(invalid, None)?;
                            app.edit(cx, |e| set_limit(e, index, None))
                        }),
                ),
        )
        .child(
            row()
                .absolute()
                .left(px(30.))
                .right(px(6.))
                .top(px(1.))
                .bottom(px(1.))
                .bg(c.input)
                .text_color(c.muted)
                .display(empty.map(|&v| show(v)))
                .pointer_events(PointerEvents::None)
                .child(text(t("layout-no-limit")).pointer_events(PointerEvents::None)),
        )
}

pub(super) fn limits(app: App, cx: &mut Context<'_>) -> Div {
    let expanded = cx.signal(false);
    let target = app
        .state
        .derived(cx, |s| {
            let e = s.editor()?;
            Some((s.active, e.size_limit_target()?))
        })
        .expect("size limit owner");
    div()
        .items_stretch()
        .display(target.map(|owner| show(owner.is_some())))
        .child_match(target, move |owner| {
            owner.map(|_| component(move |cx| limit_section(app, cx, expanded)))
        })
}

fn limit_section(app: App, cx: &mut Context<'_>, expanded: Signal<bool>) -> Div {
    let invalid = cx.signal(None::<usize>);
    let c = app.colors;
    let glyph = expanded
        .derived(cx, |&on| if on { "chevron-down" } else { "chevron-right" })
        .expect("size limit icon");
    let nonempty = app
        .state
        .derived(cx, |s| {
            s.editor().is_some_and(|e| {
                e.size_limit_target()
                    .is_some_and(|id| !e.sizing(id).limits.is_empty())
            })
        })
        .expect("size limits");
    let header = row()
        .h(px(24.))
        .gap(px(6.))
        .child(
            row()
                .flex_1()
                .h_full()
                .cursor_pointer()
                .gap(px(8.))
                .text_color(nonempty.map(move |&has| if has { c.text } else { c.muted }))
                .child(icon(glyph, 13.))
                .child(text(t("layout-size-limits")))
                .on_click(move |cx| {
                    cx.set(invalid, None)?;
                    cx.set(expanded, !*cx.read(expanded)?)
                }),
        )
        .child(
            button(cx, c, "minus", 14.)
                .size(px(24.))
                .display(nonempty.map(|&v| show(v)))
                .on_click(move |cx| {
                    cx.set(invalid, None)?;
                    app.edit(cx, |e| {
                        if let Some(id) = e.size_limit_target() {
                            e.set_size_limits(id, Limits::default());
                        }
                    })
                }),
        );
    section(app).child(header).child_when(expanded, move || {
        component(move |cx| {
            let mut fields = div().items_stretch().gap(px(8.)).child(
                row()
                    .gap(px(8.))
                    .text_color(c.muted)
                    .text_size(px(10.))
                    .child(text(t("layout-minimum")).flex_1())
                    .child(text(t("layout-maximum")).flex_1()),
            );
            for i in [0, 2] {
                fields = fields.child(
                    row()
                        .gap(px(8.))
                        .child(limit_field(app, cx, i, invalid))
                        .child(limit_field(app, cx, i + 1, invalid)),
                );
            }
            fields.child(
                text(t("layout-invalid-limits"))
                    .text_size(px(10.))
                    .text_color(c.danger)
                    .display(invalid.map(|n| show(n.is_some()))),
            )
        })
    })
}
