use super::{pagination, spaces};
use crate::{
    app::App,
    home::{
        Section, sort,
        workspace::{self, PHONE_RAIL},
    },
    ui::{button, center, icon, row, show},
};
use rovar_i18n::t;
use solor::{Context, Div, SharedString, Styled, component, div, px, rgba, text};
use solor_widgets::{
    IconSource, NavigationBar, NavigationBarItem, NavigationRail, NavigationRailItem,
};

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Home,
    Workspace,
    Settings,
}

const TABS: [(Tab, &str, &str); 3] = [
    (Tab::Home, "house", "phone-home"),
    (Tab::Workspace, "folder", "phone-workspace"),
    (Tab::Settings, "settings", "settings"),
];

const BAR_HEIGHT: f32 = 72.;
const BORDER: f32 = 1.;
const TITLE_HEIGHT: f32 = 48.;
const SHORTCUT_HEIGHT: f32 = 54.;
const SHORTCUT_GAP: f32 = 12.;

#[cfg(target_os = "android")]
pub(in crate::home) fn search_overlap(
    app: App,
    cx: &mut Context<'_>,
    wide: bool,
) -> solor::Signal<solor::Pixels> {
    let insets = solor_widgets::resolve_window_insets(cx, None);
    let below = px(if wide { 0. } else { BAR_HEIGHT + BORDER });
    cx.derived(move |r| {
        if !*r.read(app.home.searching)? {
            return Ok(px(0.));
        }
        Ok(crate::app::insets::keyboard_overlap(r.read(insets)?).saturating_sub(below))
    })
    .expect("search keyboard overlap")
}

pub(crate) fn navigation(app: App, cx: &mut Context<'_>, body: Div, wide: bool) -> Div {
    let c = app.colors;
    let files = app.home;
    // The widgets write the selected tab before invoking on_change. Keep the
    // actual folder intact until navigation has saved its page and offset.
    let selected = cx
        .derived(move |r| {
            Ok(if r.read(files.settings_origin)?.is_some() {
                Tab::Settings
            } else if matches!(r.read(files.section)?, Section::Files(_)) {
                Tab::Workspace
            } else {
                Tab::Home
            })
        })
        .expect("phone library tab");
    let switch = move |&tab: &Tab, cx: &mut Context<'_>| {
        let current = *cx.read(files.section)?;
        match tab {
            Tab::Settings => app.settings(cx, crate::settings::Section::General),
            Tab::Workspace if !matches!(current, Section::Files(_)) => {
                files.navigate(app, cx, Section::ROOT)
            }
            Tab::Home if current != Section::Recent => files.navigate(app, cx, Section::Recent),
            _ => files.resume_library(cx),
        }
    };
    let body = div()
        .flex_1()
        .min_w(px(0.))
        .min_h(px(0.))
        .items_stretch()
        .child(body.display(files.settings_origin.map(|origin| show(origin.is_none()))))
        .child_match(files.settings_origin, move |origin| {
            origin.map(|_| app.phone_settings_tab(wide))
        });
    let root = div().flex_1().min_h(px(0.)).items_stretch().bg(c.panel);
    if wide {
        let items = TABS.map(|(s, glyph, label)| {
            NavigationRailItem::new(s, t(label)).icon(IconSource::svg(glyph))
        });
        let rail = NavigationRail::new(selected, items)
            .header(spaces::trigger(app, cx, true))
            .style_with(move |s| {
                s.width = px(PHONE_RAIL);
                s.padding = px(6.);
                s.gap = px(5.);
                s.radius = px(0.);
                s.border_width = px(0.);
                s.bg = c.panel.into();
            })
            .item_style_with(move |s, state| {
                s.height = px(48.);
                s.padding_x = px(8.);
                s.gap = px(6.);
                s.radius = px(24.);
                s.indicator_active = state.selected;
                s.indicator_bg = c.selected.into();
                s.fg = if state.selected {
                    c.on_selected
                } else {
                    c.muted
                };
                s.font_size = px(13.);
                s.font_weight = if state.selected { 650 } else { 500 };
            })
            .on_change(switch);
        return root
            .flex_row()
            .child(
                div()
                    .w(px(PHONE_RAIL))
                    .flex_shrink(0.)
                    .overflow_y_scroll()
                    .child(rail),
            )
            .child(body);
    }

    let items = TABS
        .map(|(s, glyph, label)| NavigationBarItem::new(s, t(label)).icon(IconSource::svg(glyph)));
    let bar = NavigationBar::new(selected, items)
        .style_with(move |s| {
            s.height = px(BAR_HEIGHT);
            s.radius = px(0.);
            s.bg = c.panel.into();
            s.sliding_indicator = false;
            s.border_width = px(0.);
        })
        .item_style_with(move |s, state| {
            s.bg = rgba(0).into();
            s.padding_y = px(0.);
            s.gap = px(4.);
            s.font_size = px(12.);
            s.font_weight = if state.selected { 650 } else { 500 };
            s.fg = if state.selected { c.text } else { c.muted };
            s.icon_color = if state.selected {
                c.on_selected
            } else {
                c.muted
            };
            s.indicator_width = px(62.);
            s.indicator_height = px(32.);
            s.indicator_radius = px(16.);
            s.indicator_active = state.selected;
            s.indicator_bg = c.selected.into();
        })
        .on_change(switch);
    root.child(body).child(
        div()
            .flex_shrink(0.)
            .items_stretch()
            .border_t(px(BORDER))
            .border_color(c.border)
            .child(bar),
    )
}

