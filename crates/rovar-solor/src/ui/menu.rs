#[cfg(any(target_os = "macos", target_os = "linux"))]
mod native;
#[cfg(any(target_os = "macos", target_os = "linux"))]
pub use native::native_menu;

use super::{alpha, center, icon, row};
use crate::{
    app::App,
    canvas::{self, ToolGroup},
};
use rovar_core::tools::Tool;
use rovar_i18n::{Language, t};
use solor::{
    AnchorHandle, AnchorOptions, Context, Div, Edges, IntoElement, Overlay, OverlayAlignment,
    OverlayPlacement, ParentElement, Signal, Styled, component, div, keyboard::Key, px, rgba,
    style::Cursor, text,
};
use solor_widgets::{ContextMenu, MenuItem};

pub fn context_menu(app: App, target: impl IntoElement, items: Vec<MenuItem>) -> impl IntoElement {
    let menu = styled_menu(app, target, items);
    component(move |cx| bind_menu(menu, cx.signal(false)))
}

pub fn bind_menu(menu: ContextMenu, open: Signal<bool>) -> ContextMenu {
    menu.open(open)
        .decorate(move |panel, _| context_panel(panel, open))
}

pub fn context_panel(panel: Div, open: Signal<bool>) -> Div {
    // Keep backdrop sampling outside the menu's entrance transform.
    div()
        .rounded(px(12.))
        .backdrop_blur(px(20.))
        .on_key_down(move |event, cx| {
            // Workspace shortcuts can switch documents without unmounting the trigger.
            if !cx.is_default_prevented()
                && (matches!(event.key, Key::F2 | Key::Delete | Key::Backspace)
                    || event.modifiers.secondary()
                        && matches!(event.key, Key::Character(_) | Key::Tab))
            {
                cx.set(open, false)?;
            }
            Ok(())
        })
        .child(panel)
}

