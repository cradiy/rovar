use super::{App, field, heading, properties, section};
use crate::ui::{self, Menu, alpha, center, icon, menu_button, row};
use anyhow::Result;
use rovar_core::{
    property::{Property::*, TextProperty},
    text::{SYSTEM_FONT, StyleChange, TextAlign, TextBuffer, TextFormat, VerticalAlign},
};
use rovar_i18n::{count, t};
use solor::{
    Context, Div, SharedString, Signal, Styled, component, div, px, rgba, text,
    text::TextInputState, uniform_list,
};

fn scan(app: App, cx: &mut Context<'_>, loading: Signal<bool>) -> Result<()> {
    cx.set(loading, true)?;
    cx.spawn(move |cx| async move {
        let families = solor_io::run_blocking(|| {
            solor::Fonts::system()
                .families()
                .into_iter()
                .map(str::to_owned)
                .collect::<Vec<_>>()
        })
        .await;
        match families {
            Ok(names) => {
                let len = cx.items(app.fonts, |items| items.len())?;
                cx.splice(app.fonts, 0..len, names)?;
            }
            Err(error) => {
                log::warn!("Could not read system fonts: {error}");
                cx.set(app.error, t("font-scan-failed").to_owned())?;
            }
        }
        cx.set(loading, false)
    });
    Ok(())
}

pub(crate) fn family_name(family: &str) -> &str {
    if family == SYSTEM_FONT {
        t("settings-system-font")
    } else {
        family
    }
}

