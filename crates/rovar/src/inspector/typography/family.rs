use super::{App, field, properties};
use crate::ui::{self, Menu, alpha, center, icon, icons, menu_button, row};
use anyhow::Result;
use rovar_core::{
    property::TextProperty,
    text::{SYSTEM_FONT, StyleChange},
};
use rovar_i18n::{count, t};
use solor::{
    Context, Div, FontFamily, ListScrollHandle, SharedString, Signal, Styled, component, div, px,
    rgba, text, text::TextInputState, uniform_list,
};
use solor_widgets::ThemedScrollbar;

#[derive(Clone, Copy, PartialEq)]
enum Scan {
    Scanning,
    Failed,
    Ready,
}

fn scan(app: App, cx: &mut Context<'_>, status: Signal<Scan>) -> Result<()> {
    cx.set(status, Scan::Scanning)?;
    cx.spawn(move |cx| async move {
        match crate::canvas::font_families().await {
            Ok(names) => {
                let len = cx.items(app.fonts, |items| items.len())?;
                cx.splice(app.fonts, 0..len, names)?;
                cx.set(status, Scan::Ready)
            }
            Err(error) => {
                log::warn!("Could not read system fonts: {error}");
                cx.set(status, Scan::Failed)
            }
        }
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
        .text_size(px(12.))
        .text_color(if active { c.accent } else { c.text })
        .bg(hover.map(move |v| {
            if *v {
                c.hover
            } else if active {
                c.selected
            } else {
                rgba(0)
            }
        }))
        .child(
            text(label)
                .flex_1()
                .truncate()
                .when(family != SYSTEM_FONT, |el| {
                    el.font_family(crate::canvas::typography::font_family(&family))
                }),
        )
        .when(active, |el| {
            el.child(icon(icons::CHECK, 14.).text_color(c.accent))
        })
        .on_click(move |cx| choose(&family, cx))
}

pub(crate) fn font_menu(app: App, cx: &mut Context<'_>, popup: Div) -> Div {
    family_picker(
        app,
        cx,
        popup,
        |s, family| {
            s.editor().and_then(|e| e.selected_text()).is_some_and(|t| {
                t.editor.effective_style().family.as_ref() == family
                    && !t.editor.mixed(TextProperty::Family)
            })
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
    let status = cx.signal(Scan::Ready);
    #[cfg(not(target_family = "wasm"))]
    if app.fonts.items(cx).expect("font families").is_empty() {
        scan(app, cx, status).expect("start font scan");
    }
    #[cfg(not(target_family = "wasm"))]
    let scan_label = Some("font-rescan");
    #[cfg(target_family = "wasm")]
    let scan_label = crate::web::supports_local_fonts().then_some("font-local");
    let query = cx.signal(TextInputState::new(""));
    let filter = cx
        .derived(move |r| {
            Ok((
                *r.read(status)?,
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
        .gap(px(8.))
        .child(ui::framed_input(
            app,
            ui::text_input(app, query)
                .auto_focus(true)
                .placeholder(t("font-search")),
        ))
        .child_match(filter, move |state| {
            let (status, filter) = state.clone();
            Some(component(move |cx| {
                let notice = |message| {
                    div()
                        .py(px(18.))
                        .text_size(px(12.))
                        .text_color(c.muted)
                        .child(text(t(message)))
                };
                let names = app.fonts.items(cx).expect("font list");
                match status {
                    Scan::Scanning => return notice("font-scanning"),
                    Scan::Failed => return notice("font-scan-failed"),
                    Scan::Ready => {}
                }
                let mut fonts: Vec<_> = names
                    .iter()
                    .filter_map(|&id| cx.read(id).ok())
                    .filter(|name| filter.is_empty() || name.to_lowercase().contains(&filter))
                    .cloned()
                    .collect();
                if t("settings-system-font").to_lowercase().contains(&filter) {
                    fonts.insert(0, SYSTEM_FONT.to_owned());
                }
                if fonts.is_empty() {
                    return notice(if names.is_empty() {
                        "font-none"
                    } else {
                        "font-no-match"
                    });
                }
                let scroll = ListScrollHandle::new();
                let count = fonts.len();
                div()
                    .relative()
                    .h(px(count.min(8) as f32 * 32.))
                    .child(
                        uniform_list(fonts, px(32.), move |family| {
                            component(move |cx| {
                                let checked =
                                    cx.read(app.state).ok().is_some_and(|s| active(s, &family));
                                font_item(app, cx, family, checked, choose)
                            })
                        })
                        .scroll_handle(&scroll)
                        .w_full()
                        .h_full(),
                    )
                    .when(count > 8, |list| {
                        list.child(
                            ThemedScrollbar::for_list(&scroll)
                                .variant("thin")
                                .overlay_vertical(px(4.), px(4.), px(1.)),
                        )
                    })
            }))
        })
        .child(
            row()
                .border_t(px(1.))
                .border_color(alpha(c.text, 20))
                .pt(px(6.))
                .text_size(px(11.))
                .child(text(summary).text_color(c.muted).flex_1())
                .when_some(scan_label, |row, label| {
                    row.child(
                        center()
                            .h(px(24.))
                            .cursor_pointer()
                            .disabled(status.map(|s| *s == Scan::Scanning))
                            .text_color(c.accent)
                            .child(text(t(label)))
                            .on_click(move |cx| scan(app, cx, status)),
                    )
                }),
        )
}

pub(super) fn font(app: App, cx: &mut Context<'_>) -> Div {
    let c = app.colors;
    let current = app
        .state
        .derived(cx, |s| {
            let b = &s.editor()?.selected_text()?.editor;
            (!b.mixed(TextProperty::Family)).then(|| b.effective_style().family.clone())
        })
        .expect("font family");
    let label = current.map(|name| {
        SharedString::from(
            name.as_deref()
                .map(family_name)
                .unwrap_or_else(|| t("font-mixed"))
                .to_owned(),
        )
    });
    let family = current.map(|name| match name.as_deref() {
        None | Some(SYSTEM_FONT) => FontFamily::default(),
        Some(name) => crate::canvas::typography::font_family(name),
    });
    menu_button(
        app,
        Menu::Font,
        field::frame(app, cx)
            .px(px(9.))
            .gap(px(6.))
            .child(text(label).font_family(family).truncate().flex_1())
            .child(icon(icons::CHEVRON_DOWN, 14.).text_color(c.muted)),
    )
}
