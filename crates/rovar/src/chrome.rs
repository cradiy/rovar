use crate::{
    app::{App, records},
    home,
    ui::{Menu, Palette, alpha, button, center, icon, menu_button, row},
};
use rovar_i18n::t;
use solor::{
    Context, Div, Instant, ScrollHandle, SharedString, Signal, Styled, div,
    layout::{Origin, Size},
    pointer::ScrollDelta,
    px, rgba, svg, text,
};
use solor_platform::WindowHandle;
use solor_widgets::{IconSource, TabStrip, TitleBar, TitleBarWindowControls, WidgetIcons};
use std::{cell::Cell, path::PathBuf, time::Duration};

pub const HEIGHT: f32 = 46.;
const TAB_MIN: f32 = 118.;
const GAP: f32 = 1.;
const ADD: f32 = 28.;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Compact,
    Hidden,
    System,
}

impl Mode {
    pub fn from_config(config: &serde_json::Value) -> Self {
        if cfg!(any(target_family = "wasm", target_os = "android")) {
            return Self::Hidden;
        }
        if !cfg!(target_os = "linux") {
            return Self::Compact;
        }
        match config["titlebar"]
            .as_str()
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            Some("hide" | "hidden" | "none") => Self::Hidden,
            Some("system" | "native") => Self::System,
            Some(_) => Self::Compact,
            None => match std::env::var("XDG_CURRENT_DESKTOP").as_deref() {
                Ok("niri" | "Hyprland") => Self::Hidden,
                Ok("GNOME") => Self::Compact,
                _ => Self::System,
            },
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Compact => "compact",
            Self::Hidden => "hide",
            Self::System => "system",
        }
    }
}

#[derive(Clone)]
pub struct Frame {
    pub window: WindowHandle,
    pub mode: Mode,
}

impl Frame {
    pub fn bar(&self, c: Palette, center: Div) -> TitleBar {
        let windows = cfg!(target_os = "windows");
        TitleBar::new()
            .window(self.window.clone())
            .window_controls(match self.mode {
                Mode::Compact => TitleBarWindowControls::Always,
                Mode::Hidden | Mode::System => TitleBarWindowControls::Hidden,
            })
            .top_resize_edge(true)
            .flex_shrink(0.)
            .icons(
                WidgetIcons::default()
                    .window_minimize(IconSource::svg("minus"))
                    .window_maximize(IconSource::svg("square"))
                    .window_restore(IconSource::svg("copy"))
                    .window_close(IconSource::svg("x")),
            )
            .style_with(move |s| {
                s.height = px(HEIGHT);
                s.border_width = px(1.);
                s.border_color = alpha(c.text, 13);
                s.bg = c.workspace.into();
                s.padding_left = px(0.);
                s.padding_right = px(0.);
                s.center_padding_x = px(0.);
                s.gap = px(0.);
                s.controls_gap = px(if windows { 0. } else { 6. });
                s.controls_padding_x = px(if windows { 0. } else { 10. });
                for (button, close) in [(&mut s.control_button, false), (&mut s.close_button, true)]
                {
                    button.width = px(if windows { 46. } else { 24. });
                    button.height = px(if windows { HEIGHT } else { 24. });
                    button.radius = px(if windows { 0. } else { 12. });
                    button.fg_rest = c.muted;
                    button.fg_hover = c.text;
                    button.fg_pressed = c.text;
                    button.bg_rest = alpha(c.text, if windows { 0 } else { 14 }).into();
                    button.bg_hover = if close {
                        alpha(c.danger, if windows { 255 } else { 204 })
                    } else {
                        alpha(c.text, if windows { 24 } else { 34 })
                    }
                    .into();
                    button.bg_pressed = button.bg_hover.clone();
                }
            })
            .center(center.w_full().h_full())
    }
}

pub fn language_button(app: App) -> Div {
    menu_button(
        app,
        Menu::Language,
        row()
            .h(px(if app.home.mobile() { 42. } else { 30. }))
            .px(px(8.))
            .gap(px(8.))
            .child(icon("languages", 16.))
            .child(icon("chevron-down", 12.)),
    )
}

fn tab_marker(app: App, index: Signal<usize>, cx: &mut Context<'_>) -> solor::Label {
    let c = app.colors;
    let mark = cx
        .derived(move |r| {
            let tab = r.read(app.state)?.tabs.get(*r.read(index)?);
            Ok(match tab {
                Some(t) if t.error.is_some() => ("!", c.danger),
                Some(t) if t.saving || t.dirty() => ("·", c.accent),
                _ => ("", c.accent),
            })
        })
        .expect("document save status");
    text(mark.map(|(label, _)| SharedString::from(*label)))
        .text_color(mark.map(|(_, color)| *color))
        .display(mark.map(|(label, _)| crate::ui::show(!label.is_empty())))
}

