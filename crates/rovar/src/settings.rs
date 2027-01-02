use crate::{
    app::App,
    chrome::{Frame, Mode},
    inspector::{field, typography},
    ui::{self, Menu, Palette, alpha, center, icon, icons, row},
};
use rovar_core::text::SYSTEM_FONT;
use rovar_i18n::{Language, t};
use solor::{Context, Div, Styled, component, div, percent, px, rgba, text};
use solor_platform::ColorScheme;
use solor_widgets::SelectOption;

#[cfg(any(unix, windows))]
mod skill;
#[cfg(any(unix, windows))]
mod updates;
#[cfg(any(unix, windows))]
pub use updates::Updates;

#[derive(Clone, Copy, PartialEq)]
pub enum Section {
    General,
    Appearance,
    #[cfg(any(unix, windows))]
    Ai,
    About,
}

impl Section {
    fn labels(self) -> (solor::EmbeddedSvg, &'static str, &'static str) {
        match self {
            Self::General => (
                icons::SETTINGS_2,
                "settings-general",
                "settings-general-description",
            ),
            Self::Appearance => (
                icons::PALETTE,
                "settings-appearance",
                "settings-appearance-description",
            ),
            #[cfg(any(unix, windows))]
            Self::Ai => (
                icons::SPARKLES,
                "settings-skill-title",
                "settings-ai-description",
            ),
            Self::About => (icons::INFO, "settings-about", "settings-about-description"),
        }
    }
}

pub fn dark_theme(config: &serde_json::Value, system: Option<ColorScheme>) -> bool {
    match config["theme"].as_str() {
        Some("dark") => true,
        Some("light") => false,
        _ => system == Some(ColorScheme::Dark),
    }
}

pub fn font(config: &serde_json::Value) -> &str {
    if cfg!(target_os = "linux") {
        config["ui_font"]
            .as_str()
            .filter(|s| !s.is_empty())
            .unwrap_or(SYSTEM_FONT)
    } else {
        SYSTEM_FONT
    }
}

fn card(c: Palette) -> Div {
    div()
        .items_stretch()
        .flex_shrink(0.)
        .p(px(22.))
        .rounded(px(14.))
        .bg(c.panel)
        .border(px(1.))
        .border_color(alpha(c.text, 15))
}

#[cfg(any(unix, windows))]
fn action(
    cx: &mut Context<'_>,
    c: Palette,
    primary: impl Into<solor::style::Property<bool>>,
) -> Div {
    let hover = cx.signal(false);
    let primary = primary.into();
    let state = cx
        .derived(move |r| Ok((r.read_prop(&primary)?, *r.read(hover)?)))
        .expect("settings action");
    center()
        .h(px(34.))
        .px(px(14.))
        .gap(px(7.))
        .flex_shrink(0.)
        .rounded(px(8.))
        .cursor_pointer()
        .on_hover(move |over, cx| cx.set(hover, over))
        .bg(state.map(move |(primary, over)| {
            if *over {
                c.hover
            } else if *primary {
                c.selected
            } else {
                c.input
            }
        }))
        .text_color(state.map(move |(primary, _)| if *primary { c.accent } else { c.text }))
}

#[cfg(any(unix, windows))]
fn footer(c: Palette) -> Div {
    row()
        .justify_between()
        .gap(px(16.))
        .pt(px(22.))
        .border_t(px(1.))
        .border_color(c.border)
}

fn choice(
    app: App,
    label: &'static str,
    key: &'static str,
    value: &str,
    options: impl IntoIterator<Item = SelectOption>,
) -> Div {
    #[cfg(any(target_os = "android", target_family = "wasm"))]
    if app.home.is_phone() {
        let value = value.to_owned();
        let options = options.into_iter().collect::<Vec<_>>();
        return div().items_stretch().child(component(move |cx| {
            phone_choice(app, cx, label, key, &value, options)
        }));
    }
    let touch = app.home.mobile();
    let field = field::select(app, value, options)
        .style_with_cx(move |style, _, _| {
            style.height = px(if touch { 46. } else { 34. });
            style.radius = px(if touch { 10. } else { 6. });
            if touch {
                style.font_size = px(15.);
                style.padding_x = px(13.);
            }
            Ok(())
        })
        .on_change(move |value, cx| apply_choice(app, cx, key, value.as_str()));
    row()
        .justify_between()
        .gap(px(20.))
        .child(text(t(label)))
        .child(
            div()
                .w(px(230.))
                .when(touch, |d| d.max_w(percent(62.)))
                .child(field),
        )
}

fn apply_choice(app: App, cx: &mut Context<'_>, key: &str, value: &str) -> anyhow::Result<()> {
    if key == "language"
        && let Some(lang) = Language::available().into_iter().find(|l| l.id() == value)
    {
        rovar_i18n::set_language(lang);
    }
    app.preference(cx, key, value)
}

