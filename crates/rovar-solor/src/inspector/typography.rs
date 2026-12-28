mod family;
mod values;
pub(crate) use family::{family_name, family_picker, font_menu};

use super::{App, field, heading, properties, section};
use crate::{
    document::Canvas,
    ui::{self, row},
};
use rovar_core::{
    property::{Property::*, TextProperty},
    text::{StyleChange, TextAlign, TextBuffer, TextFormat, VerticalAlign},
};
use rovar_i18n::t;
use solor::{Context, Div, SharedString, Styled, div, px, text};

fn style_options<T: Copy + 'static>(
    app: App,
    cx: &mut Context<'_>,
    items: impl IntoIterator<Item = (&'static str, &'static str, T)>,
    selected: fn(&TextBuffer, T) -> bool,
    apply: fn(&mut Canvas, T),
) -> Div {
    let mut buttons = row().gap(px(4.));
    for (name, label, item) in items {
        let active = app
            .state
            .derived(cx, move |s| {
                s.editor()
                    .and_then(|e| e.selected_text())
                    .is_some_and(|t| selected(&t.editor, item))
            })
            .expect("text option");
        buttons = buttons.child(ui::wide_hint(
            t(label),
            field::choice(app, cx, name, active).on_click(move |cx| {
                cx.focus(app.focus)?;
                app.edit(cx, |e| apply(e, item))
            }),
        ));
    }
    buttons
}

pub(crate) fn toggle_format(e: &mut Canvas, format: TextFormat) {
    if let Some(t) = e.selected_text() {
        let change = format.change(!t.editor.format_active(format));
        e.history.borrow_mut().break_group();
        properties::style(e, change);
    }
}

pub(super) fn view(app: App, cx: &mut Context<'_>) -> Div {
    let c = app.colors;
    let formats = style_options(
        app,
        cx,
        [
            ("bold", "text-bold", TextFormat::Bold),
            ("italic", "text-italic", TextFormat::Italic),
            ("underline", "text-underline", TextFormat::Underline),
            (
                "strikethrough",
                "text-strikethrough",
                TextFormat::Strikethrough,
            ),
        ],
        TextBuffer::format_active,
        toggle_format,
    );
    let align = style_options(
        app,
        cx,
        [
            ("text-align-start", "text-align-left", TextAlign::Left),
            ("text-align-center", "text-align-center", TextAlign::Center),
            ("text-align-end", "text-align-right", TextAlign::Right),
        ],
        |text, value| text.effective_style().align == value && !text.mixed(TextProperty::Align),
        |e, value| properties::style(e, StyleChange::Align(value)),
    );
    let inline = style_options(
        app,
        cx,
        [
            ("baseline", "align-baseline", VerticalAlign::Baseline),
            (
                "align-vertical-distribute-start",
                "inline-top",
                VerticalAlign::Top,
            ),
            (
                "align-vertical-distribute-center",
                "inline-center",
                VerticalAlign::Center,
            ),
            (
                "align-vertical-distribute-end",
                "inline-bottom",
                VerticalAlign::Bottom,
            ),
        ],
        |text, value| {
            text.effective_style().vertical_align == value
                && !text.mixed(TextProperty::VerticalAlign)
        },
        |e, value| properties::style(e, StyleChange::VerticalAlign(value)),
    )
    .gap(px(4.));
    let hint = app.state.map(|s| {
        SharedString::from(t(
            if s.editor()
                .and_then(|e| e.selected_text())
                .is_some_and(|t| t.editor.has_style_selection())
            {
                "apply-selection"
            } else {
                "apply-text-box"
            },
        ))
    });
    section(app)
        .gap(px(10.))
        .child(heading("typography"))
        .child(text(hint).text_size(px(11.)).text_color(c.muted))
        .child(
            div()
                .items_stretch()
                .gap(px(7.))
                .child(text(t("font")).text_size(px(11.)).text_color(c.muted))
                .child(
                    ui::hint(t("font-choose"), family::font(app, cx).w_full())
                        .disabled(app.menu.map(Option::is_some)),
                ),
        )
        .child(formats)
        .child(
            field::pair(
                app,
                FontSize,
                FontWeight,
                [t("font-size"), t("font-weight")],
            )
            .gap(px(10.)),
        )
        .child(
            field::pair(
                app,
                LineHeight,
                LetterSpacing,
                [t("line-height-short"), t("letter-spacing-short")],
            )
            .gap(px(10.)),
        )
        .child(align)
        .child(
            text(app.state.map(|s| {
                let mixed = s
                    .editor()
                    .and_then(|e| e.selected_text())
                    .is_some_and(|t| t.editor.mixed(TextProperty::VerticalAlign));
                SharedString::from(t(if mixed {
                    "inline-alignment-mixed"
                } else {
                    "inline-alignment"
                }))
            }))
            .text_size(px(11.))
            .text_color(c.muted),
        )
        .child(inline)
}
