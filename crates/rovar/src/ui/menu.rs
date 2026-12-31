mod choices;
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
mod native;
pub(crate) use choices::Choices;
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
pub use native::NativeMenu;

use super::{Palette, alpha, center, icon, row};
use crate::{
    app::{App, WorkspaceShortcut},
    canvas::ToolGroup,
};
use rovar_i18n::{Language, t};
use solor::{
    AnchorHandle, AnchorOptions, Context, Div, Edges, IntoElement, Overlay, OverlayAlignment,
    OverlayPlacement, ParentElement, Signal, Styled, component, div, keyboard::Key, px, rgba,
    style::Cursor, text,
};
use solor_widgets::{ContextMenu, DropdownMenu, MenuItem, MenuItemState, MenuItemStyle, MenuStyle};

const MENU_MAX_HEIGHT: f32 = 500.;
const MENU_PADDING: f32 = 5.;
const MENU_OFFSET: f32 = 4.;

fn long_press_timeout() -> std::time::Duration {
    #[cfg(target_os = "android")]
    if let Ok(ms) = solor_platform::android::with_activity(|env, _| {
        let value = env.call_static_method(
            "android/view/ViewConfiguration",
            "getLongPressTimeout",
            "()I",
            &[],
        )?;
        Ok(u64::try_from(value.i()?)?)
    }) {
        return std::time::Duration::from_millis(ms);
    }
    std::time::Duration::from_millis(500)
}

/// Share the overflow button's menu. Leave ordinary taps and scrolling to Solor.
pub(crate) fn long_press_menu(app: App, target: Div, open: Signal<bool>) -> Div {
    use solor::pointer::{TouchPanPhase, TouchPanResponse};
    use std::cell::Cell;

    if !app.home.mobile() {
        return target;
    }
    let timer = Cell::new(None::<solor::TaskHandle>);
    target.on_touch_pan(move |event, cx| {
        let opened = *cx.read(open)?;
        if event.phase == TouchPanPhase::Move && !opened {
            let dx = event.sample.position.x - event.start.x;
            let dy = event.sample.position.y - event.start.y;
            // Match Solor's touch scroll threshold in logical pixels.
            if dx.get().hypot(dy.get()) < 8. {
                return Ok(TouchPanResponse::Pending);
            }
        }
        if let Some(task) = timer.take() {
            task.cancel();
        }
        if event.phase == TouchPanPhase::Start {
            let timeout = long_press_timeout();
            timer.set(Some(cx.spawn(move |cx| async move {
                solor::sleep(timeout).await?;
                cx.set(open, true)?;
                #[cfg(target_os = "android")]
                cx.read(app.state, |s| s.window.long_press_feedback())?;
                Ok(())
            })));
            return Ok(TouchPanResponse::Pending);
        }
        Ok(if opened {
            TouchPanResponse::Claim
        } else {
            TouchPanResponse::Ignore
        })
    })
}

#[derive(Clone, Copy, PartialEq)]
pub enum ContextKind {
    Editor {
        row: solor::Pixels,
        separator: solor::Pixels,
    },
    Page,
    LibraryAsset,
    Component,
    Document,
}

impl ContextKind {
    pub fn editor(entries: usize, separators: usize) -> Self {
        // Keep common selection commands in reach. Longer menus still scroll.
        let rows = (entries - separators).max(1) as f32;
        let space = MENU_MAX_HEIGHT - 2. * (MENU_PADDING + 1.);
        let separator = ((space - rows * 20.) / separators.max(1) as f32).clamp(5., 11.);
        let row = (space - separator * separators as f32) / rows;
        Self::Editor {
            row: px(row.clamp(19., 28.)),
            separator: px(separator),
        }
    }

    pub fn wrap(
        self,
        app: App,
        target: impl IntoElement,
        items: Vec<MenuItem>,
    ) -> impl IntoElement {
        let menu = ContextMenu::new(target, items)
            .max_height(px(MENU_MAX_HEIGHT))
            .style_with(self.style(app))
            .item_style_with(self.item_style(app));
        component(move |cx| {
            let open = cx.signal(false);
            menu.open(open).decorate(move |panel, _| {
                div()
                    .pl(px(MENU_OFFSET))
                    .pt(px(MENU_OFFSET))
                    .child(self.panel(panel, open))
            })
        })
    }

