use super::{
    Section, refresh_button, sort,
    workspace::{self, Layout},
};
use crate::{
    app::App,
    ui::{self, Menu, center, icon, icons, menu_button, row, show},
};
use rovar_i18n::t;
use solor::{
    Context, Div, SharedString, Styled, Transition, TransitionProperty, component, div, px, rgba,
    semantics::{Orientation, Role},
    text,
};
use solor_widgets::{Interactive, Pressable, RovingFocus};
use std::time::Duration;

pub(super) fn header(app: App, cx: &mut Context<'_>, mode: Layout) -> Div {
    let c = app.colors;
    let compact = mode.compact();
    let split = mode == Layout::Compact;
    let section = app.home.section;
    let identity = identity(app, cx, compact);
    let tools = tools(app, cx, mode);
    let top = if split {
        div()
            .items_stretch()
            .gap(px(6.))
            .child(identity)
            .child(tools)
    } else {
        row()
            .gap(px(if compact { 10. } else { 24. }))
            .child(identity)
            .child(tools)
    };
    div()
        .items_stretch()
        .pt(px(if compact { 10. } else { 18. }))
        .child(top)
        .child(
            row()
                .mt(px(if compact { 6. } else { 12. }))
                .border_b(px(1.))
                .border_color(c.border)
                .child(sections(app, cx, mode))
                .child(folder_actions(app, cx, split)),
        )
        .child_match(section, move |active| {
            active.folder()?;
            Some(component(move |cx| {
                row()
                    .pt(px(8.))
                    .child(workspace::breadcrumbs(app, cx, compact))
            }))
        })
}

fn tools(app: App, cx: &mut Context<'_>, mode: Layout) -> Div {
    let c = app.colors;
    let compact = mode.compact();
    let split = mode == Layout::Compact;
    let actions = row()
        .gap(px(if compact { 6. } else { 10. }))
        .flex_shrink(0.)
        .child(ui::hint(
            t("open-document"),
            workspace::action(app, cx, icons::FOLDER_OPEN, "phone-open", compact, false)
                .text_color(c.text)
                .on_click(move |cx| app.choose_file(cx)),
        ))
        .child(ui::hint(
            t("new-document"),
            workspace::action(app, cx, icons::PLUS, "new-document", split, true)
                .on_click(move |cx| app.new_tab(cx)),
        ));
    let placeholder = if compact {
        "home-search-short"
    } else {
        "home-search-library"
    };
    let focused = cx.signal(false);
    row()
        .flex_1()
        .min_w(px(0.))
        .gap(px(if compact { 8. } else { 12. }))
        .justify_end()
        .child(
            workspace::search(app, cx, placeholder)
                .flex_1()
                .max_w(px(360.))
                .rounded(px(12.))
                .on_focus_within(move |active, cx| cx.set(focused, active))
                .border_color(focused.map(move |active| if *active { c.accent } else { c.border }))
                .px(px(14.)),
        )
        .child(actions)
}

fn folder_actions(app: App, cx: &mut Context<'_>, split: bool) -> Div {
    let c = app.colors;
    row()
        .flex_shrink(0.)
        .display(
            app.home
                .section
                .map(|s| show(matches!(s, Section::Files(_)))),
        )
        .child(ui::hint(
            t("folder-new"),
            ui::button(cx, c, icons::FOLDER_PLUS, 18.)
                .h(px(44.))
                .w(px(44.))
                .label(t("folder-new"))
                .text_color(c.text)
                .when(!split, |b| {
                    b.w_auto()
                        .px(px(12.))
                        .gap(px(8.))
                        .child(text(t("folder-new")).font_weight(550).text_size(px(13.)))
                })
                .on_click(move |cx| app.home.prompts.create(app, cx)),
        ))
        .when(!split, |r| r.child(divider(app).mx(px(6.))))
        .child(sort::button(app, cx))
}

fn divider(app: App) -> Div {
    div().w(px(1.)).h(px(18.)).bg(app.colors.border)
}

fn identity(app: App, cx: &mut Context<'_>, compact: bool) -> Div {
    // The document strip already owns the application menu when tabs are open.
    row()
        .gap(px(if compact { 6. } else { 12. }))
        .child_match(app.show_tab_bar, move |&visible| {
            (!visible).then(|| {
                let brand = center()
                    .h(px(44.))
                    .label("Rovar")
                    .gap(px(9.))
                    .child(icon(icons::MARK, 28.).preserve_colors())
                    .when(compact, |d| d.w(px(44.)))
                    .when(!compact, |d| {
                        d.child(text("Rovar").text_size(px(20.)).font_weight(650))
                    });
                row()
                    .gap(px(18.))
                    .child(menu_button(app, Menu::Application, brand))
                    .when(!compact, |r| r.child(divider(app)))
            })
        })
        .child(source(app, cx, compact))
}

