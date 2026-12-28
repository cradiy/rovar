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
mod toolbar;
pub(crate) mod typography;
pub(crate) mod vector;

pub use clipboard::Clipboard;
pub(crate) use clipboard::copy;
pub use commands::{Edit, MenuTarget, menu as context_menu};
pub(crate) use interaction::review;
pub use interaction::{Gesture, ResizeFrame, key, modifiers, select};
pub use picking::LayerPicker;
pub use toolbar::{ToolGroup, shape_label, shape_symbol, toolbar};
pub use typography::{Cache, font_families, measure};

use crate::{app::App, ui::icon};
use anyhow::Result;
use rovar_core::{geometry::Point, tools::Tool};
use rovar_i18n::t;
use solor::{Context, Div, Styled, component, div, px, text};

pub fn choose(app: App, cx: &mut Context<'_>, tool: Tool) -> Result<()> {
    cx.set(app.menu, None)?;
    cx.focus(app.focus)?;
    let import = create::media_kind(tool);
    cx.update_in_place(app.state, |studio| {
        if !studio.gesture.idle() || studio.gesture.text.is_some() {
            studio.cancel_gesture();
        }
        let Some(editor) = studio.editor_mut() else {
            return;
        };
        if !matches!(tool, Tool::Move | Tool::Hand) {
            editor.end_vector_edit();
        }
        editor
            .tools
            .choose(if import.is_some() { Tool::Move } else { tool });
    })?;
    if let Some(kind) = import {
        app.imports.start(app, cx, kind, None)?;
    }
    Ok(())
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
