use super::{App, Canvas, Menu, center, icon, menu_button, row, section, show};
use crate::canvas::Edit;
use rovar_core::boolean::Operation;
use rovar_i18n::t;
use solor::{Context, Div, SharedString, Styled, px, rgba, text};

#[derive(Clone, Copy, Default, PartialEq)]
pub struct Composition {
    pub boolean: bool,
    pub operation: Option<Operation>,
    pub can_mask: bool,
    pub masked: bool,
}

impl From<&Canvas> for Composition {
    fn from(e: &Canvas) -> Self {
        Self {
            boolean: e.can_boolean(),
            operation: e
                .boolean_target()
                .and_then(|id| e.hierarchy.groups[&id].boolean),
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
        .px(px(if toolbar { 8. } else { 5. }))
        .gap(px(if toolbar { 6. } else { 4. }))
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
            .when(!toolbar, |b| b.flex_1())
            .child(icon("combine", 16.))
            .child(
                text(label)
                    .min_w(px(0.))
                    .truncate()
                    .when(!toolbar, |label| label.flex_1()),
            )
            .child(icon("chevron-down", 10.)),
    )
}

pub(super) fn controls(app: App, cx: &mut Context<'_>) -> Div {
    let state = app.composition;
    let mask_icon = state
        .derived(cx, |s| if s.masked { "ungroup" } else { "scan" })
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
        .display(state.map(|s| show(s.operation.is_some() && s.boolean)))
        .child(icon("ungroup", 16.))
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
                .display(
                    app.state
                        .map(|s| show(s.editor().is_some_and(Canvas::boolean_result_empty))),
                ),
        )
}