#[cfg(any(target_os = "android", target_family = "wasm"))]
fn phone_row(
    c: Palette,
    glyph: solor::EmbeddedSvg,
    label: &'static str,
    value: impl Into<solor::TextContent>,
) -> Div {
    row()
        .h(px(66.))
        .px(px(12.))
        .gap(px(13.))
        .rounded(px(14.))
        .cursor_pointer()
        .child(icon(glyph, 21.).text_color(c.accent))
        .child(text(t(label)).text_size(px(16.)).font_weight(550))
        .child(
            div().flex_1().min_w(px(0.)).items_end().child(
                text(value)
                    .text_size(px(14.))
                    .text_color(c.muted)
                    .truncate(),
            ),
        )
        .child(icon(icons::CHEVRON_RIGHT, 17.).text_color(c.muted))
}

#[cfg(any(target_os = "android", target_family = "wasm"))]
fn phone_choice(
    app: App,
    cx: &mut Context<'_>,
    label: &'static str,
    key: &'static str,
    value: &str,
    options: Vec<SelectOption>,
) -> Div {
    use crate::home::phone::{sheet, sheet_list, sheet_option};
    let c = app.colors;
    let glyph = if key == "language" {
        icons::LANGUAGES
    } else {
        icons::PALETTE
    };
    let selected = options
        .iter()
        .position(|o| o.value.as_str() == value)
        .unwrap_or(0);
    let open = cx.signal(false);
    let trigger = phone_row(c, glyph, label, options[selected].label.clone())
        .on_click(move |cx| cx.set(open, true));
    div()
        .items_stretch()
        .child(trigger)
        .child(sheet(app, open).content(move |_| {
            let mut list = sheet_list(app, t(label));
            for (index, option) in options.iter().enumerate() {
                let title = option.label.clone();
                let value = option.value.clone();
                list = list.child(sheet_option(app, glyph, title, index == selected).on_click(
                    move |cx| {
                        cx.set(open, false)?;
                        apply_choice(app, cx, key, value.as_str())
                    },
                ));
            }
            list
        }))
}

fn language(app: App) -> Div {
    choice(
        app,
        "language",
        "language",
        rovar_i18n::preference().id(),
        Language::available()
            .into_iter()
            .map(|lang| SelectOption::new(lang.id(), lang.label())),
    )
}

fn theme(app: App, config: &serde_json::Value) -> Div {
    choice(
        app,
        "settings-theme",
        "theme",
        config["theme"].as_str().unwrap_or("system"),
        [
            ("system", "theme-system"),
            ("light", "theme-light"),
            ("dark", "theme-dark"),
        ]
        .map(|(value, key)| SelectOption::new(value, t(key))),
    )
}

fn appearance(app: App, cx: &mut Context<'_>, window_mode: Mode) -> Div {
    let c = app.colors;
    let shared = cx
        .read(app.state)
        .expect("preferences")
        .library
        .config
        .clone();
    let config = &shared.borrow();
    let mut content = div()
        .items_stretch()
        .gap(px(28.))
        .child(card(c).child(theme(app, config)));
    if cfg!(target_os = "linux") {
        let family = typography::family_name(font(config)).to_owned();
        let mode = Mode::from_config(config);
        let pending = mode != window_mode;
        let field = ui::input_frame(app, cx)
            .px(px(9.))
            .h(px(32.))
            .gap(px(8.))
            .child(text(family).flex_1().truncate())
            .child(icon(icons::CHEVRON_DOWN, 12.).text_color(c.muted));
        content = content
            .child(
                card(c)
                    .gap(px(10.))
                    .child(
                        row()
                            .justify_between()
                            .child(text(t("settings-ui-font")))
                            .child(
                                center()
                                    .text_size(px(11.))
                                    .text_color(c.accent)
                                    .cursor_pointer()
                                    .child(text(t("settings-use-system-font")))
                                    .on_click(move |cx| app.preference(cx, "ui_font", SYSTEM_FONT)),
                            ),
                    )
                    .child(ui::menu_button(app, Menu::InterfaceFont, field))
                    .child(
                        div()
                            .px(px(14.))
                            .h(px(54.))
                            .rounded(px(8.))
                            .bg(c.workspace)
                            .justify_center()
                            .text_size(px(16.))
                            .child(text(t("settings-font-preview"))),
                    ),
            )
            .child(
                card(c)
                    .gap(px(8.))
                    .child(choice(
                        app,
                        "settings-titlebar",
                        "titlebar",
                        mode.id(),
                        [
                            (Mode::Compact, "settings-titlebar-inline"),
                            (Mode::Hidden, "settings-titlebar-hidden"),
                            (Mode::System, "settings-titlebar-system"),
                        ]
                        .map(|(value, label)| SelectOption::new(value.id(), t(label))),
                    ))
                    .child(
                        text(t(if pending {
                            "settings-restart-pending"
                        } else {
                            "settings-titlebar-hint"
                        }))
                        .text_size(px(11.))
                        .text_color(if pending {
                            c.accent
                        } else {
                            c.muted
                        }),
                    ),
            );
    }
    content
}