fn source(app: App, cx: &mut Context<'_>, compact: bool) -> Div {
    let c = app.colors;
    let size = app
        .show_tab_bar
        .map(move |tabs| px(if *tabs && !compact { 18. } else { 14. }));
    let source = row().h(px(44.)).gap(px(8.)).font_weight(600);
    if crate::LOCAL_WEB {
        return source
            .child(icon(icons::CLOUD, 17.).text_color(c.muted))
            .child(text(t("home-web")).text_size(size));
    }
    let hovered = cx.signal(false);
    let button = menu_button(
        app,
        Menu::Source,
        source
            .min_w(px(0.))
            .max_w(px(if compact { 150. } else { 192. }))
            .px(px(8.))
            .rounded(px(9.))
            .on_hover(move |v, cx| cx.set(hovered, v))
            .bg(hovered.map(move |v| if *v { c.hover } else { rgba(0) }))
            .bind_style(app.menu, false, move |menu, style| {
                style.when(*menu == Some(Menu::Source), |s| s.bg(c.input))
            })
            .child_match(
                app.state.map(|s| s.source.as_ref().is_some_and(|w| w.team)),
                move |&team| {
                    Some(
                        icon(if team { icons::USERS } else { icons::MONITOR }, 17.)
                            .text_color(c.muted),
                    )
                },
            )
            .child(
                text(app.state.map(|s| SharedString::from(s.source_label())))
                    .text_size(size)
                    .truncate(),
            )
            .child(icon(icons::CHEVRON_DOWN, 13.).text_color(c.muted)),
    );
    row()
        .min_w(px(0.))
        .child(button)
        .child(refresh_button(app, cx))
}

// The current Files tab is also the shortcut back to the root of a folder.
// Tabs::on_change only fires when the selected tab changes.
fn sections(app: App, cx: &mut Context<'_>, mode: Layout) -> Div {
    let c = app.colors;
    let compact = mode.compact();
    let split = mode == Layout::Compact;
    let recent = if compact {
        "recent-files"
    } else {
        "home-recent"
    };
    let frames = if compact {
        "home-frames-short"
    } else {
        "home-from-frames"
    };
    let items = [
        (Section::Recent, icons::CLOCK, recent),
        (Section::ROOT, icons::FOLDER, "my-files"),
        (Section::Frames, icons::PLAY, frames),
    ];
    let active = app
        .home
        .section
        .derived(cx, |section| match section {
            Section::Recent => 0,
            Section::Files(_) => 1,
            Section::Frames => 2,
        })
        .expect("library section");
    let navigate =
        move |index: usize, cx: &mut Context<'_>| app.home.navigate(app, cx, items[index].0);
    let focus = RovingFocus::new(active, navigate);
    let gap = match mode {
        Layout::Bar => 26.,
        Layout::Tablet => 16.,
        Layout::Compact | Layout::WidePhone => 8.,
    };
    let mut tabs = row()
        .flex_1()
        .min_w(px(0.))
        .role(Role::TabList)
        .orientation(Orientation::Horizontal)
        .label(t("home-title"))
        .gap(px(gap));
    let timing = Transition::new(Duration::from_millis(140)).ease_out();
    for (index, (_, glyph, label)) in items.into_iter().enumerate() {
        let hover = cx.signal(false);
        let color = cx
            .derived(move |r| {
                Ok(if *r.read(active)? == index {
                    c.accent
                } else if *r.read(hover)? {
                    c.text
                } else {
                    c.muted
                })
            })
            .expect("library tab color");
        let button = center()
            .relative()
            .h(px(if compact { 48. } else { 52. }))
            .min_w(px(0.))
            .px(px(if split { 2. } else { 5. }))
            .gap(px(8.))
            .cursor_pointer()
            .role(Role::Tab)
            .label(t(label))
            .selected(active.map(move |&i| i == index))
            .pressable(Pressable::new(move |cx| navigate(index, cx)))
            .roving_item(&focus, index)
            .on_hover(move |over, cx| cx.set(hover, over))
            .text_color(color)
            .transition([TransitionProperty::TextColor], timing)
            .when(!split, |tab| tab.child(icon(glyph, 17.)))
            .child(
                text(t(label))
                    .text_size(px(if split { 13. } else { 14. }))
                    .font_weight(600)
                    .truncate(),
            )
            .child(
                div()
                    .absolute()
                    .inset_x(px(0.))
                    .bottom(px(0.))
                    .h(px(3.))
                    .rounded(px(1.5))
                    .bg(c.accent)
                    .opacity(active.map(move |&i| if i == index { 1. } else { 0. }))
                    .transition([TransitionProperty::Opacity], timing),
            );
        tabs = tabs.child(button);
    }
    tabs
}
