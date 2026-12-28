mod clipboard;
mod commands;
pub(crate) mod corners;
mod create;
pub(crate) mod crop;
pub(crate) mod gradient;
pub(crate) mod import;
mod interaction;
mod picking;
pub mod render;
mod spacing;
pub(crate) mod typography;
pub(crate) mod vector;

pub use clipboard::Clipboard;
pub(crate) use clipboard::copy;
pub use commands::{Edit, MenuTarget, menu as context_menu};
pub use create::SHAPES;
pub(crate) use interaction::review;
pub use interaction::{Gesture, ResizeFrame, key, modifiers, select, shape_label};
pub use picking::LayerPicker;
pub use typography::{Cache, font_families, measure};

use crate::{
    app::App,
    ui::{Menu, alpha, center, icon, menu_button, row},
};
use anyhow::Result;
use rovar_core::{geometry::Point, tools::Tool};
use rovar_i18n::t;
use solor::{Context, Div, Styled, component, div, px, rgba, text};

pub fn choose(app: App, cx: &mut Context<'_>, tool: Tool) -> Result<()> {
    cx.set(app.menu, None)?;
    cx.focus(app.focus)?;
    if let Some(kind) = create::media_kind(tool) {
        return app.imports.start(app, cx, kind, None);
    }
    cx.update_in_place(app.state, |studio| {
        studio.gesture.pen = None;
        if let Some(editor) = studio.editor_mut() {
            editor.end_vector_edit();
            editor.tools.choose(tool);
        }
    })
}

pub fn insets(app: App, cx: &Context<'_>) -> Result<(f32, f32)> {
    Ok(panel_insets(
        *cx.read(app.assets.sidebar)?,
        *cx.read(app.assets.inspector)?,
    ))
}

pub fn panel_insets(left: bool, right: bool) -> (f32, f32) {
    (if left { 294. } else { 0. }, if right { 302. } else { 0. })
}

#[derive(Clone, Copy)]
pub enum Zoom {
    In,
    Out,
    Fit,
    Selection,
    Scale(f32),
}

pub fn zoom(app: App, cx: &mut Context<'_>, action: Zoom) -> Result<()> {
    cx.set(app.menu, None)?;
    cx.focus(app.focus)?;
    set_zoom(app, cx, action, true)
}

pub fn set_zoom(app: App, cx: &mut Context<'_>, action: Zoom, commit: bool) -> Result<()> {
    let insets = insets(app, cx)?;
    cx.update_in_place(app.state, |studio| {
        if studio.gesture.drag.is_some() {
            return;
        }
        let dims = studio.gesture.size.get();
        let (width, height) = (dims.width.get(), dims.height.get());
        if let Some(editor) = studio.editor_mut() {
            let factor = match action {
                Zoom::In => Some(1.25),
                Zoom::Out => Some(0.8),
                Zoom::Scale(v) => Some(v / editor.view.zoom),
                Zoom::Fit | Zoom::Selection => None,
            };
            if let Some(factor) = factor {
                editor.view.zoom_center(factor, width, height, insets);
            } else if let Some(r) = editor.content_bounds(matches!(action, Zoom::Selection)) {
                editor.view.frame(r, true, width, height, insets);
            }
            if commit {
                studio.schedule_save();
            }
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

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Inline {
    Corner(corners::Input),
    Gap {
        index: usize,
        pos: Point,
        horizontal: bool,
    },
}

impl Inline {
    fn input(self, app: App) -> Div {
        let (pos, color) = match self {
            Self::Corner(input) => (input.pos, app.colors.accent),
            Self::Gap { pos, .. } => (pos, app.colors.component),
        };
        div()
            .absolute()
            .left(px(pos.x))
            .top(px(pos.y))
            .w(px(76.))
            .h(px(26.))
            .bg(app.colors.panel)
            .border(px(1.))
            .border_color(color)
            .rounded(px(5.))
            .focusable()
            .on_focus_within(move |within, cx| {
                if !within && cx.read(app.state)?.gesture.inline == Some(self) {
                    cx.update_in_place(app.state, |s| s.gesture.inline = None)?;
                }
                Ok(())
            })
            .child(crate::inspector::canvas_input(app, self))
    }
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
        .child_when_some(app.state.map(|s| s.gesture.inline), move |&input| {
            input.input(app)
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
        Tool::Svg => "file-code",
        Tool::Audio => "music",
        Tool::Video => "film",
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
