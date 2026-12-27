mod clipboard;
mod commands;
mod create;
mod interaction;
pub mod render;
mod typography;

pub use clipboard::Clipboard;
pub use commands::{Edit, MenuTarget, menu as context_menu};
pub use create::SHAPES;
pub use interaction::{Gesture, ResizeFrame, key, select, shape_label};
pub use typography::{Cache, measure};

use crate::{
    app::App,
    ui::{Menu, alpha, center, icon, menu_button, row},
};
use anyhow::Result;
use rovar_core::{
    geometry::{point, union},
    tools::Tool,
};
use rovar_i18n::t;
use solor::{Context, Div, Styled, component, div, px, rgba, text};

pub fn choose(app: App, cx: &mut Context<'_>, tool: Tool) -> Result<()> {
    cx.set(app.menu, None)?;
    cx.focus(app.focus)?;
    if tool == Tool::Image {
        return create::image(app, cx, None);
    }
    cx.update_in_place(app.state, |studio| {
        studio.gesture.pen = None;
        if let Some(editor) = studio.editor_mut() {
            editor.tools.choose(tool);
        }
    })
}

pub fn zoom(app: App, cx: &mut Context<'_>, value: f32) -> Result<()> {
    cx.set(app.menu, None)?;
    cx.update_in_place(app.state, |studio| {
        let dims = studio.gesture.size.get();
        let (width, height) = (dims.width.get(), dims.height.get());
        if let Some(editor) = studio.editor_mut() {
            if value > 0. {
                editor.view.zoom_at(point(width / 2., height / 2.), value);
            } else if let Some(bounds) = editor
                .layer_ids()
                .into_iter()
                .filter_map(|id| editor.world_bounds(id))
                .reduce(union)
            {
                editor.view.frame(bounds, true, width, height, (294., 302.));
            }
            studio.changed();
        }
    })
}

fn surface(app: App, cx: &mut Context<'_>) -> Div {
    let c = app.colors;
    let canvas = div()
        .w_full()
        .h_full()
        .overflow_hidden()
        .paint(move |cx| render::paint(app, cx))
        .child(
            div()
                .display(app.state.map(|s| {
                    crate::ui::show(
                        s.editor().is_some_and(|e| {
                            e.shapes.is_empty() && e.texts.is_empty() && e.boards.is_empty()
                        }) && s.gesture.idle(),
                    )
                }))
                .absolute()
                .inset(px(0.))
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(12.))
                .text_color(c.muted)
                .child(icon("frame", 32.))
                .child(text(t("canvas-empty")).text_size(px(13.))),
        );
    interaction::bind(app, cx, canvas)
}

pub fn view(app: App) -> Div {
    div()
        .absolute()
        .inset(px(0.))
        .overflow_hidden()
        .child(
            context_menu(
                app,
                move || component(move |cx| surface(app, cx)),
                MenuTarget::Canvas,
            )
            .absolute()
            .inset(px(0.)),
        )
        .child_when_some(app.state.map(|s| s.gesture.text), move |&id| {
            component(move |cx| typography::input(app, cx, id))
        })
}

pub fn tool_icon(tool: Tool) -> &'static str {
    match tool {
        Tool::Move => "mouse-pointer-2",
        Tool::Hand => "hand",
        Tool::Board => "frame",
        Tool::Ellipse => "circle",
        Tool::Line => "minus",
        Tool::Arrow => "arrow-up",
        Tool::Polygon => "triangle",
        Tool::Star => "star",
        Tool::Pencil => "pencil",
        Tool::Bezier => "pen-tool",
        Tool::Text => "type",
        Tool::Image => "image",
        _ => "square",
    }
}

pub fn toolbar(app: App, cx: &mut Context<'_>) -> Div {
    let c = app.colors;
    let mut bar = row()
        .h(px(56.))
        .rounded(px(14.))
        .border(px(1.))
        .border_color(alpha(c.text, 36))
        .bg(c.panel)
        .p(px(7.))
        .gap(px(6.))
        .on_pointer_down(|_, _| Ok(()));
    for (tools, menu) in [
        (&[Tool::Move, Tool::Hand][..], Some(Menu::Move)),
        (&[Tool::Board][..], None),
        (
            &[
                Tool::Rectangle,
                Tool::Ellipse,
                Tool::Line,
                Tool::Arrow,
                Tool::Polygon,
                Tool::Star,
            ][..],
            Some(Menu::Draw),
        ),
        (&[Tool::Bezier, Tool::Pencil][..], Some(Menu::Pen)),
        (&[Tool::Text][..], None),
    ] {
        let current = app
            .state
            .derived(cx, move |s| {
                s.editor().map_or(tools[0], |e| match menu {
                    Some(Menu::Move) if e.tools.hand => Tool::Hand,
                    Some(Menu::Draw) => e.tools.shape,
                    Some(Menu::Pen) => e.tools.pen,
                    _ => tools[0],
                })
            })
            .expect("current tool");
        let hover = cx.signal(false);
        let state = cx
            .derived(move |r| {
                let studio = r.read(app.state)?;
                let tool = *r.read(current)?;
                let active = studio
                    .editor()
                    .is_some_and(|e| e.tools.active(studio.gesture.text.is_some()) == tool);
                Ok((active, *r.read(hover)?))
            })
            .expect("tool state");
        let picture = current
            .derived(cx, |tool| tool_icon(*tool))
            .expect("tool icon");
        let control = center()
            .size(px(40.))
            .rounded(px(8.))
            .cursor_pointer()
            .bg(state.map(move |(active, hover)| {
                if *active {
                    c.accent
                } else if *hover {
                    c.hover
                } else {
                    rgba(0)
                }
            }))
            .text_color(state.map(move |(active, _)| if *active { c.on_accent } else { c.text }))
            .on_hover(move |v, cx| cx.set(hover, v))
            .on_click(move |cx| choose(app, cx, *cx.read(current)?));
        let control = control.child(crate::ui::icon(picture, 21.));
        let group = row().child(control).when_some(menu, |group, menu| {
            group.child(menu_button(
                app,
                menu,
                center()
                    .w(px(22.))
                    .h(px(36.))
                    .text_color(c.muted)
                    .child(icon("chevron-down", 12.)),
            ))
        });
        bar = bar.child(group);
        if menu == Some(Menu::Move) {
            bar = bar.child(div().w(px(1.)).h(px(24.)).bg(c.border));
        }
    }
    div()
        .absolute()
        .inset_x(px(0.))
        .pointer_events(solor::style::PointerEvents::None)
        .bottom(px(18.))
        .flex_row()
        .justify_center()
        .child(bar.child(crate::inspector::boolean_button(app, cx, true)))
}
