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
use solor::{Context, Div, Signal, Styled, component, div, px, rgba, text};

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
        Tool::Arrow => "arrow-up-right",
        Tool::Polygon => "triangle",
        Tool::Star => "star",
        Tool::Pencil => "pencil",
        Tool::Bezier => "pen-tool",
        Tool::Text => "type",
        Tool::Image => "image",
        Tool::Svg => "file-code",
        Tool::Audio => "music",
        Tool::Video => "film",
        Tool::Rectangle => "square",
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ToolGroup {
    Navigation,
    Shapes,
    Pen,
}

impl ToolGroup {
    pub fn items(self) -> &'static [(Tool, &'static str)] {
        match self {
            Self::Navigation => &[(Tool::Move, "tool-move"), (Tool::Hand, "tool-hand")],
            Self::Shapes => create::SHAPES,
            Self::Pen => &[(Tool::Bezier, "tool-pen"), (Tool::Pencil, "tool-pencil")],
        }
    }

    pub fn selection(self, app: App, cx: &mut Context<'_>) -> Signal<Tool> {
        app.state
            .derived(cx, move |s| {
                let Some(editor) = s.editor() else {
                    return self.items()[0].0;
                };
                match self {
                    Self::Navigation if editor.tools.hand => Tool::Hand,
                    Self::Navigation => Tool::Move,
                    Self::Shapes => editor.tools.shape,
                    Self::Pen => editor.tools.pen,
                }
            })
            .expect("selected tool")
    }
}

pub fn toolbar(app: App, cx: &mut Context<'_>) -> Div {
    let c = app.colors;
    let active = app
        .state
        .derived(cx, |s| {
            s.editor().map(|e| e.tools.active(s.gesture.text.is_some()))
        })
        .expect("active tool");
    let button = |current: Signal<Tool>, cx: &mut Context<'_>| {
        let hover = cx.signal(false);
        let state = cx
            .derived(move |r| Ok((*r.read(active)? == Some(*r.read(current)?), *r.read(hover)?)))
            .expect("tool state");
        let picture = current
            .derived(cx, |tool| tool_icon(*tool))
            .expect("tool icon");
        center()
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
            .on_click(move |cx| choose(app, cx, *cx.read(current)?))
            .child(icon(picture, 23.))
    };
    let group = |group: ToolGroup, cx: &mut Context<'_>| {
        let menu = Menu::Tools(group);
        let hover = cx.signal(false);
        let highlighted = cx
            .derived(move |r| Ok(*r.read(hover)? || *r.read(app.menu)? == Some(menu)))
            .expect("tool menu highlight");
        let trigger = center()
            .w(px(18.))
            .h(px(40.))
            .rounded(px(5.))
            .bg(highlighted.map(move |on| if *on { c.hover } else { rgba(0) }))
            .on_hover(move |over, cx| cx.set(hover, over))
            .text_color(c.muted)
            .child(icon("chevron-down", 12.));
        row()
            .gap(px(2.))
            .child(button(group.selection(app, cx), cx))
            .child(menu_button(app, menu, trigger))
    };
    let bar = row()
        .h(px(56.))
        .rounded(px(14.))
        .border(px(1.))
        .border_color(alpha(c.text, 36))
        .bg(c.panel)
        .p(px(7.))
        .gap(px(6.))
        .on_pointer_down(|_, _| Ok(()))
        .child(group(ToolGroup::Navigation, cx))
        .child(div().w(px(1.)).h(px(24.)).mx(px(2.)).bg(c.border))
        .child(button(cx.signal(Tool::Board), cx))
        .child(group(ToolGroup::Shapes, cx))
        .child(group(ToolGroup::Pen, cx))
        .child(button(cx.signal(Tool::Text), cx));
    div()
        .absolute()
        .inset_x(px(0.))
        .pointer_events(solor::style::PointerEvents::None)
        .bottom(px(18.))
        .flex_row()
        .justify_center()
        .child(bar.child(crate::inspector::boolean_button(app, cx, true)))
}
