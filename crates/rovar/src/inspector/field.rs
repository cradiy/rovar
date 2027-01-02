mod mixed;
use super::properties::{self, Field, selected};
use crate::{
    app::{App, Studio, WorkspaceShortcut},
    document::Canvas,
    ui::{self, icons, row},
};
use rovar_core::property::Property;
use rovar_i18n::{message, t};
use solor::{
    Context, Div, SharedString, Signal, Styled, div, keyboard::Key, px, rgba, text,
    text::TextInputState,
};
use solor_widgets::{IntoSelectionValue, NumberInput, Select, SelectOption, Switch};
use std::{cell::Cell, rc::Rc};

pub use crate::ui::input_frame as frame;

pub fn choice(
    app: App,
    cx: &mut Context<'_>,
    name: impl Into<solor::SvgSource>,
    active: impl Into<solor::style::Property<bool>>,
) -> Div {
    let c = app.colors;
    let hover = cx.signal(false);
    let active = active.into();
    let state = cx
        .derived(move |r| Ok((r.read_prop(&active)?, *r.read(hover)?)))
        .expect("option state");
    ui::center()
        .size(px(30.))
        .flex_shrink(0.)
        .rounded(px(7.))
        .cursor_pointer()
        .on_hover(move |yes, cx| cx.set(hover, yes))
        .bg(state.map(move |&(active, hover)| {
            if active {
                c.selected
            } else if hover {
                c.hover
            } else {
                rgba(0)
            }
        }))
        .text_color(state.map(move |&(active, _)| if active { c.accent } else { c.muted }))
        .child(ui::icon(name, 16.))
}