pub fn styled_menu(app: App, target: impl IntoElement, items: Vec<MenuItem>) -> ContextMenu {
    let c = app.colors;
    ContextMenu::new(target, items)
        .style_with(move |s| {
            s.min_width = px(238.).into();
            s.bg = alpha(c.panel, 222).into();
            s.padding = Edges::all(px(5.));
            s.gap = px(0.);
            s.radius = px(12.);
            s.border_color = alpha(c.accent, 69);
            s.border_width = px(1.);
            s.item_min_height = px(22.);
            s.separator_py = px(4.);
            s.separator_color = alpha(c.accent, 40);
            s.focus_ring = Default::default();
        })
        .item_style_with(move |s, state| {
            s.min_height = px(22.);
            s.padding_y = px(2.);
            s.gap = px(10.);
            s.radius = px(6.);
            s.font_size = px(12.);
            s.font_weight = 400;
            s.icon_size = px(15.);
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
        })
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
            .alignment(OverlayAlignment::Center)
            .gap(px(18.)),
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
    if menu == Menu::Application {
        return application(app, cx, popup);
    }
    if menu == Menu::Source {
        return popup.w(px(284.)).pt(px(0.)).child_match(
            app.state.map(|s| s.source.clone()),
            move |source| {
                let selected = source.clone();
                Some(component(move |cx| source_menu(app, cx, selected)))
            },
        );
    }
    if menu == Menu::Sync {
        return crate::servers::details(app, popup);
    }
    let item = |cx: &mut Context<'_>, label: String, selected: bool| {
        let hover = cx.signal(false);
        row()
            .h(px(32.))
            .rounded(px(6.))
            .px(px(10.))
            .justify_between()
            .cursor_pointer()
            .bg(hover.map(move |active| if *active { c.hover } else { rgba(0) }))
            .on_hover(move |active, cx| cx.set(hover, active))
            .text_color(if selected { c.accent } else { c.text })
            .child(text(label))
            .when(selected, |row| row.child(icon("check", 14.)))
    };

    match menu {
        Menu::Export(i) => return crate::inspector::export::options(app, cx, i),
        Menu::FramePresets => return frame_presets(app, cx, popup),
        Menu::Application
        | Menu::Source
        | Menu::Sync
        | Menu::Picker(_)
        | Menu::Styles(_)
        | Menu::Prototype(..) => unreachable!(),
        Menu::Boolean | Menu::BooleanTool => {
            let selected = cx
                .read(app.composition)
                .expect("boolean selection")
                .operation;
            popup = popup.w(px(210.));
            for op in rovar_core::boolean::Operation::ALL {
                popup = popup.child(item(cx, t(op.key()).into(), selected == Some(op)).on_click(
                    move |cx| {
                        cx.set(app.menu, None)?;
                        canvas::Edit::Boolean(op).run(app, cx)
                    },
                ));
            }
        }
        Menu::Font => return crate::inspector::typography::font_menu(app, cx, popup),
        Menu::InterfaceFont => {
            return crate::inspector::typography::family_picker(
                app,
                cx,
                popup,
                |s, family| crate::settings::font(&s.library.config.borrow()) == family,
                move |name, cx| app.preference(cx, "ui_font", name),
            );
        }
        Menu::Language => {
            for lang in Language::available() {
                popup = popup.child(
                    item(cx, lang.label().into(), lang == rovar_i18n::preference()).on_click(
                        move |cx| {
                            rovar_i18n::set_language(lang);
                            app.preference(cx, "language", lang.id())
                        },
                    ),
                );
            }
        }
        Menu::Tools(group) => return tool_menu(app, cx, popup, group),
        Menu::Sizing(axis) => {
            use rovar_core::auto_layout::Mode;
            let Some(e) = cx.read(app.state).ok().and_then(|s| s.editor()) else {
                return popup;
            };
            let Some(id) = e.layout_target() else {
                return popup;
            };
            let current = e.sizing(id).mode(axis);
            let choices = [
                (Mode::Fixed, "layout-fixed"),
                (Mode::Hug, "layout-hug"),
                (Mode::Fill, "layout-fill"),
            ]
            .map(|(mode, label)| (mode, label, e.sizing_enabled(id, axis, mode)));
            for (mode, label, enabled) in choices {
                popup = popup.child(
                    item(cx, t(label).into(), current == mode)
                        .disabled(!enabled)
                        .opacity(if enabled { 1. } else { 0.4 })
                        .on_click(move |cx| {
                            cx.set(app.menu, None)?;
                            cx.focus(app.focus)?;
                            app.edit(cx, |e| {
                                if e.layout_target() == Some(id) {
                                    e.choose_sizing(id, axis, mode);
                                }
                            })
                        }),
                );
            }
        }
        Menu::Zoom => {
            use canvas::Zoom;
            use rovar_core::viewport::{MAX_ZOOM, MIN_ZOOM};
            let Some(e) = cx.read(app.state).ok().and_then(|s| s.editor()) else {
                return popup;
            };
            let view = e.view;
            let choices = [
                ("zoom-in", Zoom::In, view.zoom < MAX_ZOOM),
                ("zoom-out", Zoom::Out, view.zoom > MIN_ZOOM),
                ("zoom-fit", Zoom::Fit, !e.scene_index().order.is_empty()),
                (
                    "zoom-selection",
                    Zoom::Selection,
                    e.single_selection().is_some() || !e.multi_selection.is_empty(),
                ),
            ];
            let invalid = cx.signal(false);
            let restore = move |cx: &mut Context<'_>| {
                cx.update_in_place(app.state, |s| {
                    if let Some(e) = s.editor_mut() {
                        e.view = view;
                    }
                })
            };
            let zoom = crate::inspector::number_input(app, t("menu-zoom"), 0., MAX_ZOOM * 100., 1.)
                .suffix("%")
                .auto_focus(true)
                .value(app.state.map(|s| {
                    crate::inspector::decimal(s.editor().map_or(100., |e| e.view.zoom * 100.))
                }))
                .on_change(move |v, cx| {
                    cx.set(invalid, false)?;
                    canvas::set_zoom(app, cx, Zoom::Scale((v as f32 / 100.).max(MIN_ZOOM)), false)
                })
                .on_commit(move |v, cx| {
                    if v <= 0. {
                        restore(cx)?;
                        return cx.set(invalid, true);
                    }
                    cx.read(app.state)?.schedule_save();
                    cx.set(app.menu, None)?;
                    cx.focus(app.focus)
                })
                .on_cancel(move |_, cx| {
                    restore(cx)?;
                    cx.set(app.menu, None)?;
                    cx.focus(app.focus)
                });
            popup = popup
                .child(super::input_frame(app, cx).m(px(4.)).child(zoom))
                .child(
                    text(t("zoom-invalid"))
                        .text_size(px(11.))
                        .text_color(c.danger)
                        .px(px(8.))
                        .pb(px(4.))
                        .display(invalid.map(|&v| super::show(v))),
                )
                .child(div().h(px(1.)).my(px(4.)).bg(c.border));
            for (label, action, enabled) in choices {
                popup = popup.child(
                    item(cx, t(label).into(), false)
                        .disabled(!enabled)
                        .opacity(if enabled { 1. } else { 0.4 })
                        .on_click(move |cx| canvas::zoom(app, cx, action)),
                );
            }
            popup = popup.child(div().h(px(1.)).my(px(4.)).bg(c.border));
            for percent in [50, 100, 200] {
                let value = percent as f32 / 100.;
                popup = popup.child(
                    item(
                        cx,
                        format!("{percent}%"),
                        (view.zoom - value).abs() < 0.0001,
                    )
                    .on_click(move |cx| canvas::zoom(app, cx, Zoom::Scale(value))),
                );
            }
        }
        Menu::Sort => {
            use rovar_core::session::FileSort::*;

            for (sort, label) in [
                (CreatedNewest, "sort-created-newest"),
                (CreatedOldest, "sort-created-oldest"),
                (ModifiedNewest, "sort-modified-newest"),
                (ModifiedOldest, "sort-modified-oldest"),
            ] {
                popup = popup.child(item(cx, t(label).into(), false).on_click(move |cx| {
                    cx.set(app.menu, None)?;
                    app.home.sort(app, cx, sort)
                }));
            }
        }
    }
    popup
}

