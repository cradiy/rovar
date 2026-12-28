use super::{
    interaction::{commit_shape, shape, split},
    tool_icon,
};
use crate::app::App;
use anyhow::Result;
use rovar_core::{
    drawing::Draft,
    geometry::{Rect, point},
    shape::ShapeKind,
    tools::{DrawTool, Tool},
};
use rovar_i18n::t;
use solor::Context;
use solor_widgets::MenuItem;

pub const SHAPES: &[(Tool, &str)] = &[
    (Tool::Rectangle, "shape-rectangle"),
    (Tool::Line, "shape-line"),
    (Tool::Arrow, "shape-arrow"),
    (Tool::Ellipse, "shape-ellipse"),
    (Tool::Polygon, "shape-polygon"),
    (Tool::Star, "shape-star"),
    (Tool::Svg, "svg-import"),
    (Tool::Image, "shape-image"),
    (Tool::Video, "shape-video"),
    (Tool::Audio, "shape-audio"),
];

pub(super) fn media_kind(tool: Tool) -> Option<ShapeKind> {
    match tool {
        Tool::Svg => Some(ShapeKind::Svg),
        Tool::Image => Some(ShapeKind::Image),
        Tool::Video => Some(ShapeKind::Video),
        Tool::Audio => Some(ShapeKind::Audio),
        _ => None,
    }
}

pub(super) fn menu(app: App) -> MenuItem {
    let items = [(Tool::Board, "artboard"), (Tool::Text, "text-box")]
        .into_iter()
        .chain(SHAPES.iter().copied())
        .map(|(tool, label)| {
            MenuItem::action(t(label), move |cx| insert(app, cx, tool)).icon(tool_icon(tool))
        })
        .collect();
    MenuItem::submenu(t("context-create"), items).icon("plus")
}

fn insert(app: App, cx: &mut Context<'_>, tool: Tool) -> Result<()> {
    cx.focus(app.focus)?;
    let origin = cx.read(app.state)?.gesture.context_origin;
    if let Some(kind) = media_kind(tool) {
        return app.imports.start(app, cx, kind, Some(origin));
    }
    cx.update_in_place(app.state, |studio| {
        let Some((editor, gesture)) = split(studio) else {
            return;
        };
        editor.tools.choose(tool);
        let Some(draw) = editor.tools.drawing else {
            return;
        };
        let (width, height) = match draw {
            DrawTool::Board => (400., 300.),
            DrawTool::Text => (200., 48.),
            DrawTool::Shape(kind) if kind.is_line() => (100., 0.),
            DrawTool::Shape(_) => (100., 100.),
        };
        let rect = Rect {
            x: origin.x,
            y: origin.y,
            width,
            height,
        };
        if let DrawTool::Shape(kind) = draw {
            let mut draft = Draft::new(shape(editor, kind, origin), origin, None);
            if kind.is_line() {
                draft.set_line_end(origin + point(width, 0.));
            } else {
                draft.shape.rect = rect;
            }
            commit_shape(editor, draft.shape);
        } else {
            gesture.insert_box(editor, draw, rect);
        }
        studio.changed();
    })
}
