use super::{
    interaction::{commit_shape, shape, split},
    tool_icon,
};
use crate::{app::App, media};
use anyhow::Result;
use rovar_core::{
    drawing::Draft,
    geometry::{Point, Rect, point},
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
        return import(app, cx, kind, Some(origin));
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

pub(super) fn import(
    app: App,
    cx: &mut Context<'_>,
    kind: ShapeKind,
    origin: Option<Point>,
) -> Result<()> {
    let Some(target) = cx.read(app.state)?.editing_page() else {
        return Ok(());
    };
    let (left, right) = super::insets(app, cx)?;
    cx.spawn(move |cx| async move {
        let label = if kind == ShapeKind::Svg {
            t("svg-import")
        } else {
            super::shape_label(kind)
        };
        let imported = match media::choose(label, kind).await {
            Ok(Some(asset)) => asset,
            Ok(None) => return Ok(()),
            Err(error) => return cx.set(app.error, format!("{error:#}")),
        };
        let rect = cx.update_in_place(app.state, |studio| {
            if studio.editing_page().as_ref() != Some(&target) {
                return None;
            }
            studio.cancel_gesture();
            studio.gesture.pen = None;
            let size = studio.gesture.size.get();
            let e = studio.editor()?;
            let (w, h) = (size.width.get(), size.height.get());
            let [width, height] = rovar_core::asset::placement_size(
                imported.size,
                [w - left - right, h - 160.],
                e.view.zoom,
            );
            let at = origin.unwrap_or_else(|| {
                e.view.unproject(point((w + left - right) * 0.5, h * 0.5))
                    - point(width, height) * 0.5
            });
            Some(Rect {
                x: at.x,
                y: at.y,
                width,
                height,
            })
        })?;
        let Some(rect) = rect else { return Ok(()) };
        let pending = super::svg::Pending {
            target,
            imported,
            rect,
        };
        if pending.imported.nodes.is_empty() {
            cx.update_in_place(app.state, |s| pending.insert(s, false))
        } else {
            cx.update_in_place(app.svg.pending, |v| *v = Some(pending))?;
            cx.set(app.svg.open, true)
        }
    })
    .detach();
    Ok(())
}
