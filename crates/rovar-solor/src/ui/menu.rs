use super::{alpha, center, icon, row};
use crate::{app::App, canvas};
use rovar_core::tools::Tool;
use rovar_i18n::{Language, t};
use solor::{
    AnchorHandle, AnchorOptions, Context, Div, Edges, IntoElement, Overlay, OverlayAlignment,
    OverlayPlacement, ParentElement, Styled, component, div, px, rgba, style::Cursor, text,
};
use solor_widgets::{ContextMenu, MenuItem};

pub fn context_menu(app: App, target: impl IntoElement, items: Vec<MenuItem>) -> ContextMenu {
    let c = app.colors;
    ContextMenu::new(target, items)
        .style_with(move |s| {
            s.min_width = px(206.).into();
            s.bg = c.panel.into();
            s.padding = Edges::all(px(5.));
            s.gap = px(2.);
            s.radius = px(10.);
            s.border_color = alpha(c.text, 32);
            s.border_width = px(1.);
            s.item_min_height = px(32.);
            s.focus_ring = Default::default();
        })
        .item_style_with(move |s, state| {
            s.min_height = px(32.);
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
    Language,
    Move,
    Draw,
    Pen,
    Boolean,
    BooleanTool,
    Zoom,
    Sort,
    Font,
    Picker(crate::inspector::Field),
    Styles(bool),
}

pub fn menu_button(app: App, menu: Menu, button: Div) -> Div {
    let anchor = AnchorHandle::new();
    let options = AnchorOptions::new().gap(px(6.)).viewport_padding(px(8.));
    let options = match menu {
        Menu::Source | Menu::Language | Menu::Sort | Menu::Font => {
            options.alignment(OverlayAlignment::End)
        }
        Menu::Move | Menu::Draw | Menu::Pen | Menu::BooleanTool => options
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
        return source(app, cx, popup);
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
        Menu::Application | Menu::Source | Menu::Picker(_) | Menu::Styles(_) => unreachable!(),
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
        Menu::Move | Menu::Draw | Menu::Pen => {
            let tools: &[_] = match menu {
                Menu::Move => &[(Tool::Move, "tool-move"), (Tool::Hand, "tool-hand")],
                Menu::Pen => &[(Tool::Bezier, "tool-pen"), (Tool::Pencil, "tool-pencil")],
                _ => canvas::SHAPES,
            };
            for &(tool, key) in tools {
                popup = popup.child(
                    item(cx, t(key).into(), false)
                        .on_click(move |cx| canvas::choose(app, cx, tool)),
                );
            }
        }
        Menu::Zoom => {
            for value in [0., 0.25, 0.5, 1., 2., 4.] {
                let label = if value == 0. {
                    t("zoom-fit").into()
                } else {
                    format!("{}%", value * 100.)
                };
                popup = popup
                    .child(item(cx, label, false).on_click(move |cx| canvas::zoom(app, cx, value)));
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
    let modifier = if solor::keyboard::uses_command_modifier() {
        "⌘"
    } else {
        "Ctrl"
    };
    for (id, glyph, keys, enabled) in [
        ("new-document", "file-plus", "N", always),
        ("open-document", "folder-open", "O", always),
        ("save-document", "save", "S", active),
        ("export-document", "download", "Shift+E", can_export),
        ("settings", "settings", ",", always),
        ("server-manage", "server", "", always),
    ] {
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
            .when(!keys.is_empty(), |el| {
                el.child(
                    text(format!("{modifier}+{keys}"))
                        .text_size(px(10.))
                        .text_color(c.muted),
                )
            })
            .bg(hover.map(move |over| if *over { c.hover } else { rgba(0) }))
            .on_hover(move |over, cx| cx.set(hover, over && *cx.read(enabled)?))
            .on_click(move |cx| {
                cx.focus(app.focus)?;
                match id {
                    "new-document" => app.new_tab(cx),
                    "open-document" => app.choose_file(cx),
                    "save-document" => app.save(cx),
                    "export-document" => app.export(cx),
                    "settings" => app.settings(cx),
                    _ => app.servers(cx),
                }
            });
        popup = popup.child(item);
    }
    popup
}

fn source(app: App, cx: &mut Context<'_>, popup: Div) -> Div {
    let c = app.colors;
    let label = t("server-local");
    let initial = label
        .chars()
        .next()
        .unwrap_or('•')
        .to_uppercase()
        .to_string();
    let mut option = |glyph, label: &'static str, selected| {
        let hover = cx.signal(false);
        row()
            .h(px(38.))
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
    popup
        .w(px(284.))
        .pt(px(0.))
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
        .child(option("laptop", label, true).on_click(move |cx| cx.set(app.menu, None)))
        .child(div().h(px(1.)).mt(px(8.)).mb(px(6.)).bg(c.border))
        .child(option("server", t("server-manage"), false).on_click(move |cx| app.servers(cx)))
}