fn about(app: App) -> Div {
    let c = app.colors;
    let version = env!("CARGO_PKG_VERSION");
    let phone = app.home.is_phone();
    let (name, detail) = if phone {
        (
            text("Rovar").text_size(px(16.)).font_weight(600),
            text(version),
        )
    } else {
        (
            text(format!("Rovar {version}")),
            text(format!(
                "{} ({})",
                std::env::consts::OS,
                std::env::consts::ARCH
            )),
        )
    };
    let info = div().gap(px(5.)).child(name).child(
        detail
            .text_size(px(if phone { 13. } else { 11. }))
            .text_color(c.muted),
    );
    let info = if phone {
        card(c)
            .p(px(17.))
            .child(
                row()
                    .gap(px(13.))
                    .child(icon(icons::MARK, 36.).preserve_colors())
                    .child(info),
            )
            .child(
                text(t("settings-about-description"))
                    .mt(px(13.))
                    .text_size(px(14.))
                    .text_color(c.muted),
            )
    } else {
        card(c).child(info)
    };
    #[cfg(any(unix, windows))]
    let info = info.child(app.updates.panel(app));
    info
}

fn entry(cx: &mut Context<'_>, c: Palette, active: impl Into<solor::style::Property<bool>>) -> Div {
    let hover = cx.signal(false);
    let active = active.into();
    let state = cx
        .derived(move |r| Ok((r.read_prop(&active)?, *r.read(hover)?)))
        .expect("settings entry");
    row()
        .gap(px(10.))
        .px(px(12.))
        .h(px(40.))
        .rounded(px(9.))
        .cursor_pointer()
        .on_hover(move |v, cx| cx.set(hover, v))
        .bg(state.map(move |&(active, over)| {
            if active {
                c.selected
            } else if over {
                c.hover
            } else {
                rgba(0)
            }
        }))
        .text_color(state.map(move |&(active, over)| if active || over { c.text } else { c.muted }))
}

fn section_view(app: App, cx: &mut Context<'_>, section: Section, mode: Mode) -> Div {
    let (_, title, description) = section.labels();
    let content = match section {
        Section::General => card(app.colors).child(language(app)),
        Section::Appearance => appearance(app, cx, mode),
        #[cfg(any(unix, windows))]
        Section::Ai => skill::panel(app, cx),
        Section::About => about(app),
    };
    div()
        .flex_1()
        .min_w(px(0.))
        .overflow_y_scroll()
        .items_center()
        .px(px(28.))
        .py(px(48.))
        .child(
            div()
                .items_stretch()
                .w_full()
                .max_w(px(720.))
                .gap(px(34.))
                .flex_shrink(0.)
                .child(
                    div()
                        .gap(px(10.))
                        .child(text(t(title)).font_weight(600).text_size(px(26.)))
                        .child(text(t(description)).text_color(app.colors.muted)),
                )
                .child(content),
        )
}

#[cfg(any(target_os = "android", target_family = "wasm"))]
fn phone_preferences(app: App, cx: &Context<'_>) -> Div {
    let c = app.colors;
    let theme = theme(
        app,
        &cx.read(app.state)
            .expect("preferences")
            .library
            .config
            .borrow(),
    );
    let separator = || div().ml(px(46.)).mr(px(12.)).h(px(1.)).bg(c.border);
    div()
        .items_stretch()
        .gap(px(12.))
        .child(
            text(t("settings-general"))
                .font_weight(600)
                .text_size(px(15.))
                .text_color(c.muted),
        )
        .child(
            card(c)
                .bg(c.input)
                .p(px(6.))
                .rounded(px(18.))
                .border(px(0.))
                .child(language(app))
                .child(separator())
                .child(theme)
                .child(separator())
                .child(
                    phone_row(c, icons::INFO, "settings-about", env!("CARGO_PKG_VERSION"))
                        .on_click(move |cx| app.settings(cx, Section::About)),
                ),
        )
}

