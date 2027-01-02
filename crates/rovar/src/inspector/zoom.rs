use super::{App, Menu, field, icon, icons, menu_button, row, show};
use crate::{
    canvas::{self, Zoom},
    ui,
};
use rovar_core::viewport::{MAX_ZOOM, MIN_ZOOM, Viewport};
use rovar_i18n::t;
use solor::{Context, Div, SharedString, Styled, div, keyboard::Key, px, rgba, text};
use solor_widgets::NumberInputHandle;

fn percent(app: App) -> impl solor::IntoElement {
    text(app.state.map(|s| {
        SharedString::from(format!(
            "{:.0}%",
            100. * s.editor().map_or(1., |e| e.view.zoom)
        ))
    }))
}

pub(super) fn floating(app: App, cx: &mut Context<'_>, presentable: solor::Signal<bool>) -> Div {
    use rovar_core::panels::Side;

    let c = app.colors;
    let touch = app.home.mobile();
    let mut button = |action| {
        let hover = cx.signal(false);
        row()
            .h(px(28.))
            .when(touch, |b| b.h(px(40.)).min_w(px(40.)).justify_center())
            .px(px(10.))
            .rounded(px(5.))
            .cursor_pointer()
            .on_hover(move |v, cx| cx.set(hover, v))
            .bg(hover.map(move |v| if *v { c.border } else { rgba(0) }))
            .on_click(move |cx| canvas::zoom(app, cx, action))
    };
    let bar = row()
        .absolute()
        .top(px(if touch { 14. } else { 16. }))
        .right(app.panels.insets.map(|&(_, right)| px(right)))
        .display(app.panels.view.map(|s| show(s.collapsed(Side::Right))))
        .p(px(if touch { 2. } else { 4. }))
        .rounded(px(if touch { 14. } else { 8. }))
        .bg(c.panel)
        .border(px(1.))
        .border_color(c.border)
        .text_size(px(if touch { 14. } else { 11. }))
        .gap(px(2.))
        .on_pointer_down(|_, _| Ok(()))
        .child(button(Zoom::Out).child(text("−")))
        .child(button(Zoom::Scale(1.)).child(percent(app)))
        .child(button(Zoom::In).child(text("+")));
    if touch {
        bar.child(
            button(Zoom::Fit)
                .label(t("zoom-fit"))
                .child(icon(icons::SCAN, 18.)),
        )
        .child(
            ui::button(cx, c, icons::PLAY, 18.)
                .label(t("present"))
                .size(px(40.))
                .text_color(c.accent)
                .display(presentable.map(|ready| show(*ready)))
                .on_click(move |cx| crate::present::start(app, cx)),
        )
    } else {
        bar.child(button(Zoom::Fit).child(text(t("zoom-fit"))))
    }
}

pub(super) fn trigger(app: App, cx: &mut Context<'_>) -> Div {
    let c = app.colors;
    let hover = cx.signal(false);
    let bg = cx
        .derived(move |r| {
            Ok(
                if *r.read(hover)? || *r.read(app.menu)? == Some(Menu::Zoom) {
                    c.border
                } else {
                    rgba(0)
                },
            )
        })
        .expect("zoom trigger");
    menu_button(
        app,
        Menu::Zoom,
        row()
            .gap(px(5.))
            .h(px(if app.home.mobile() { 40. } else { 28. }))
            .px(px(4.))
            .rounded(px(6.))
            .on_hover(move |v, cx| cx.set(hover, v))
            .bg(bg)
            .child(percent(app))
            .child(icon(icons::CHEVRON_DOWN, 12.).text_color(c.muted)),
    )
}

fn input(app: App, cx: &mut Context<'_>, view: Viewport) -> Div {
    let c = app.colors;
    let percent = cx.signal(field::decimal(view.zoom * 100.));
    let invalid = cx.signal(false);
    let reselect = cx.signal(false);
    let handle = NumberInputHandle::new();
    let close = move |cx: &mut Context<'_>| {
        cx.set(app.menu, None)?;
        cx.focus(app.focus)
    };
    let restore = move |cx: &mut Context<'_>| {
        cx.update_in_place(app.state, |s| {
            if let Some(e) = s.editor_mut() {
                e.view = view;
            }
        })
    };
    let cancel = move |cx: &mut Context<'_>| {
        restore(cx)?;
        close(cx)
    };
    let value = field::number_input(app, t("menu-zoom"), 0., MAX_ZOOM * 100., 1.)
        .suffix("%")
        .auto_focus(true)
        .select_on_focus(true)
        .handle(handle.clone())
        .invalid(invalid)
        .value(percent)
        .on_change(move |v, cx| {
            cx.set(invalid, false)?;
            // Scrubbing commits the bounded preview, typing commits the entered value.
            let scale = (v as f32 / 100.).max(MIN_ZOOM);
            cx.set(percent, field::decimal(scale * 100.))?;
            canvas::set_zoom(app, cx, Zoom::Scale(scale), false)
        })
        .on_commit(move |v, cx| {
            if v <= 0. {
                restore(cx)?;
                cx.set(percent, 0.)?;
                return cx.set(invalid, true);
            }
            cx.read(app.state)?.schedule_save();
            close(cx)
        })
        .on_cancel(move |_, cx| cancel(cx));
    div()
        .items_stretch()
        .p(px(4.))
        .pb(px(8.))
        .gap(px(6.))
        .flex_shrink(0.)
        .on_frame_when(reselect, move |_, cx| {
            handle.select_all(cx)?;
            cx.set(reselect, false)
        })
        // NumberInput handles key down. Only a rejected submission keeps the popup open.
        .on_key_up(move |event, cx| match event.key {
            Key::Escape => cancel(cx),
            Key::Enter if *cx.read(app.menu)? == Some(Menu::Zoom) => {
                cx.set(invalid, true)?;
                cx.set(reselect, true)
            }
            _ => cx.set(invalid, false),
        })
        .child(
            ui::input_frame(app, cx)
                .bg(c.workspace)
                .rounded(px(6.))
                .border_color(invalid.map(move |&err| if err { c.danger } else { c.accent }))
                .child(value),
        )
        .child(
            text(t("zoom-invalid"))
                .text_size(px(11.))
                .text_color(c.danger)
                .display(invalid.map(|&v| show(v))),
        )
}

pub(crate) fn menu(app: App, cx: &mut Context<'_>, popup: Div) -> Div {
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
    let c = app.colors;
    let mut popup = popup
        .w(px(234.))
        .rounded(px(10.))
        .child(input(app, cx, view))
        .child(div().h(px(1.)).mb(px(4.)).bg(c.border));
    let mut option = |label: &'static str, action, enabled| {
        let hover = cx.signal(false);
        row()
            .h(px(if app.home.mobile() { 44. } else { 30. }))
            .flex_shrink(0.)
            .px(px(10.))
            .rounded(px(5.))
            .text_color(if enabled { c.text } else { c.muted })
            .child(text(label))
            .when(enabled, |item| {
                item.cursor_pointer()
                    .on_hover(move |v, cx| cx.set(hover, v))
                    .bg(hover.map(move |&over| if over { c.border } else { rgba(0) }))
                    .on_click(move |cx| canvas::zoom(app, cx, action))
            })
    };
    for (label, action, enabled) in choices {
        popup = popup.child(option(t(label), action, enabled));
    }
    popup = popup.child(div().h(px(1.)).my(px(4.)).bg(c.border));
    for (label, scale) in [("50%", 0.5), ("100%", 1.), ("200%", 2.)] {
        popup = popup.child(option(label, Zoom::Scale(scale), true));
    }
    popup
}
