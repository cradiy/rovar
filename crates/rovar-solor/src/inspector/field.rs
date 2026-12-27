use super::properties::{self, Field, selected};
use crate::{
    app::{App, Studio},
    ui::{self, row},
};
use rovar_core::property::Property;
use solor::{
    Context, Div, SharedString, Signal, Styled, div, keyboard::Key, px, rgba, text,
    text::TextInputState,
};
use solor_widgets::{IntoSelectionValue, NumberInput, Select, SelectOption, Switch};

pub use crate::ui::input_frame as frame;

pub fn choice(
    app: App,
    cx: &mut Context<'_>,
    name: &'static str,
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
    Select::new(value, options)
        .full_width()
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

#[derive(Clone, Copy)]
pub struct Scrub {
    field: Field,
    initial_number: Option<f32>,
}

impl Studio {
    pub fn preview_property(
        &mut self,
        field: Field,
        edit: impl FnOnce(&mut crate::document::Canvas),
    ) {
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
        }
    }

    fn preview_number(&mut self, field: Field, value: f32, committing: bool) {
        if self.scrub.is_some_and(|s| s.field != field) {
            self.finish_scrub(true);
        }
        let Some(current) = self.editor().and_then(|e| field.number(e)) else {
            return;
        };
        let start = self.scrub.and_then(|s| s.initial_number).unwrap_or(current);
        let (_, _, step, quantum) = field.property.numeric_limits();
        let next = if committing || step == quantum {
            value
        } else {
            field.property.scrub(start, (value - start) / step, false)
        };
        self.scrub = Some(Scrub {
            field,
            initial_number: Some(start),
        });
        if next != current {
            self.preview_property(field, |e| field.set_number(e, next));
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
    if cx.read(app.state)?.scrub.is_some_and(|s| s.field == field) {
        cx.update_in_place(app.state, |s| s.finish_scrub(commit))?;
        app.paint.sync(app, cx)?;
    }
    Ok(())
}

fn decimal(x: f32) -> f64 {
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

pub fn inline_number(app: App, kind: impl Into<Field>, label: &'static str) -> Div {
    let c = app.colors;
    let field = kind.into();
    let glyph = match field.property {
        Property::Rotation => Some("rotate-cw"),
        Property::Radius => Some("radius"),
        Property::Corner(which) => Some(
            [
                "corner-up-left",
                "corner-up-right",
                "corner-down-right",
                "corner-down-left",
            ][which.index()],
        ),
        Property::StrokeWidth => Some("minus"),
        _ => None,
    };
    let (min, max, step, _) = field.property.numeric_limits();
    let value = app
        .state
        .map(move |s| decimal(s.editor().and_then(|e| field.number(e)).unwrap_or_default()));
    let control = NumberInput::new()
        .value(value)
        .range(min.into(), max.into())
        .step(decimal(step))
        .large_step(decimal(10. * step))
        .fine_step(decimal(step))
        .full_width(true)
        .wheel(false)
        .stepper_buttons(false)
        .prefix(if glyph.is_some() { "" } else { label })
        .scrub_sensitivity(1.)
        .accessible_label(label)
        .on_change(move |v, cx| {
            cx.update_in_place(app.state, |s| s.preview_number(field, v as f32, false))?;
            app.paint.sync(app, cx)
        })
        .on_commit(move |value, cx| {
            // NumberInput commits the controlled value for a drag, or the exact typed value.
            if cx.read(app.state)?.scrub.is_some_and(|s| s.field == field) {
                cx.update_in_place(app.state, |s| {
                    s.preview_number(field, value as f32, true);
                })?;
                finish(app, cx, field, true)?;
            }
            cx.focus(app.focus)
        })
        .on_cancel(move |_, cx| {
            finish(app, cx, field, false)?;
            cx.focus(app.focus)
        })
        .on_focus(move |cx| cx.set(app.typing, true))
        .on_blur(move |cx| {
            finish(app, cx, field, true)?;
            cx.set(app.typing, false)
        })
        .style_with(move |style, _| {
            style.bg = rgba(0).into();
            style.min_width = px(0.);
            style.height = px(30.);
            style.border_width = px(0.);
            style.prefix_padding_left = px(if glyph.is_some() { 16. } else { 9. });
            style.prefix_padding_right = px(if glyph.is_some() { 16. } else { 11. });
            style.prefix_fg = c.muted;
            style.prefix_font_size = px(11.);
            style.suffix_fg = c.muted;
            style.suffix_font_size = px(11.);
            style.input_padding_x = px(2.);
            style.input_fg = c.text;
            style.input_font_size = px(12.);
            style.caret_fg = c.accent;
            style.selection_bg = ui::alpha(c.accent, 80);
            style.focus_ring = Default::default();
        });
    let control = match field.property {
        Property::GradientSeam => control.suffix("%"),
        _ => control,
    };
    let mut input = div().relative().flex_1().min_w(px(0.)).child(control);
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
    input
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
    let value = app
        .state
        .derived(cx, move |s| {
            SharedString::from(s.editor().map(|e| field.display(e)).unwrap_or_default())
        })
        .expect("property text");
    let draft = cx.signal(TextInputState::new(""));
    let target = cx.signal(None::<usize>);
    let preview_hex = move |cx: &mut Context<'_>| -> anyhow::Result<bool> {
        let hex = cx.read(draft)?.text().trim();
        let hex = hex.strip_prefix('#').unwrap_or(hex);
        if hex.len() != 6
            || !hex.bytes().all(|b| b.is_ascii_hexdigit())
            || cx.read(target)?.is_none()
            || *cx.read(target)? != cx.read(app.state)?.editor().and_then(selected)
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
        .placeholder(value)
        .on_focus(move |cx| {
            let mut buffer = TextInputState::new(cx.read(value)?.as_str());
            buffer.select_all();
            cx.update_in_place(draft, |state| *state = buffer)?;
            cx.set(target, cx.read(app.state)?.editor().and_then(selected))?;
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
        control.focus_handle(app.rename)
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