#[cfg(any(target_os = "android", target_family = "wasm"))]
pub(crate) fn phone(app: App, cx: &mut Context<'_>, wide: bool, page: Option<Section>) -> Div {
    let c = app.colors;
    let detail = page == Some(Section::About);
    let title = t(if detail { "settings-about" } else { "settings" });
    let mut bar = solor_widgets::AppBar::new(title).style_with(move |s, _| {
        s.bg = c.panel.into();
        s.padding_x = px(0.);
        s.title_color = c.text;
        s.title_size = px(if wide { 21. } else { 26. });
        s.height = px(if wide { 44. } else { 60. });
        s.title_weight = 650;
        s.border_width = px(0.);
    });
    if page.is_some() {
        bar = bar.leading(
            ui::button(cx, c, icons::ARROW_LEFT, 20.)
                .size(px(44.))
                .label(t("settings-back"))
                .on_click(move |cx| app.back(cx)),
        );
    }
    div()
        .flex_1()
        .min_h(px(0.))
        .bg(c.panel)
        .text_size(px(13.))
        .overflow_y_scroll()
        .items_center()
        .px(px(18.))
        .py(px(12.))
        .child(
            div()
                .items_stretch()
                .w_full()
                .max_w(px(540.))
                .gap(px(12.))
                .flex_shrink(0.)
                .text_size(px(15.))
                .child(bar)
                .child(if detail {
                    about(app).bg(c.input).rounded(px(18.)).border(px(0.))
                } else {
                    phone_preferences(app, cx)
                }),
        )
}

fn sections(app: App, cx: &mut Context<'_>, mode: Mode) -> Div {
    let c = app.colors;
    let active = app.settings_section;
    let mut sidebar = div()
        .items_stretch()
        .gap(px(4.))
        .w(percent(20.))
        .min_w(px(176.))
        .max_w(px(224.))
        .flex_shrink(0.)
        .border_r(px(1.))
        .border_color(alpha(c.text, 13))
        .py(px(24.))
        .px(px(16.))
        .when(!app.home.mobile(), |d| {
            d.child(
                div()
                    .px(px(12.))
                    .mb(px(22.))
                    .child(text(t("settings")).font_weight(600).text_size(px(20.))),
            )
        });
    for section in [
        Section::General,
        Section::Appearance,
        #[cfg(any(unix, windows))]
        Section::Ai,
        Section::About,
    ] {
        let (glyph, title, _) = section.labels();
        sidebar = sidebar.child(
            entry(cx, c, active.map(move |current| *current == section))
                .when(app.home.mobile(), |item| item.h(px(48.)))
                .child(icon(glyph, 16.))
                .child(text(t(title)))
                .on_click(move |cx| {
                    cx.set(app.menu, None)?;
                    cx.focus(app.focus)?;
                    cx.set(active, section)
                }),
        );
    }
    div()
        .flex_1()
        .min_h(px(0.))
        .flex_row()
        .items_stretch()
        .child(sidebar)
        .child_match(active, move |&section| {
            Some(component(move |cx| section_view(app, cx, section, mode)))
        })
}

pub fn view(app: App, cx: &mut Context<'_>, frame: &Frame, _page: Section) -> Div {
    let c = app.colors;
    let root = div()
        .w_full()
        .h_full()
        .items_stretch()
        .bg(c.workspace)
        .text_size(px(13.))
        .text_color(c.text)
        .track_focus(app.focus)
        .focusable()
        .auto_focus()
        .on_key_down(move |event, cx| {
            #[cfg(any(unix, windows))]
            if *cx.read(app.updates.open)? {
                return Ok(());
            }
            if !cx.is_default_prevented() && event.key == solor::keyboard::Key::Escape {
                if cx.read(app.menu)?.is_some() {
                    cx.set(app.menu, None)?;
                    cx.focus(app.focus)?;
                } else {
                    app.back(cx)?;
                }
                cx.prevent_default();
            }
            Ok(())
        });
    #[cfg(any(target_os = "android", target_family = "wasm"))]
    if app.home.is_phone() {
        return root
            .child(ui::error_banner(app))
            .child_match(crate::home::phone::landscape(app, cx), move |&wide| {
                Some(component(move |cx| phone(app, cx, wide, Some(_page))))
            })
            .child(ui::overlay(app));
    }
    let root = if app.home.mobile() {
        root.child(
            row()
                .h(px(56.))
                .px(px(9.))
                .gap(px(10.))
                .flex_shrink(0.)
                .bg(c.panel)
                .border_b(px(1.))
                .border_color(c.border)
                .child(
                    ui::button(cx, c, icons::ARROW_LEFT, 20.)
                        .size(px(48.))
                        .label(t("settings-back"))
                        .on_click(move |cx| app.back(cx)),
                )
                .child(text(t("settings")).font_weight(600).text_size(px(18.))),
        )
    } else {
        let back = entry(cx, c, false)
            .gap(px(8.))
            .px(px(10.))
            .h(px(32.))
            .child(icon(icons::ARROW_LEFT, 16.))
            .child(text(t("settings-back")))
            .on_click(move |cx| app.back(cx));
        root.child(frame.bar(c, row().pl(px(16.)).child(back)))
    };
    root.child(ui::error_banner(app))
        .child(sections(app, cx, frame.mode))
        .child(ui::overlay(app))
}