    pub fn at_pointer(self, app: App, items: Vec<MenuItem>, open: Signal<bool>) -> DropdownMenu {
        // The pointer is the anchor. The canvas and virtual list stay mounted
        // while the menu contents are built from the current selection.
        DropdownMenu::custom(items, |_| div().size(px(1.)))
            .alignment(OverlayAlignment::Start)
            .gap(px(MENU_OFFSET - 1.))
            .open(open)
            .max_height(px(MENU_MAX_HEIGHT))
            .style_with(self.style(app))
            .item_style_with(self.item_style(app))
    }

    pub fn more(self, app: App, cx: &mut Context<'_>, items: &[MenuItem]) -> DropdownMenu {
        let open = cx.signal(false);
        self.more_with_open(app, cx, items, open)
    }

    pub fn more_with_open(
        self,
        app: App,
        cx: &mut Context<'_>,
        items: &[MenuItem],
        open: Signal<bool>,
    ) -> DropdownMenu {
        let touch = app.home.mobile();
        let trigger = super::button(cx, app.colors, "ellipsis", if touch { 19. } else { 16. })
            .label(t("more-actions"))
            .size(px(if touch { 44. } else { 32. }))
            .when(touch, |b| b.text_color(app.colors.muted));
        DropdownMenu::custom(items.to_vec(), move |menu| {
            trigger.on_click(move |cx| menu.toggle(cx))
        })
        .open(open)
        .alignment(OverlayAlignment::End)
        .max_height(px(MENU_MAX_HEIGHT))
        .style_with(self.style(app))
        .item_style_with(self.item_style(app))
        .decorate(move |panel, _| self.panel(panel, open))
    }

    fn radius(self) -> solor::Pixels {
        px(if self == Self::Document { 10. } else { 12. })
    }

    pub fn panel(self, panel: Div, open: Signal<bool>) -> Div {
        // Keep backdrop sampling outside the menu's entrance transform.
        div()
            .rounded(self.radius())
            .shadow(super::floating_shadow())
            .when(self != Self::Document, |d| d.backdrop_blur(px(16.)))
            .on_key_down(move |event, cx| {
                // Workspace shortcuts can switch documents without unmounting the trigger.
                if WorkspaceShortcut::from_key(event).is_some() {
                    cx.set(open, false)?;
                } else {
                    cx.prevent_default();
                }
                Ok(())
            })
            .child(panel)
    }

    pub fn item_height(self, app: App) -> solor::Pixels {
        if app.home.mobile() {
            return px(if self == Self::Document { 48. } else { 44. });
        }
        match self {
            Self::Editor { row, .. } => row,
            Self::Document => px(32.),
            _ => px(28.),
        }
    }

    fn style(self, app: App) -> impl Fn(&mut MenuStyle) {
        let c = app.colors;
        let height = self.item_height(app);
        let width = match self {
            Self::Editor { .. } => 238.,
            Self::Page => 210.,
            Self::LibraryAsset => 194.,
            Self::Component => 220.,
            Self::Document => 206.,
        };
        move |s| {
            s.min_width = px(width).into();
            if self == Self::Document {
                s.bg = c.panel.into();
                s.border_color = alpha(c.text, 32);
            } else {
                s.bg = c.glass.into();
                s.border_color = alpha(c.accent, 69);
            }
            s.padding = Edges::all(px(MENU_PADDING));
            s.gap = px(0.);
            s.radius = self.radius();
            s.border_width = px(1.);
            s.item_min_height = height;
            s.separator_height = px(1.);
            s.separator_py = match self {
                Self::Editor { separator, .. } => px((separator.get() - 1.) / 2.),
                _ => px(4.),
            };
            s.separator_color = alpha(c.accent, 40);
            s.focus_ring = Default::default();
        }
    }