pub fn toggle(
    app: App,
    label: &'static str,
    enabled: Signal<bool>,
    set: impl Fn(bool, &mut Context<'_>) -> anyhow::Result<()> + Copy + 'static,
) -> Div {
    let c = app.colors;
    row()
        .h(px(34.))
        .flex_shrink(0.)
        .gap(px(12.))
        .child(
            row()
                .flex_1()
                .h_full()
                .cursor_pointer()
                .on_click(move |cx| set(!*cx.read(enabled)?, cx))
                .child(text(label)),
        )
        .child(
            Switch::new(enabled.map(|&on| on))
                .accessible_label(label)
                .on_change(set)
                .style_with(move |s, state| {
                    s.track_width = px(30.);
                    s.track_height = px(18.);
                    s.track_padding_x = px(2.);
                    s.track_padding_y = px(2.);
                    s.track_radius = px(9.);
                    s.track_bg = if state.checked { c.accent } else { c.hover }.into();
                    s.track_border_width = px(0.);
                    s.track_shadows = Default::default();
                    s.thumb_width = Some(px(14.));
                    s.thumb_height = Some(px(14.));
                    s.thumb_bg = if state.checked { c.panel } else { c.muted }.into();
                    s.thumb_border_width = px(0.);
                    s.thumb_shadows = Default::default();
                }),
        )
}

pub fn select(
    app: App,
    value: impl IntoSelectionValue,
    options: impl IntoIterator<Item = SelectOption>,
) -> Select {
    styled_select(app, value, options, false)
}

pub fn plain_select(
    app: App,
    value: impl IntoSelectionValue,
    options: impl IntoIterator<Item = SelectOption>,
) -> Select {
    styled_select(app, value, options, true)
}

fn styled_select(
    app: App,
    value: impl IntoSelectionValue,
    options: impl IntoIterator<Item = SelectOption>,
    plain: bool,
) -> Select {
    let c = app.colors;
    let open = Rc::new(Cell::new(false));
    Select::new(value, options)
        .on_open_change({
            let open = open.clone();
            move |visible, _| {
                open.set(visible);
                Ok(())
            }
        })
        .decorate(move |trigger, _| {
            trigger.on_key_down({
                let open = open.clone();
                move |event, cx| {
                    if open.get() && WorkspaceShortcut::from_key(event).is_none() {
                        cx.prevent_default();
                    }
                    Ok(())
                }
            })
        })
        .full_width()
        .popup_style_with(move |s| {
            s.padding = solor::Edges::all(px(5.));
            s.gap = px(0.);
            s.radius = px(10.);
            s.bg = c.input.into();
            s.border_color = c.border;
        })
        .option_style_with(move |s, state| {
            s.min_height = px(if app.home.mobile() { 44. } else { 28. });
            s.padding_x = px(8.);
            s.padding_y = px(3.);
            s.radius = px(5.);
            s.check_size = px(14.);
            s.check_fg = c.accent;
            s.font_size = px(if app.home.mobile() { 14. } else { 12. });
            if state.disabled {
                s.cursor = solor::style::Cursor::Default;
                s.fg = c.muted;
                s.font_size = px(10.);
            } else if state.selected {
                s.fg = c.accent;
                s.bg = c.selected.into();
            } else if state.hovered || state.highlighted {
                s.bg = c.hover.into();
            }
        })
        .style_with(move |s, _| {
            s.height = px(32.);
            s.min_width = px(0.).into();
            s.radius = px(7.);
            s.bg = if plain { rgba(0) } else { c.input }.into();
            s.border_width = px(if plain { 0. } else { 1. });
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

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Target {
    Layer(Field),
    Canvas(crate::canvas::Inline),
    Layout(super::layout::Value),
    Effect(usize, usize),
    Action(super::prototype::ActionField),
    Duration(Signal<bool>),
}

impl Target {
    fn needs_reflow(self) -> bool {
        match self {
            Self::Layout(_) => true,
            Self::Layer(f) => match f.source {
                super::Source::Layer => {
                    f.property.is_geometry() || f.property.text_style().is_some()
                }
                super::Source::Batch => f.property.is_geometry(),
                _ => false,
            },
            _ => false,
        }
    }
}

#[derive(Clone, Copy)]
pub struct Scrub {
    field: Target,
    initial_number: Option<f32>,
}

impl Studio {
    pub fn preview_property(
        &mut self,
        field: Field,
        edit: impl FnOnce(&mut crate::document::Canvas),
    ) {
        self.preview_field(Target::Layer(field), edit)
    }

    fn preview_field(&mut self, field: Target, edit: impl FnOnce(&mut Canvas)) {
        if self.scrub.is_some_and(|s| s.field != field) {
            self.finish_scrub(true);
        }
        self.scrub.get_or_insert(Scrub {
            field,
            initial_number: None,
        });
        if let Some(e) = self.editor_mut() {
            if !e.history.borrow().is_previewing() {
                e.history.borrow_mut().begin_preview();
            }
            edit(e);
            if field.needs_reflow() {
                self.reflow(true);
            }
        }
    }

    fn preview_number(
        &mut self,
        field: Target,
        property: Option<Property>,
        value: f32,
        committing: bool,
        read: impl FnOnce(&Canvas) -> Option<f32>,
        write: impl FnOnce(&mut Canvas, f32),
    ) {
        if self.scrub.is_some_and(|s| s.field != field) {
            self.finish_scrub(true);
        }
        let Some(current) = self.editor().and_then(read) else {
            return;
        };
        let start = self.scrub.and_then(|s| s.initial_number).unwrap_or(current);
        let next = if !committing
            && let Some(property) = property
            && let (_, _, step, quantum) = property.numeric_limits()
            && step != quantum
        {
            property.scrub(start, (value - start) / step, false)
        } else {
            value
        };
        self.scrub = Some(Scrub {
            field,
            initial_number: Some(start),
        });
        if next != current {
            self.preview_field(field, |e| write(e, next));
        }
    }

    pub fn finish_scrub(&mut self, commit: bool) {
        if self.scrub.take().is_some()
            && let Some(e) = self.editor_mut()
            && e.history.borrow().is_previewing()
        {
            properties::finish(e, commit);
            self.changed();
        }
    }
}

pub fn finish(app: App, cx: &mut Context<'_>, field: Field, commit: bool) -> anyhow::Result<()> {
    finish_target(app, cx, Target::Layer(field), commit)
}

fn finish_target(
    app: App,
    cx: &mut Context<'_>,
    field: Target,
    commit: bool,
) -> anyhow::Result<()> {
    if cx.read(app.state)?.scrub.is_some_and(|s| s.field == field) {
        cx.update_in_place(app.state, |s| s.finish_scrub(commit))?;
        if matches!(field, Target::Layer(_)) {
            app.paint.sync(app, cx)?;
        }
    }
    Ok(())
}

pub(crate) fn decimal(x: f32) -> f64 {
    (f64::from(x) * 100.).round() / 100.
}

pub fn number(app: App, kind: impl Into<Field>, label: &'static str) -> Div {
    let field = kind.into();
    row()
        .min_w(px(0.))
        .flex_1()
        .child(solor::component(move |cx| {
            frame(app, cx)
                .flex_1()
                .child(inline_number(app, field, label))
        }))
}

pub fn pair(app: App, left: Property, right: Property, labels: [&'static str; 2]) -> Div {
    row()
        .gap(px(8.))
        .child(number(app, left, labels[0]))
        .child(number(app, right, labels[1]))
}

pub(super) fn number_label(property: Property, prefix: &'static str) -> &'static str {
    use Property::*;
    match property {
        Width => t("width"),
        Height => t("height"),
        LineHeight => t("line-height"),
        LetterSpacing => t("letter-spacing"),
        Opacity | LayerOpacity | TextBackgroundOpacity => t("opacity"),
        GradientSeam => t("gradient-seam-width"),
        GradientAngle => t("angle"),
        GradientPosition => t("stop-position"),
        PointRadius => t("point-influence"),
        InnerRadius => t("inner-radius"),
        Vertices => t("polygon-sides"),
        _ => prefix,
    }
}

fn number_hint(
    app: App,
    property: Property,
    label: &'static str,
    target: Div,
    busy: Signal<bool>,
) -> Div {
    let scrub =
        |title: &'static str| SharedString::from(message("scrub-hint", &[("label", title.into())]));
    let default = scrub(label);
    let title: solor::style::Property<SharedString> = if property == Property::Vertices {
        let star = scrub(t("star-points"));
        app.state.map(move |s| {
            if s.editor()
                .and_then(|e| e.selected_shape())
                .is_some_and(|s| s.kind == rovar_core::shape::ShapeKind::Star)
            {
                star.clone()
            } else {
                default.clone()
            }
        })
    } else {
        default.into()
    };
    div()
        .flex_1()
        .min_w(px(0.))
        .items_stretch()
        .child(ui::hint(title, target.w_full()).disabled(busy))
}

pub fn inline_number(app: App, kind: impl Into<Field>, label: &'static str) -> Div {
    let field = kind.into();
    if field.source == super::Source::Batch
        || (field.source == super::Source::Layer
            && !field.stroke
            && field.index == 0
            && field.property.text_style().is_some())
    {
        return mixed::number(app, field, label);
    }
    scalar(app, field, label)
}

fn scalar(app: App, field: Field, label: &'static str) -> Div {
    let c = app.colors;
    let glyph = match field.property {
        Property::Rotation => Some(icons::ROTATE_CW),
        Property::Radius => Some(icons::RADIUS),
        Property::Corner(which) => Some(
            [
                icons::CORNER_UP_LEFT,
                icons::CORNER_UP_RIGHT,
                icons::CORNER_DOWN_RIGHT,
                icons::CORNER_DOWN_LEFT,
            ][which.index()],
        ),
        Property::StrokeWidth => Some(icons::MINUS),
        _ => None,
    };
    let title = number_label(field.property, label);
    let control = bind_number(
        app,
        Target::Layer(field),
        Some(field.property),
        numeric_input(
            app,
            field.property,
            if glyph.is_some() { "" } else { label },
        )
        .accessible_label(title),
        move |e| field.number(e),
        move |e, v| field.set_number(e, v),
    );
    let mut input = div().relative().min_w(px(0.)).child(control);
    if let Some(glyph) = glyph {
        // The native prefix owns pointer capture and all scrub gestures.
        input = input.child(
            ui::icon(glyph, 14.)
                .absolute()
                .left(px(8.))
                .top(px(8.))
                .pointer_events(solor::style::PointerEvents::None)
                .text_color(c.muted),
        );
    }
    number_hint(app, field.property, title, input, app.typing)
}

pub(super) fn bind_number(
    app: App,
    field: Target,
    property: Option<Property>,
    control: NumberInput,
    read: impl Fn(&Canvas) -> Option<f32> + Copy + 'static,
    write: impl Fn(&mut Canvas, f32) + Copy + 'static,
) -> NumberInput {
    // Pointer moves and release can share a frame. Read the live document
    // when NumberInput commits, before derived presentation state refreshes.
    let value = app
        .state
        .map(move |s| decimal(s.editor().and_then(read).unwrap_or_default()));
    control
        .value(value)
        .on_change(move |v, cx| {
            if let Target::Layout(layout) = field
                && !layout.accepts(app, v as f32, cx)?
            {
                return finish_target(app, cx, field, false);
            }
            cx.update_in_place(app.state, |s| {
                s.preview_number(field, property, v as f32, false, read, write)
            })?;
            if matches!(field, Target::Layer(_)) {
                app.paint.sync(app, cx)?;
            }
            Ok(())
        })
        .on_commit(move |v, cx| {
            if let Target::Duration(invalid) = field {
                let valid = v.fract() == 0.
                    && rovar_core::presentation::Transition::DURATION_MS.contains(&(v as u16));
                cx.set(invalid, !valid)?;
                if !valid {
                    return finish_target(app, cx, field, false);
                }
            }
            if cx.read(app.state)?.scrub.is_some_and(|s| s.field == field) {
                cx.update_in_place(app.state, |s| {
                    s.preview_number(field, property, v as f32, true, read, write)
                })?;
                finish_target(app, cx, field, true)?;
            } else if let Target::Layout(layout @ super::layout::Value::Limit(_, invalid)) = field
                && cx.read(invalid)?.is_none()
                && cx
                    .read(app.state)?
                    .editor()
                    .is_some_and(|e| layout.unset(e))
            {
                // Typing the current dimension still sets an explicit bound.
                app.edit(cx, |e| write(e, v as f32))?;
            }
            cx.focus(app.focus)
        })
        .on_cancel(move |_, cx| {
            if let Target::Layout(super::layout::Value::Limit(_, invalid)) = field {
                cx.set(invalid, None)?;
            } else if let Target::Duration(invalid) = field {
                cx.set(invalid, false)?;
            }
            finish_target(app, cx, field, false)?;
            cx.focus(app.focus)
        })
        .on_blur(move |cx| {
            finish_target(app, cx, field, true)?;
            cx.set(app.typing, false)
        })
}

pub(crate) fn canvas_input(app: App, editor: crate::canvas::Inline) -> NumberInput {
    use crate::canvas::Inline;
    let input = match editor {
        Inline::Corner(input) => input,
        Inline::Gap {
            index, horizontal, ..
        } => {
            let prefix = if horizontal { "↔" } else { "↕" };
            let control = control(
                app,
                prefix,
                0.,
                rovar_core::geometry::MAX_SIZE,
                1.,
                Format::Compact,
            )
            .auto_focus(true)
            .accessible_label(rovar_i18n::t("layout-gap"));
            return bind_number(
                app,
                Target::Canvas(editor),
                None,
                control,
                move |e| e.spacing_plan()?.gap(index),
                move |e, value| {
                    if let Some(plan) = e.spacing_plan() {
                        let before = e.before_geometry();
                        e.apply_spacing(&plan, value);
                        e.history.borrow_mut().record(before, None);
                    }
                },
            );
        }
    };
    let target = input.target;
    let control = control(app, "R", 0., input.limit, 1., Format::Compact)
        .auto_focus(true)
        .accessible_label(rovar_i18n::t("corner-radius"));
    bind_number(
        app,
        Target::Canvas(editor),
        Some(Property::Radius),
        control,
        move |e| {
            e.selected_shape()
                .filter(|s| s.id == target.id)
                .map(|s| s.displayed_radii()[target.corner])
        },
        move |e, r| {
            e.edit_shape_at(target.id, |s| {
                let edit = rovar_core::drawing::corners::Edit::new(target, s.clone(), input.single);
                edit.apply(s, r, false);
            });
        },
    )
}

pub(super) fn numeric_input(app: App, property: Property, prefix: &'static str) -> NumberInput {
    let (min, max, step, _) = property.numeric_limits();
    let control = number_input(app, prefix, min, max, step);
    match property {
        Property::GradientSeam if prefix != "%" => control.suffix("%"),
        _ => control,
    }
}

pub(crate) fn number_input(
    app: App,
    prefix: &'static str,
    min: f32,
    max: f32,
    step: f32,
) -> NumberInput {
    control(app, prefix, min, max, step, Format::Inline)
}

/// Keep labeled rows on the same native numeric editor and pointer capture
/// as inline fields. The prefix covers the entire label column.
pub(super) fn labeled_number(
    app: App,
    caption: solor::style::Property<SharedString>,
    min: f32,
    max: f32,
    bind: impl FnOnce(NumberInput) -> NumberInput,
) -> Div {
    let c = app.colors;
    let input = bind(control(app, "", min, max, 1., Format::Label));
    row()
        .relative()
        .flex_shrink(0.)
        .h(px(26.))
        .child(
            div()
                .absolute()
                .right(px(0.))
                .w(px(70.))
                .h_full()
                .bg(c.input)
                .rounded(px(5.)),
        )
        .child(
            row()
                .absolute()
                .left(px(0.))
                .h_full()
                .text_color(c.muted)
                .pointer_events(solor::style::PointerEvents::None)
                .child(text(caption).pointer_events(solor::style::PointerEvents::None)),
        )
        .child(div().flex_1().min_w(px(0.)).child(input))
}

enum Format {
    Inline,
    Label,
    Compact,
}

fn control(
    app: App,
    prefix: &'static str,
    min: f32,
    max: f32,
    step: f32,
    format: Format,
) -> NumberInput {
    let c = app.colors;
    let (height, left, right, padding) = match format {
        Format::Inline if prefix.is_empty() => (30., 16., 16., 2.),
        Format::Inline => (30., 9., 11., 2.),
        Format::Label => (26., 0., 174., 6.),
        Format::Compact => (24., 6., 6., 2.),
    };
    NumberInput::new()
        .range(min.into(), max.into())
        .step(decimal(step))
        .large_step(decimal(10. * step))
        .fine_step(decimal(step))
        .full_width(true)
        .wheel(false)
        .stepper_buttons(false)
        .prefix(prefix)
        .scrub_sensitivity(1.)
        .accessible_label(prefix)
        .on_focus(move |cx| cx.set(app.typing, true))
        .on_blur(move |cx| cx.set(app.typing, false))
        .style_with(move |style, _| {
            style.bg = rgba(0).into();
            style.min_width = px(0.);
            style.height = px(height);
            style.border_width = px(0.);
            style.prefix_padding_left = px(left);
            style.prefix_padding_right = px(right);
            style.prefix_fg = c.muted;
            style.prefix_font_size = px(11.);
            style.suffix_fg = c.muted;
            style.suffix_font_size = px(11.);
            style.input_padding_x = px(padding);
            style.input_fg = c.text;
            style.input_font_size = px(12.);
            style.caret_fg = c.accent;
            style.selection_bg = ui::alpha(c.accent, 80);
            style.focus_ring = Default::default();
        })
}

pub fn string(app: App, kind: impl Into<Field>) -> Div {
    let field = kind.into();
    row()
        .h(px(30.))
        .flex_1()
        .min_w(px(0.))
        .child(solor::component(move |cx| input(app, cx, field)))
}

fn input(app: App, cx: &mut Context<'_>, field: Field) -> Div {
    let c = app.colors;
    let value = if field.source == super::Source::Batch {
        app.batch.derived(cx, |v| {
            SharedString::from(
                v.and_then(super::Batch::color)
                    .map(super::paint::hex)
                    .unwrap_or_default(),
            )
        })
    } else {
        app.state.derived(cx, move |s| {
            SharedString::from(s.editor().map(|e| field.display(e)).unwrap_or_default())
        })
    }
    .expect("property text");
    let draft = cx.signal(TextInputState::new(""));
    let target = cx.signal(None::<usize>);
    let preview_hex = move |cx: &mut Context<'_>| -> anyhow::Result<bool> {
        let hex = cx.read(draft)?.text().trim();
        let hex = hex.strip_prefix('#').unwrap_or(hex);
        if hex.len() != 6
            || !hex.bytes().all(|b| b.is_ascii_hexdigit())
            || cx.read(target)?.is_none()
            || *cx.read(target)?
                != cx
                    .read(app.state)?
                    .editor()
                    .and_then(|e| field.input_target(e))
        {
            return Ok(false);
        }
        if !hex.eq_ignore_ascii_case(cx.read(value)?.as_str()) {
            let color = rovar_core::paint::rgb(u32::from_str_radix(hex, 16)?);
            cx.update_in_place(app.state, |s| {
                s.preview_property(field, |e| field.set_color(e, color))
            })?;
            app.paint.sync(app, cx)?;
        }
        Ok(true)
    };
    let control = ui::text_input(app, draft)
        .accessible_label(t(if field.property == Property::Name {
            "name"
        } else {
            "color-hex"
        }))
        .placeholder(value.map(move |v| {
            if v.is_empty() && field.property != Property::Name {
                SharedString::from(t("mixed"))
            } else {
                v.clone()
            }
        }))
        .on_focus(move |cx| {
            let mut buffer = TextInputState::new(cx.read(value)?.as_str());
            buffer.select_all();
            cx.update_in_place(draft, |state| *state = buffer)?;
            cx.set(
                target,
                cx.read(app.state)?
                    .editor()
                    .and_then(|e| field.input_target(e)),
            )?;
            cx.set(app.typing, true)
        })
        .on_submit(move |_, cx| cx.focus(app.focus))
        .on_blur(move |cx| {
            cx.set(app.typing, false)?;
            let content = cx.read(draft)?.text().trim().to_owned();
            if field.property != Property::Name {
                let valid = preview_hex(cx)?;
                finish(app, cx, field, valid)?;
            } else if !content.is_empty()
                && content != cx.read(value)?.as_str()
                && let Some(id) = *cx.read(target)?
            {
                app.edit(cx, |e| {
                    if selected(e) == Some(id) {
                        field.set_string(e, &content);
                    }
                })?;
            }
            cx.update_in_place(draft, |state| *state = TextInputState::new(""))?;
            cx.set(target, None)
        })
        .style_with(move |style, _| {
            ui::input_style(style, c);
            style.placeholder_color = c.text;
        });
    let control = if field.property == Property::Name {
        control
    } else {
        control.on_change(move |_, cx| preview_hex(cx).map(|_| ()))
    };
    row()
        .h(px(30.))
        .flex_1()
        .min_w(px(0.))
        .on_key_down(move |event, cx| {
            if event.key == Key::Escape {
                cx.set(target, None)?;
                finish(app, cx, field, false)?;
                cx.focus(app.focus)?;
                cx.prevent_default();
            }
            Ok(())
        })
        .child(control)
}
