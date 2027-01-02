use super::{App, Canvas, Menu, center, icon, icons, menu_button, row, section, show};
use crate::canvas::Edit;
use rovar_core::boolean::Operation;
use rovar_i18n::t;
use solor::{Context, Div, SharedString, Styled, px, rgba, text};

#[derive(Clone, Copy, Default, PartialEq)]
pub struct Composition {
    pub boolean: bool,
    pub operation: Option<Operation>,
    pub empty: bool,
    pub can_mask: bool,
    pub masked: bool,
}

impl From<&Canvas> for Composition {
    fn from(e: &Canvas) -> Self {
        let operation = e
            .boolean_target()
            .and_then(|id| e.hierarchy.groups[&id].boolean);
        Self {
            boolean: e.can_boolean(),
            operation,
            empty: operation.is_some() && e.boolean_result_empty(),
            can_mask: e.can_mask(),
            masked: e.selected_mask().is_some(),
        }
    }
}

fn action(app: App, cx: &mut Context<'_>, toolbar: bool) -> Div {
    let c = app.colors;
    let hover = cx.signal(false);
    center()
        .h(px(32.))
        .min_w(px(0.))
        .px(px(8.))
        .gap(px(6.))
        .text_size(px(12.))
        .text_color(c.text)
        .rounded(px(6.))
        .cursor_pointer()
        .on_hover(move |active, cx| cx.set(hover, active))
        .bg(hover.map(move |&over| {
            if over {
                c.hover
            } else if toolbar {
                rgba(0)
            } else {
                c.input
            }
        }))
        .when(!toolbar, |button| {
            button.border(px(1.)).border_color(c.border)
        })
}

pub fn boolean_button(app: App, cx: &mut Context<'_>, toolbar: bool) -> Div {
    let compact = toolbar && app.home.mobile();
    let label = app
        .composition
        .map(|s| SharedString::from(t(s.operation.map_or("boolean-operations", Operation::key))));
    menu_button(
        app,
        if toolbar {
            Menu::BooleanTool
        } else {
            Menu::Boolean
        },
        action(app, cx, toolbar)
            .display(app.composition.map(|s| show(s.boolean)))
            .label(label.clone())
            .when(compact, |b| b.h(px(46.)).px(px(6.)).gap(px(4.)))
            .when(!toolbar, |b| b.flex_1())
            .child(icon(icons::COMBINE, 16.))
            .when(!compact, |b| {
                b.child(
                    text(label)
                        .min_w(px(0.))
                        .truncate()
                        .when(!toolbar, |label| label.flex_1()),
                )
            })
            .child(icon(icons::CHEVRON_DOWN, 12.)),
    )
}

pub fn boolean_menu(app: App, cx: &mut Context<'_>, popup: Div) -> Div {
    let c = app.colors;
    let mut popup = popup.w(px(210.)).px(px(5.)).rounded(px(10.)).bg(c.input);
    let mut choices = crate::ui::Choices::new(app, cx, 28., None);
    for op in Operation::ALL {
        let selected = app
            .composition
            .derived(cx, move |s| s.operation == Some(op))
            .expect("selected operation");
        popup = popup.child(
            choices.item(
                row()
                    .px(px(8.))
                    .gap(px(8.))
                    .rounded(px(5.))
                    .cursor_pointer()
                    .bg(selected.map(move |&on| if on { c.selected } else { rgba(0) }))
                    .text_color(selected.map(move |&on| if on { c.accent } else { c.text }))
                    .child(
                        center().w(px(14.)).child(
                            icon(icons::CHECK, 13.)
                                .opacity(selected.map(|&on| if on { 1. } else { 0. })),
                        ),
                    )
                    .child(text(t(op.key()))),
                false,
                move |cx| Edit::Boolean(op).run(app, cx),
            ),
        );
    }
    choices.bind(popup, 5.)
}

pub(super) fn controls(app: App, cx: &mut Context<'_>) -> Div {
    let state = app.composition;
    let mask_icon = state
        .derived(cx, |s| {
            if s.masked {
                icons::UNGROUP
            } else {
                icons::SCAN
            }
            .name()
        })
        .expect("mask icon");
    let mask = action(app, cx, false)
        .flex_1()
        .display(state.map(|s| show(s.masked || s.can_mask)))
        .child(icon(mask_icon, 16.))
        .child(
            text(state.map(|s| {
                SharedString::from(t(if s.masked { "mask-release" } else { "mask-use" }))
            }))
            .truncate(),
        )
        .on_click(move |cx| Edit::Mask.run(app, cx));
    let release = action(app, cx, false)
        .flex_shrink(0.)
        .display(state.map(|s| show(s.operation.is_some() && s.boolean)))
        .child(icon(icons::UNGROUP, 16.))
        .child(text(t("boolean-release")))
        .on_click(move |cx| Edit::Ungroup.run(app, cx));
    section(app)
        .display(state.map(|s| show(s.boolean || s.masked || s.can_mask)))
        .py(px(10.))
        .gap(px(6.))
        .child(
            row()
                .gap(px(6.))
                .child(boolean_button(app, cx, false))
                .child(mask)
                .child(release),
        )
        .child(
            text(t("boolean-empty-result"))
                .text_color(app.colors.muted)
                .display(state.map(|s| show(s.empty))),
        )
}
