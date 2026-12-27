use super::properties::{self, Field, selected};
use crate::{
    app::{App, Studio},
    ui::{self, row},
};
use rovar_core::property::Property;
use solor::{
    Context, Div, SharedString, Styled, div, keyboard::Key, px, rgba, text::TextInputState,
};
use solor_widgets::{NumberInput, TextInput};

#[derive(Clone, Copy)]
pub struct Scrub {
    field: Field,
    original: f32,
}

impl Studio {
    fn preview_number(&mut self, field: Field, value: f32, committing: bool) {
        let Some(current) = self.editor().and_then(|e| field.number(e)) else {
            return;
        };
        let start = self
            .scrub
            .get_or_insert(Scrub {
                field,
                original: current,
            })
            .original;
        let (_, _, step, quantum) = field.property.numeric_limits();
        let next = if committing || step == quantum {
            value
        } else {
            field.property.scrub(start, (value - start) / step, false)
        };
        if next != current
            && let Some(e) = self.editor_mut()
        {
            if !e.history.borrow().is_previewing() {
                e.history.borrow_mut().begin_preview();
            }
            field.set_number(e, next);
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

fn finish(app: App, cx: &mut Context<'_>, field: Field, commit: bool) -> anyhow::Result<()> {
    if cx.read(app.state)?.scrub.is_some_and(|s| s.field == field) {
        cx.update_in_place(app.state, |s| s.finish_scrub(commit))?;
    }
    Ok(())
}

fn decimal(x: f32) -> f64 {
    (f64::from(x) * 10000.).round() / 10000.
}

pub fn number(app: App, kind: impl Into<Field>, label: &'static str) -> Div {
    let c = app.colors;
    let field = kind.into();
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
        .prefix(label)
        .scrub_sensitivity(1.)
        .accessible_label(label)
        .on_change(move |v, cx| {
            cx.update_in_place(app.state, |s| s.preview_number(field, v as f32, false))
        })
        .on_commit(move |value, cx| {
            // NumberInput commits the controlled value for a drag, or the exact typed value.
            if cx.read(app.state)?.scrub.is_some_and(|s| s.field == field) {
                cx.update_in_place(app.state, |s| {
                    s.preview_number(field, value as f32, true);
                    s.finish_scrub(true);
                })?;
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
            style.prefix_padding_left = px(9.);
            style.prefix_padding_right = px(9.);
            style.prefix_fg = c.muted;
            style.prefix_font_size = px(11.);
            style.input_padding_x = px(2.);
            style.input_fg = c.text;
            style.input_font_size = px(12.);
            style.caret_fg = c.accent;
            style.selection_bg = ui::alpha(c.accent, 80);
            style.focus_ring = Default::default();
        });
    row()
        .flex_1()
        .min_w(px(0.))
        .h(px(32.))
        .rounded(px(8.))
        .bg(c.input)
        .border(px(1.))
        .border_color(c.border)
        .child(div().flex_1().min_w(px(0.)).child(control))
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
    let mut control = TextInput::new(draft)
        .placeholder(value)
        .full_width(true)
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
            cx.update_in_place(draft, |state| *state = TextInputState::new(""))?;
            if !content.is_empty()
                && content != cx.read(value)?.as_str()
                && let Some(id) = *cx.read(target)?
            {
                app.edit(cx, |e| {
                    if selected(e) == Some(id) {
                        field.set_string(e, &content);
                    }
                })?;
            }
            cx.set(target, None)
        })
        .style_with(move |style, _| {
            ui::input_style(style, c);
            style.placeholder_color = c.text;
            style.focus_ring = Default::default();
        });
    if field.property == Property::Name {
        control = control.focus_handle(app.rename);
    }
    row()
        .h(px(32.))
        .p(px(0.))
        .flex_1()
        .min_w(px(0.))
        .on_key_down(move |event, cx| {
            if event.key == Key::Escape {
                cx.set(target, None)?;
                cx.focus(app.focus)?;
                cx.prevent_default();
            }
            Ok(())
        })
        .child(control)
}
