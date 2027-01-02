use super::{
    interaction::{commit_shape, shape, split},
    toolbar::info,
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
    let action = |tool| {
        let item = info(tool);
        let label = if tool == Tool::Svg {
            "SVG"
        } else {
            t(item.label)
        };
        MenuItem::action(label, move |cx| insert(app, cx, tool)).icon(item.icon)
    };
    let items = vec![
        action(Tool::Board),
        action(Tool::Text),
        action(Tool::Rectangle),
        action(Tool::Ellipse),
        action(Tool::Line),
        action(Tool::Arrow),
        action(Tool::Polygon),
        action(Tool::Star),
        MenuItem::separator(),
        action(Tool::Image),
        action(Tool::Svg),
        action(Tool::Video),
        action(Tool::Audio),
    ];
    MenuItem::submenu(t("context-create"), items).icon(crate::ui::icons::PLUS)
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