fn brand() -> Div {
    row()
        .flex_1()
        .h(px(48.))
        .gap(px(10.))
        .child(solor::svg("rovar-mark").size(px(30.)).preserve_colors())
        .child(text("Rovar").font_weight(650).text_size(px(21.)))
}

fn shortcuts(app: App, wide: bool) -> Div {
    let c = app.colors;
    let action = |glyph, label, primary| {
        center()
            .h(px(if wide { 44. } else { SHORTCUT_HEIGHT }))
            .rounded(px(if wide { 22. } else { 16. }))
            .label(t(label))
            .gap(px(8.))
            .cursor_pointer()
            .bg(if primary { c.accent } else { c.selected })
            .text_color(if primary { c.on_accent } else { c.on_selected })
            .child(icon(glyph, 20.))
            .when(wide, |r| r.w(px(44.)))
            .when(!wide, |r| {
                r.flex_1()
                    .flex_grow(if primary { 0.9 } else { 1.1 })
                    .min_w(px(0.))
                    .child(
                        text(t(label))
                            .font_weight(600)
                            .text_size(px(14.))
                            .truncate(),
                    )
            })
    };
    row()
        .gap(px(if wide { 6. } else { 12. }))
        .child(action("folder-open", "phone-open", true).on_click(move |cx| app.choose_file(cx)))
        .child(
            action("play", "home-from-frames", false)
                .on_click(move |cx| app.home.navigate(app, cx, Section::Frames)),
        )
}

fn heading(app: App, cx: &mut Context<'_>, section: Section, wide: bool) -> Div {
    let c = app.colors;
    let files = app.home;
    let mut title =
        row()
            .min_w(px(0.))
            .flex_1()
            .gap(px(9.))
            .when(section == Section::Frames, |r| {
                r.child(
                    button(cx, c, "arrow-left", 21.)
                        .size(px(44.))
                        .label(t("phone-home"))
                        .on_click(move |cx| files.back(app, cx).map(|_| ())),
                )
            });
    if section.folder().is_some() {
        title = title.child(workspace::breadcrumbs(app, cx, true));
    } else {
        let label = match section {
            Section::Recent => "home-recent",
            Section::Files(_) => "my-files",
            Section::Frames => "home-from-frames",
        };
        title = title
            .child(
                text(t(label))
                    .min_w(px(0.))
                    .text_size(px(if wide { 18. } else { 22. }))
                    .font_weight(650)
                    .truncate(),
            )
            .child(
                text(files.total.map(|n| SharedString::from(n.to_string())))
                    .display(files.total.map(move |n| show(*n > 0 && !wide)))
                    .text_size(px(14.))
                    .text_color(c.muted),
            );
    }
    let actions = row().when(matches!(section, Section::Files(_)), |r| {
        r.child(
            button(cx, c, "folder-open", 20.)
                .size(px(44.))
                .rounded(px(22.))
                .label(t("open-document"))
                .on_click(move |cx| app.choose_file(cx)),
        )
        .child(
            button(cx, c, "folder-plus", 20.)
                .size(px(44.))
                .label(t("folder-new"))
                .on_click(move |cx| files.prompts.create(app, cx)),
        )
        .child(sort::phone_button(app, cx, wide))
    });
    row().h(px(TITLE_HEIGHT)).child(title).child(actions)
}

// In portrait only the first row is pinned. The title and shortcuts scroll
// with the results, leaving room for them above even a tall keyboard.
pub(in crate::home) fn heading_height(section: Section) -> f32 {
    match section {
        Section::Recent => TITLE_HEIGHT + SHORTCUT_HEIGHT + SHORTCUT_GAP * 2.,
        Section::Files(_) => TITLE_HEIGHT + 8.,
        Section::Frames => 0.,
    }
}

pub(in crate::home) fn list_heading(app: App, cx: &mut Context<'_>, section: Section) -> Div {
    div()
        .items_stretch()
        .flex_shrink(0.)
        .h(px(heading_height(section)))
        .when(section == Section::Recent, |d| {
            d.pt(px(4.))
                .gap(px(SHORTCUT_GAP))
                .child(shortcuts(app, false))
        })
        .child(heading(app, cx, section, false))
}

pub(in crate::home) fn header(app: App, cx: &mut Context<'_>, section: Section, wide: bool) -> Div {
    let c = app.colors;
    let files = app.home;
    let search = button(cx, c, "search", 21.)
        .size(px(44.))
        .label(t("home-search-library"))
        .on_click(move |cx| cx.set(files.searching, true));
    let normal = if wide || section == Section::Frames {
        heading(app, cx, section, wide)
            .when(section == Section::Recent, |r| {
                r.child(shortcuts(app, true))
            })
            .child(search)
    } else if section == Section::Recent {
        row().child(brand()).child(search)
    } else {
        row().child(spaces::trigger(app, cx, false)).child(search)
    };
    let height = if !wide && matches!(section, Section::Files(_)) {
        44.
    } else {
        48.
    };
    row()
        .h(px(height))
        .child(
            normal
                .flex_1()
                .min_w(px(0.))
                .display(files.searching.map(|&on| show(!on))),
        )
        .child_match(files.searching, move |&active| {
            active.then(|| {
                component(move |cx| {
                    row()
                        .flex_1()
                        .min_w(px(0.))
                        .h(px(height))
                        .gap(px(4.))
                        .child(
                            button(cx, c, "arrow-left", 21.)
                                .size(px(44.))
                                .label(t("cancel"))
                                .on_click(move |cx| files.back(app, cx).map(|_| ())),
                        )
                        .child(workspace::search(app, cx).flex_1())
                })
            })
        })
        .when(wide, |r| r.child(pagination(app, cx, None)))
}