fn tool_menu(app: App, cx: &mut Context<'_>, popup: Div, group: ToolGroup) -> Div {
    use solor::keyboard::Modifier::{Secondary, Shift};

    let c = app.colors;
    let selected = group.selection(app, cx);
    let width = if group == ToolGroup::Shapes {
        304.
    } else {
        216.
    };
    let mut popup = popup.w(px(width)).bg(c.input).text_size(px(13.));
    for &(tool, label) in group.items() {
        let keys = match tool {
            Tool::Move => Some(Key::V.into()),
            Tool::Hand => Some(Key::H.into()),
            Tool::Rectangle => Some(Key::R.into()),
            Tool::Line => Some(Key::L.into()),
            Tool::Arrow => Some(Key::L.with(Shift)),
            Tool::Ellipse => Some(Key::O.into()),
            Tool::Image => Some(Key::K.with(Secondary).with(Shift)),
            Tool::Bezier => Some(Key::P.into()),
            Tool::Pencil => Some(Key::P.with(Shift)),
            _ => None,
        };
        let title = if tool == Tool::Svg { "SVG" } else { t(label) };
        let check = icon("check", 15.)
            .opacity(selected.map(move |value| if *value == tool { 1. } else { 0. }));
        let hover = cx.signal(false);
        popup = popup.child(
            row()
                .h(px(36.))
                .flex_shrink(0.)
                .px(px(8.))
                .gap(px(10.))
                .rounded(px(6.))
                .cursor_pointer()
                .bg(hover.map(move |over| if *over { c.hover } else { rgba(0) }))
                .on_hover(move |over, cx| cx.set(hover, over))
                .child(center().w(px(16.)).flex_shrink(0.).child(check))
                .child(icon(canvas::tool_icon(tool), 19.))
                .child(text(title).flex_1().min_w(px(0.)).truncate())
                .children(keys.map(|keys| text(shortcut_label(keys)).text_color(c.muted)))
                .on_click(move |cx| canvas::choose(app, cx, tool)),
        );
    }
    popup
}