pub fn titlebar(app: App, cx: &mut Context<'_>) -> Div {
    let c = app.colors;
    let touch = app.home.mobile();
    let tab_min = if touch { 152. } else { TAB_MIN };
    let tab_height = if touch { 42. } else { 39. };
    let add = if touch { 42. } else { ADD };
    let tabs = app.headers;
    let logo_hover = cx.signal(false);
    let home_hover = cx.signal(false);
    let active = cx
        .derived(move |r| {
            let Some(index) = r.read(app.state)?.active else {
                return Ok(None);
            };
            let Some(&item) = tabs.read_items(r)?.get(index) else {
                return Ok(None);
            };
            Ok(Some(r.read(item)?.id.clone()))
        })
        .expect("active tab");
    let count = cx
        .derived(move |r| Ok(tabs.read_items(r)?.len()))
        .expect("tabs");
    let last = Cell::new(None);
    let strip = TabStrip::new(tabs)
        .min_w(count.map(move |n| px(*n as f32 * (tab_min + GAP) + add)))
        .active(active)
        .on_select(move |id, cx| {
            let now = Instant::now();
            let double = last
                .replace(Some((id.clone(), now)))
                .is_some_and(|(prev, time)| {
                    prev == *id && now.duration_since(time) < Duration::from_millis(400)
                });
            if double && cx.read(active)?.as_ref() == Some(id) {
                last.set(None);
                return app
                    .records
                    .begin_rename(app, std::path::Path::new(id.as_str()), cx);
            }
            let index = cx
                .read(app.state)?
                .tabs
                .iter()
                .position(|tab| tab.file.path.to_string_lossy() == id.as_str());
            app.select_tab(cx, index)
        })
        .on_reorder(move |from, to, cx| {
            tabs.move_item(from, to, cx)?;
            cx.update_in_place(app.state, |studio| studio.reorder(from, to))
        })
        .on_close(move |id, cx| app.close(cx, std::path::Path::new(id.as_str())))
        .on_add(move |cx| app.new_tab(cx))
        .render_tab(move |item, state, cx| {
            let header = tabs
                .item(*cx.read(state.index).expect("tab position"), cx)
                .expect("tab header");
            let path = PathBuf::from(item.id.as_str());
            let close_path = path.clone();
            let body = row()
                .w(state.width)
                .h(px(tab_height))
                .pl(px(12.))
                .pr(px(if touch { 4. } else { 12. }))
                .gap(px(8.))
                .text_color(
                    state
                        .selected
                        .map(move |active| if *active { c.text } else { c.muted }),
                )
                .child(icon("pen-tool", 13.))
                .child(
                    div().flex_1().min_w(px(0.)).child(
                        text(header.map(|h| h.title.clone()))
                            .text_size(px(if touch { 13. } else { 12. }))
                            .truncate(),
                    ),
                )
                .child(tab_marker(app, state.index, cx))
                .child(
                    button(cx, c, "x", if touch { 15. } else { 12. })
                        .size(px(if touch { 36. } else { 20. }))
                        .label(t("close"))
                        .rounded(px(4.))
                        .on_pointer_down(|_, _| Ok(()))
                        .on_click(move |cx| app.close(cx, &close_path)),
                );
            records::menu(app, body, path, records::Source::Tab)
        })
        .hover_preview_delay(Duration::from_millis(420))
        .render_preview(move |tab, cx| home::tab_preview(app, cx, tab.id.as_str()))
        .middle_click_close(true)
        .reorderable(true)
        .min_tab_width(px(tab_min))
        .max_tab_width(px(224.))
        .chrome_wings(true)
        .style_with(move |s| {
            s.root_bg = rgba(0).into();
            s.height = px(tab_height);
            s.tab_height = px(tab_height);
            s.root_gap = px(GAP);
            s.track_gap = px(GAP);
            s.track_padding_x = px(0.);
            s.root_padding_x = px(0.);
            s.tab_radius = px(8.);
            s.tab_rest.bg = rgba(0).into();
            s.tab_rest.fg = c.muted;
            s.tab_selected.bg = c.hover.into();
            s.tab_selected.fg = c.text;
            s.tab_hover.bg = c.panel.into();
            s.tab_hover.fg = c.muted;
            s.add_size = px(add);
            s.add_radius = px(6.);
            s.add_rest.fg = c.text;
            s.add_rest.bg = rgba(0).into();
            s.add_hover.fg = c.text;
            s.add_hover.bg = c.selected.into();
            s.divider_width = px(0.);
            s.preview_width = px(302.);
            s.preview_radius = px(12.);
            s.preview_bg = c.surface.into();
            s.preview_border_color = c.border;
        });
    #[cfg(any(target_os = "linux", target_os = "macos", windows))]
    let strip = {
        let window = cx.read(app.state).expect("workspace").window.clone();
        window.bind_tabs(app, cx, strip)
    };
    let (track, metrics) = ScrollHandle::with_metrics_signal(cx);
    let reveal = cx
        .derived(move |r| {
            Ok((
                r.read(app.state)?.active,
                *r.read(count)?,
                r.read(metrics)?.map(|m| m.viewport.width),
            ))
        })
        .expect("selected tab and strip width");
    // The strip only overflows at its minimum tab width. Reveal the trailing
    // add button together with the last tab, even before its slot is mounted.
    let scroll = track.clone();
    cx.subscribe(reveal, move |&(index, count, _)| {
        if let Some(index) = index.filter(|&i| i < count)
            && let Err(error) = scroll.scroll_to_reveal(
                Origin {
                    x: px(index as f32 * (tab_min + GAP)),
                    y: px(0.),
                },
                Size {
                    width: px(if index + 1 == count {
                        tab_min + GAP + add
                    } else {
                        tab_min
                    }),
                    height: px(1.),
                },
            )
        {
            log::warn!("Could not reveal selected tab: {error}");
        }
    })
    .expect("reveal selected tab");
    let home_background = cx
        .derived(move |r| {
            Ok(if r.read(active)?.is_none() {
                c.selected
            } else if *r.read(home_hover)? {
                alpha(c.text, 8)
            } else {
                rgba(0)
            })
        })
        .expect("home tab background");
    let home = center()
        .rounded(px(8.))
        .h(px(32.))
        .w(px(36.))
        .when(touch, |b| b.size(px(42.)))
        .label(t("home-title"))
        .flex_shrink(0.)
        .cursor_pointer()
        .bg(home_background)
        .on_hover(move |over, cx| cx.set(home_hover, over))
        .text_color(active.map(move |a| if a.is_none() { c.accent } else { c.muted }))
        .child(icon("house", 17.))
        .on_click(move |cx| app.select_tab(cx, None));
    row()
        .pl(px(10.))
        .pr(px(10.))
        .gap(px(6.))
        .child(menu_button(
            app,
            Menu::Application,
            center()
                .size(px(if touch { 42. } else { 32. }))
                .flex_shrink(0.)
                .rounded(px(8.))
                .bg(logo_hover.map(move |over| if *over { alpha(c.text, 8) } else { rgba(0) }))
                .on_hover(move |over, cx| cx.set(logo_hover, over))
                .child(svg("rovar-mark").w(px(26.)).h(px(25.)).preserve_colors()),
        ))
        .child(home)
        .child(
            div()
                .min_w(px(0.))
                .flex_1()
                .ml(px(2.))
                .mt(px(if touch { 4. } else { 8. }))
                .overflow_x_auto()
                .scrollbar_width(px(0.))
                .track_scroll(&track)
                .on_scroll(move |event, cx| {
                    if event.pointer.sample.modifiers.control {
                        cx.stop_propagation();
                        return Ok(());
                    }
                    if event.delta.x == px(0.) {
                        track.scroll_by(ScrollDelta {
                            x: event.delta.y,
                            y: px(0.),
                        })?;
                        cx.stop_propagation();
                    }
                    Ok(())
                })
                .window_drag_region()
                .child(strip),
        )
        .child({
            let action = |cx: &mut Context<'_>, redo| {
                button(
                    cx,
                    c,
                    if redo { "redo-2" } else { "undo-2" },
                    if touch { 18. } else { 14. },
                )
                .label(t(if redo { "redo" } else { "undo" }))
                .when(touch, |b| b.size(px(42.)))
                .text_color(app.state.map(move |s| {
                    let cmd = if redo {
                        crate::canvas::Edit::Redo
                    } else {
                        crate::canvas::Edit::Undo
                    };
                    if cmd.enabled(s) { c.text } else { c.muted }
                }))
                .on_click(move |cx| app.history(cx, redo))
            };
            // Keep the tab track the same width when the editor actions appear.
            row()
                .w(px(191.))
                .gap(px(4.))
                .child(div().flex_1().h_full().window_drag_region())
                .child(
                    row()
                        .display(active.map(|a| crate::ui::show(a.is_some())))
                        .gap(px(4.))
                        .child(crate::servers::badge(app, cx))
                        .child(action(cx, false))
                        .child(action(cx, true)),
                )
                .child(language_button(app))
        })
}