    fn item_style(self, app: App) -> impl Fn(&mut MenuItemStyle, MenuItemState) {
        let c = app.colors;
        let touch = app.home.mobile();
        let height = self.item_height(app);
        move |s, state| {
            s.min_height = height;
            s.padding_y = px(0.);
            s.gap = px(10.);
            s.radius = px(6.);
            s.font_size = px(if touch { 14. } else { 12. });
            s.shortcut_font_size = px(11.);
            s.font_weight = 400;
            s.icon_size = px(if touch { 18. } else { 15. });
            if state.disabled {
                return;
            }
            s.fg = if state.destructive { c.danger } else { c.text };
            s.icon_fg = s.fg;
            s.shortcut_fg = c.muted;
            s.bg = if state.highlighted || state.hovered {
                alpha(c.accent, 40)
            } else {
                rgba(0)
            }
            .into();
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Menu {
    Application,
    Source,
    Sync,
    Language,
    Tools(ToolGroup),
    Boolean,
    BooleanTool,
    Zoom,
    Sort,
    Font,
    InterfaceFont,
    FramePresets,
    Sizing(usize),
    Export(usize),
    Picker(crate::inspector::Field),
    Styles(bool),
    Prototype(
        usize,
        rovar_core::presentation::Trigger,
        crate::inspector::PrototypePopup,
    ),
}

pub fn menu_button(app: App, menu: Menu, button: Div) -> Div {
    let anchor = AnchorHandle::new();
    let options = AnchorOptions::new().gap(px(6.)).viewport_padding(px(8.));
    let options = match menu {
        Menu::Export(_) => options.placement(OverlayPlacement::Left).gap(px(12.)),
        Menu::Zoom => options.alignment(OverlayAlignment::End).gap(px(8.)),
        Menu::Source
        | Menu::Sync
        | Menu::Language
        | Menu::Sort
        | Menu::Font
        | Menu::InterfaceFont
        | Menu::Sizing(_) => options.alignment(OverlayAlignment::End),
        Menu::Tools(group) => options
            .placement(OverlayPlacement::Above)
            .viewport_padding(px(80.))
            .alignment(if group == ToolGroup::Navigation {
                OverlayAlignment::Start
            } else {
                OverlayAlignment::End
            })
            .gap(px(14.)),
        Menu::BooleanTool => options
            .placement(OverlayPlacement::Above)
            .alignment(OverlayAlignment::End)
            .gap(px(14.)),
        _ => options,
    };
    let overlay = Overlay::new(
        app.menu.map(move |active| *active == Some(menu)),
        move || component(move |cx| popup(app, menu, cx)),
    )
    .anchored(anchor, options)
    .consume_outside_pointer(true)
    .ignore_declarer_on_outside_pointer(true)
    .on_dismiss(move |cx| cx.set(app.menu, None));
    button
        .track_anchor(anchor)
        .cursor_pointer()
        .on_click(move |cx| {
            cx.focus(app.focus)?;
            let open = *cx.read(app.menu)? != Some(menu);
            cx.set(app.menu, open.then_some(menu))
        })
        .overlay(overlay)
}

fn popup(app: App, menu: Menu, cx: &mut Context<'_>) -> Div {
    let c = app.colors;
    let mut popup = super::popup(c).p(px(6.)).w(px(188.));
    let item = |label: &str, selected: bool| {
        row()
            .rounded(px(5.))
            .px(px(8.))
            .gap(px(8.))
            .cursor_pointer()
            .child(
                center()
                    .w(px(16.))
                    .when(selected, |d| d.child(icon("check", 14.).text_color(c.text))),
            )
            .child(text(label).flex_1().min_w(px(0.)).truncate())
    };

    match menu {
        Menu::Application => application(app, cx, popup),
        Menu::Source => popup.w(px(284.)).pt(px(0.)).child_match(
            app.state.map(|s| s.source.clone()),
            move |source| {
                let selected = source.clone();
                Some(component(move |cx| source_menu(app, cx, selected)))
            },
        ),
        Menu::Sync => crate::servers::details(app, popup),
        Menu::Export(i) => crate::inspector::export::options(app, cx, i),
        Menu::FramePresets => frame_presets(app, cx, popup),
        Menu::Picker(_) | Menu::Styles(_) | Menu::Prototype(..) => unreachable!(),
        Menu::Boolean | Menu::BooleanTool => crate::inspector::boolean_menu(app, cx, popup),
        Menu::Font => crate::inspector::typography::font_menu(app, cx, popup),
        Menu::InterfaceFont => crate::inspector::typography::family_picker(
            app,
            cx,
            popup,
            |s, family| crate::settings::font(&s.library.config.borrow()) == family,
            move |name, cx| app.preference(cx, "ui_font", name),
        ),
        Menu::Language => {
            let mut choices = Choices::new(app, cx, 32., None).highlight(c.selected);
            popup = popup.w(px(192.)).px(px(4.)).rounded(px(8.));
            for lang in Language::available() {
                popup = popup.child(choices.item(
                    item(lang.label(), lang == rovar_i18n::preference()),
                    false,
                    move |cx| {
                        rovar_i18n::set_language(lang);
                        app.preference(cx, "language", lang.id())
                    },
                ));
            }
            choices.bind(popup, 4.)
        }
        Menu::Tools(group) => group.menu(app, cx, popup),
        Menu::Sizing(axis) => {
            use rovar_core::auto_layout::Mode;
            let Some(e) = cx.read(app.state).ok().and_then(|s| s.editor()) else {
                return popup;
            };
            let Some(id) = e.layout_target() else {
                return popup;
            };
            let current = e.sizing(id).mode(axis);
            let modes = [
                (Mode::Fixed, "layout-fixed"),
                (Mode::Hug, "layout-hug"),
                (Mode::Fill, "layout-fill"),
            ]
            .map(|(mode, label)| (mode, label, e.sizing_enabled(id, axis, mode)));
            let mut choices = Choices::new(app, cx, 28., None).highlight(alpha(c.accent, 40));
            popup = inspector_menu(popup, c).w(px(170.));
            for (mode, label, enabled) in modes {
                popup = popup.child(
                    choices.item(
                        row()
                            .px(px(10.))
                            .gap(px(8.))
                            .rounded(px(6.))
                            .cursor_pointer()
                            .opacity(if enabled { 1. } else { 0.4 })
                            .child(text(t(label)).flex_1().min_w(px(0.)).truncate())
                            .when(current == mode, |row| row.child(icon("check", 13.))),
                        !enabled,
                        move |cx| {
                            app.edit(cx, |e| {
                                if e.layout_target() == Some(id) {
                                    e.choose_sizing(id, axis, mode);
                                }
                            })
                        },
                    ),
                );
            }
            choices.bind(popup, 5.)
        }
        Menu::Zoom => crate::inspector::zoom::menu(app, cx, popup),
        Menu::Sort => crate::home::sort::menu(app, cx, popup),
    }
}

fn inspector_menu(popup: Div, c: Palette) -> Div {
    popup
        .px(px(5.))
        .bg(alpha(c.panel, 222))
        .backdrop_blur(px(20.))
        .border_color(alpha(c.accent, 69))
}

fn frame_presets(app: App, cx: &mut Context<'_>, popup: Div) -> Div {
    use rovar_core::frame_presets::{GROUPS, matching};
    let c = app.colors;
    let mut list = inspector_menu(popup, c).w(px(320.)).h(px(520.));
    let studio = cx.read(app.state).expect("workspace");
    let Some(editor) = studio.editor() else {
        return list;
    };
    let Some(id) = editor.layout_target() else {
        return list;
    };
    let Some(frame) = editor.board_by_id(id) else {
        return list;
    };
    let uid = frame.uid;
    let enabled = editor.layer_editable(id);
    let selected = matching([frame.rect.width, frame.rect.height]);
    let mut choices =
        Choices::new(app, cx, 28., enabled.then_some(0)).highlight(alpha(c.accent, 40));
    for (index, group) in GROUPS.iter().enumerate() {
        if index > 0 {
            list = list.child(choices.separator(div().bg(alpha(c.accent, 40))));
        }
        list = list.child(
            choices.header(
                row()
                    .px(px(10.))
                    .child(text(t(&group.label)).text_color(c.muted)),
            ),
        );
        for preset in &group.presets {
            let [width, height] = preset.dimensions();
            let checked = selected.is_some_and(|current| current.name == preset.name);
            list = list.child(
                choices.item(
                    row()
                        .px(px(10.))
                        .gap(px(8.))
                        .rounded(px(6.))
                        .cursor_pointer()
                        .child(
                            center()
                                .w(px(14.))
                                .when(checked, |d| d.child(icon("check", 13.))),
                        )
                        .child(text(preset.name.as_str()).min_w(px(0.)).flex_1().truncate())
                        .child(text(format!("{width} × {height}")).text_color(c.muted)),
                    !enabled,
                    move |cx| {
                        app.edit(cx, |e| {
                            if e.board_by_id(id).is_some_and(|b| b.uid == uid) {
                                e.apply_frame_preset(id, [width, height], e.current_checkpoint());
                            }
                        })
                    },
                ),
            );
        }
    }
    choices.bind(list, 5.)
}

pub fn shortcut_label(keys: solor::keyboard::Shortcut) -> String {
    keys.to_string().replace("Cmd+", "⌘+")
}

type MenuCommand = (
    &'static str,
    &'static str,
    Option<solor::keyboard::Shortcut>,
);

fn file_items() -> [MenuCommand; 4] {
    use solor::keyboard::Modifier::{Secondary, Shift};
    [
        ("new-document", "file-plus", Some(Key::N.with(Secondary))),
        ("open-document", "folder-open", Some(Key::O.with(Secondary))),
        ("save-document", "save", Some(Key::S.with(Secondary))),
        (
            "export-document",
            "download",
            Some(Key::E.with(Secondary).with(Shift)),
        ),
    ]
}

fn app_items() -> [MenuCommand; 2] {
    use solor::keyboard::Modifier::Secondary;
    [
        ("settings", "settings", Some(Key::Comma.with(Secondary))),
        (server_action(), "server", None),
    ]
}

fn file_action(app: App, id: &str, cx: &mut Context<'_>) -> anyhow::Result<()> {
    cx.focus(app.focus)?;
    match id {
        "new-document" => app.new_tab(cx),
        "open-document" => app.choose_file(cx),
        "save-document" => app.save(cx),
        "export-document" => app.export(cx),
        "settings" => app.settings(cx, crate::settings::Section::General),
        "server-manage" | "server-sign-out" => app.servers(cx),
        _ => Ok(()),
    }
}

fn application(app: App, cx: &mut Context<'_>, popup: Div) -> Div {
    let c = app.colors;
    let always = cx.signal(true);
    let active = app
        .state
        .derived(cx, |s| s.editor().is_some())
        .expect("open document");
    let can_export = app
        .state
        .derived(cx, |s| {
            s.tab()
                .is_some_and(|tab| tab.editor().is_some() && !tab.exporting)
        })
        .expect("export available");
    let touch = app.home.mobile();
    let mut popup = popup
        .w(px(264.))
        .px(px(5.))
        .border_color(alpha(c.text, 22))
        .when(touch, |p| p.text_size(px(15.)));
    let mut choices = Choices::new(app, cx, if touch { 48. } else { 34. }, None);
    for (id, glyph, shortcut) in file_items().into_iter().chain(app_items()) {
        if app.home.is_phone() && matches!(id, "new-document" | "save-document" | "export-document")
        {
            continue;
        }
        if crate::LOCAL_WEB && id == "server-sign-out" {
            continue;
        }
        let enabled = match id {
            "save-document" => active,
            "export-document" => can_export,
            _ => always,
        };
        if matches!(id, "save-document" | "settings") {
            popup = popup.child(choices.separator(div().mx(px(8.)).bg(alpha(c.text, 18))));
        }
        let item = row()
            .px(px(10.))
            .gap(px(10.))
            .rounded(px(7.))
            .cursor(enabled.map(|enabled| {
                if *enabled {
                    Cursor::Pointer
                } else {
                    Cursor::Default
                }
            }))
            .text_color(enabled.map(move |enabled| if *enabled { c.text } else { c.muted }))
            .child(icon(glyph, if touch { 18. } else { 15. }))
            .child(div().flex_1().min_w(px(0.)).child(text(t(id)).truncate()))
            .children(shortcut.filter(|_| !touch).map(|keys| {
                text(shortcut_label(keys))
                    .text_size(px(10.))
                    .text_color(c.muted)
            }));
        popup = popup.child(
            choices.item(item, enabled.map(|enabled| !*enabled), move |cx| {
                file_action(app, id, cx)
            }),
        );
    }
    choices.bind(popup, 4.)
}

pub(crate) fn server_action() -> &'static str {
    if cfg!(target_family = "wasm") {
        "server-sign-out"
    } else {
        "server-manage"
    }
}

fn source_menu(app: App, cx: &mut Context<'_>, selected: Option<crate::servers::Workspace>) -> Div {
    let c = app.colors;
    let label = selected
        .as_ref()
        .map(|s| s.user.clone())
        .unwrap_or_else(|| t("server-local").to_owned());
    let initial = label
        .chars()
        .next()
        .unwrap_or('•')
        .to_uppercase()
        .to_string();
    let option = move |cx: &mut Context<'_>, glyph: &'static str, label: String, selected| {
        let hover = cx.signal(false);
        row()
            .h(px(38.))
            .flex_shrink(0.)
            .rounded(px(7.))
            .gap(px(10.))
            .px(px(10.))
            .cursor_pointer()
            .bg(hover.map(move |over| {
                if *over {
                    c.hover
                } else if selected {
                    c.selected
                } else {
                    c.panel
                }
            }))
            .on_hover(move |over, cx| cx.set(hover, over))
            .child(icon(glyph, 16.).text_color(if selected { c.accent } else { c.muted }))
            .child(div().min_w(px(0.)).flex_1().child(text(label).truncate()))
            .when(selected, |el| {
                el.child(icon("check", 14.).text_color(c.accent))
            })
    };
    let choices = div()
        .max_h(px(240.))
        .items_stretch()
        .gap(px(3.))
        .overflow_y_scroll()
        .when(!cfg!(target_family = "wasm"), |el| {
            el.child(
                option(cx, "laptop", t("server-local").into(), selected.is_none())
                    .on_click(move |cx| app.select_source(cx, None)),
            )
        })
        .keyed_children(app.server_rows.workspaces, move |item| {
            component(move |cx| {
                let workspace = cx.read(item).expect("workspace").clone();
                let active = cx.read(app.state).expect("source").source_id() == Some(&workspace.id);
                let glyph = if workspace.team { "users" } else { "house" };
                option(cx, glyph, workspace.label.clone(), active)
                    .when(!cfg!(target_family = "wasm"), |el| {
                        el.child(
                            div().max_w(px(120.)).child(
                                text(format!("{} · {}", workspace.server, workspace.user))
                                    .text_size(px(10.))
                                    .text_color(c.muted)
                                    .truncate(),
                            ),
                        )
                    })
                    .on_click(move |cx| app.select_source(cx, Some(workspace.clone())))
            })
        });
    div()
        .items_stretch()
        .text_size(px(13.))
        .child(
            row()
                .px(px(6.))
                .pt(px(12.))
                .pb(px(14.))
                .gap(px(10.))
                .child(
                    center()
                        .size(px(32.))
                        .rounded(px(9.))
                        .bg(c.selected)
                        .text_color(c.accent)
                        .font_weight(600)
                        .child(text(initial)),
                )
                .child(
                    div()
                        .min_w(px(0.))
                        .flex_1()
                        .gap(px(3.))
                        .child(text(label).font_weight(600).truncate())
                        .child(
                            text(t("space-switch"))
                                .text_size(px(11.))
                                .text_color(c.muted),
                        ),
                ),
        )
        .child(choices)
        .child(div().h(px(1.)).mt(px(8.)).mb(px(6.)).bg(c.border))
        .when_some(selected, |el, source| {
            el.child(
                option(cx, "user", t("account-settings").into(), false).on_click(move |cx| {
                    app.open_servers(cx, crate::servers::Destination::Account(source.id.clone()))
                }),
            )
            .child(
                option(cx, "settings", t("space-manage").into(), false).on_click(move |cx| {
                    cx.set(app.menu, None)?;
                    cx.focus(app.focus)?;
                    cx.set(app.spaces_dialog, true)
                }),
            )
        })
        .child(
            option(cx, "server", t(server_action()).into(), false)
                .on_click(move |cx| app.servers(cx)),
        )
}