fn frame_presets(app: App, cx: &mut Context<'_>, popup: Div) -> Div {
    use rovar_core::frame_presets::{GROUPS, matching};
    let c = app.colors;
    let mut list = popup.w(px(320.)).h(px(520.));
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
    for (index, group) in GROUPS.iter().enumerate() {
        if index > 0 {
            list = list.child(div().h(px(1.)).flex_shrink(0.).my(px(5.)).bg(c.border));
        }
        list = list.child(
            row()
                .px(px(10.))
                .h(px(20.))
                .flex_shrink(0.)
                .child(text(t(&group.label)).text_color(c.muted)),
        );
        for preset in &group.presets {
            let hover = cx.signal(false);
            let [width, height] = preset.dimensions();
            let checked = selected.is_some_and(|current| current.name == preset.name);
            list = list.child(
                row()
                    .h(px(28.))
                    .px(px(10.))
                    .gap(px(8.))
                    .flex_shrink(0.)
                    .rounded(px(6.))
                    .cursor_pointer()
                    .disabled(!enabled)
                    .on_hover(move |on, cx| cx.set(hover, on))
                    .bg(hover.map(move |&over| if over { c.hover } else { rgba(0) }))
                    .child(
                        center()
                            .w(px(14.))
                            .when(checked, |d| d.child(icon("check", 13.))),
                    )
                    .child(text(preset.name.as_str()).min_w(px(0.)).flex_1().truncate())
                    .child(text(format!("{width} × {height}")).text_color(c.muted))
                    .on_click(move |cx| {
                        cx.set(app.menu, None)?;
                        cx.focus(app.focus)?;
                        app.edit(cx, |e| {
                            if e.board_by_id(id).is_some_and(|b| b.uid == uid) {
                                e.apply_frame_preset(id, [width, height], e.current_checkpoint());
                            }
                        })
                    }),
            );
        }
    }
    list
}

fn shortcut_label(keys: solor::keyboard::Shortcut) -> String {
    keys.to_string().replace("Cmd+", "⌘+")
}

fn file_items() -> [(
    &'static str,
    &'static str,
    Option<solor::keyboard::Shortcut>,
); 6] {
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
        "settings" => app.settings(cx),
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
    let mut popup = popup
        .w(px(264.))
        .px(px(5.))
        .py(px(4.))
        .border_color(alpha(c.text, 22));
    for (id, glyph, shortcut) in file_items() {
        if crate::LOCAL_WEB && id == "server-sign-out" {
            continue;
        }
        let enabled = match id {
            "save-document" => active,
            "export-document" => can_export,
            _ => always,
        };
        if matches!(id, "save-document" | "settings") {
            popup = popup.child(div().mx(px(8.)).my(px(5.)).h(px(1.)).bg(alpha(c.text, 18)));
        }
        let hover = cx.signal(false);
        let item = row()
            .h(px(34.))
            .px(px(10.))
            .gap(px(10.))
            .rounded(px(7.))
            .disabled(enabled.map(|enabled| !*enabled))
            .cursor(enabled.map(|enabled| {
                if *enabled {
                    Cursor::Pointer
                } else {
                    Cursor::Default
                }
            }))
            .text_color(enabled.map(move |enabled| if *enabled { c.text } else { c.muted }))
            .child(icon(glyph, 15.))
            .child(div().flex_1().min_w(px(0.)).child(text(t(id)).truncate()))
            .children(shortcut.map(|keys| {
                text(shortcut_label(keys))
                    .text_size(px(10.))
                    .text_color(c.muted)
            }))
            .bg(hover.map(move |over| if *over { c.hover } else { rgba(0) }))
            .on_hover(move |over, cx| cx.set(hover, over && *cx.read(enabled)?))
            .on_click(move |cx| file_action(app, id, cx));
        popup = popup.child(item);
    }
    popup
}

fn server_action() -> &'static str {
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