fn font_item(
    app: App,
    cx: &mut Context<'_>,
    family: String,
    active: bool,
    choose: impl Fn(&str, &mut Context<'_>) -> Result<()> + 'static,
) -> Div {
    let hover = cx.signal(false);
    let c = app.colors;
    let label = family_name(&family).to_owned();
    row()
        .h(px(32.))
        .px(px(8.))
        .rounded(px(6.))
        .gap(px(6.))
        .cursor_pointer()
        .on_hover(move |yes, cx| cx.set(hover, yes))
        .bg(hover.map(move |v| if *v { c.hover } else { rgba(0) }))
        .child(
            text(label)
                .flex_1()
                .truncate()
                .when(family != SYSTEM_FONT, |el| {
                    el.font_family(solor::FontFamily::from(family.clone()))
                }),
        )
        .when(active, |el| {
            el.child(icon("check", 14.).text_color(c.accent))
        })
        .on_click(move |cx| choose(&family, cx))
}

pub(crate) fn font_menu(app: App, cx: &mut Context<'_>, popup: Div) -> Div {
    family_picker(
        app,
        cx,
        popup,
        |s, family| {
            s.editor()
                .and_then(|e| e.selected_text())
                .is_some_and(|t| t.editor.effective_style().family.as_ref() == family)
        },
        move |family, cx| {
            cx.focus(app.focus)?;
            cx.set(app.menu, None)?;
            app.edit(cx, |e| {
                properties::style(e, StyleChange::Family(family.into()))
            })
        },
    )
}

pub(crate) fn family_picker(
    app: App,
    cx: &mut Context<'_>,
    popup: Div,
    active: impl Fn(&crate::app::Studio, &str) -> bool + Copy + 'static,
    choose: impl Fn(&str, &mut Context<'_>) -> Result<()> + Copy + 'static,
) -> Div {
    let c = app.colors;
    let loading = cx.signal(false);
    if app.fonts.items(cx).expect("font families").is_empty() {
        scan(app, cx, loading).expect("start font scan");
    }
    let query = cx.signal(TextInputState::new(""));
    let filter = cx
        .derived(move |r| {
            Ok((
                !*r.read(loading)?,
                r.read(query)?.text().trim().to_lowercase(),
            ))
        })
        .expect("font filter");
    let summary = cx
        .derived(move |r| {
            Ok(SharedString::from(count(
                "font-count",
                app.fonts.read_items(r)?.len(),
            )))
        })
        .expect("font count");
    popup
        .w(px(298.))
        .p(px(8.))
        .gap(px(6.))
        .child(ui::framed_input(
            app,
            ui::text_input(app, query)
                .auto_focus(true)
                .placeholder(t("font-search")),
        ))
        .child_match(filter, move |state| {
            let (loaded, filter) = state.clone();
            Some(component(move |cx| {
                if !loaded {
                    return center()
                        .h(px(258.))
                        .child(text(t("font-scanning")).text_color(c.muted));
                }
                let names = app.fonts.items(cx).expect("font list");
                let mut fonts: Vec<_> = names
                    .iter()
                    .filter_map(|&id| cx.read(id).ok())
                    .filter(|name| name.to_lowercase().contains(&filter))
                    .cloned()
                    .collect();
                if t("settings-system-font").to_lowercase().contains(&filter) {
                    fonts.insert(0, SYSTEM_FONT.to_owned());
                }
                if fonts.is_empty() {
                    return center()
                        .h(px(258.))
                        .child(text(t("font-no-match")).text_color(c.muted));
                }
                div().h(px(258.)).items_stretch().child(
                    uniform_list(fonts, px(32.), move |family| {
                        component(move |cx| {
                            let checked =
                                cx.read(app.state).ok().is_some_and(|s| active(s, &family));
                            font_item(app, cx, family, checked, choose)
                        })
                    })
                    .flex_1()
                    .min_h(px(0.)),
                )
            }))
        })
        .child(
            row()
                .border_t(px(1.))
                .border_color(alpha(c.text, 20))
                .pt(px(6.))
                .text_size(px(11.))
                .child(text(summary).text_color(c.muted).flex_1())
                .child(
                    center()
                        .h(px(24.))
                        .cursor_pointer()
                        .disabled(loading)
                        .text_color(c.accent)
                        .child(text(t("font-rescan")))
                        .on_click(move |cx| scan(app, cx, loading)),
                ),
        )
}

fn font(app: App, cx: &mut Context<'_>) -> Div {
    let c = app.colors;
    let current = app
        .state
        .derived(cx, |s| {
            let name = s
                .editor()
                .and_then(|e| e.selected_text())
                .map(|t| &t.editor);
            SharedString::from(
                match name {
                    Some(b) if b.mixed(TextProperty::Family) => t("font-mixed"),
                    Some(b) => family_name(&b.effective_style().family),
                    None => "",
                }
                .to_owned(),
            )
        })
        .expect("font family");
    menu_button(
        app,
        Menu::Font,
        field::frame(app, cx)
            .px(px(9.))
            .gap(px(6.))
            .child(text(current).truncate().flex_1())
            .child(icon("chevron-down", 14.).text_color(c.muted)),
    )
}

fn style_options<T: Copy + 'static>(
    app: App,
    cx: &mut Context<'_>,
    items: impl IntoIterator<Item = (&'static str, T)>,
    selected: fn(&TextBuffer, T) -> bool,
    change: fn(T, bool) -> StyleChange,
) -> Div {
    let mut buttons = row().gap(px(6.));
    for (name, item) in items {
        let active = app
            .state
            .derived(cx, move |s| {
                s.editor()
                    .and_then(|e| e.selected_text())
                    .is_some_and(|t| selected(&t.editor, item))
            })
            .expect("text option");
        buttons = buttons.child(field::choice(app, cx, name, active).flex_1().on_click(
            move |cx| {
                cx.focus(app.focus)?;
                let change = change(item, !*cx.read(active)?);
                app.edit(cx, |e| properties::style(e, change))
            },
        ));
    }
    buttons
}

pub(super) fn view(app: App, cx: &mut Context<'_>) -> Div {
    let c = app.colors;
    let formats = style_options(
        app,
        cx,
        [
            ("bold", TextFormat::Bold),
            ("italic", TextFormat::Italic),
            ("underline", TextFormat::Underline),
            ("strikethrough", TextFormat::Strikethrough),
        ],
        TextBuffer::format_active,
        TextFormat::change,
    );
    let align = style_options(
        app,
        cx,
        [
            ("text-align-start", TextAlign::Left),
            ("text-align-center", TextAlign::Center),
            ("text-align-end", TextAlign::Right),
        ],
        |text, value| text.effective_style().align == value && !text.mixed(TextProperty::Align),
        |value, _| StyleChange::Align(value),
    );
    let inline = style_options(
        app,
        cx,
        [
            ("baseline", VerticalAlign::Baseline),
            ("align-vertical-distribute-start", VerticalAlign::Top),
            ("align-vertical-distribute-center", VerticalAlign::Center),
            ("align-vertical-distribute-end", VerticalAlign::Bottom),
        ],
        |text, value| {
            text.effective_style().vertical_align == value
                && !text.mixed(TextProperty::VerticalAlign)
        },
        |value, _| StyleChange::VerticalAlign(value),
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
        .child(text(hint).text_color(c.muted))
        .child(text(t("font")).text_color(c.muted))
        .child(font(app, cx))
        .child(formats)
        .child(field::pair(
            app,
            FontSize,
            FontWeight,
            [t("font-size"), t("font-weight")],
        ))
        .child(field::pair(
            app,
            LineHeight,
            LetterSpacing,
            [t("line-height-short"), t("letter-spacing-short")],
        ))
        .child(align)
        .child(text(t("inline-alignment")).text_color(c.muted))
        .child(inline)
}
