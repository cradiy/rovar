use super::{
    interaction::{commit_shape, shape, split},
    tool_icon,
};
use crate::{app::App, media};
use anyhow::Result;
use rovar_core::{
    drawing::Draft,
    geometry::{Point, Rect, point},
    tools::{DrawTool, Tool},
};
use rovar_i18n::t;
use solor::Context;
use solor_widgets::MenuItem;

pub const SHAPES: &[(Tool, &str)] = &[
    (Tool::Rectangle, "shape-rectangle"),
    (Tool::Ellipse, "shape-ellipse"),
    (Tool::Line, "shape-line"),
    (Tool::Arrow, "shape-arrow"),
    (Tool::Polygon, "shape-polygon"),
    (Tool::Star, "shape-star"),
    (Tool::Image, "shape-image"),
];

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
    if tool == Tool::Image {
        return image(app, cx, Some(origin));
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

pub(super) fn image(app: App, cx: &mut Context<'_>, origin: Option<Point>) -> Result<()> {
    let Some(target) = cx.read(app.state)?.editing_page() else {
        return Ok(());
    };
    cx.spawn(move |cx| async move {
        let asset = match media::choose_image(t("shape-image")).await {
            Ok(Some(asset)) => asset,
            Ok(None) => return Ok(()),
            Err(error) => return cx.set(app.error, format!("{error:#}")),
        };
        cx.update_in_place(app.state, |studio| {
            if studio.editing_page().as_ref() != Some(&target) {
                return;
            }
            studio.cancel_gesture();
            studio.gesture.pen = None;
            let size = studio.gesture.size.get();
            let Some(e) = studio.editor_mut() else { return };
            let (w, h) = (size.width.get(), size.height.get());
            let [width, height] = asset.placement_size([w - 294. - 302., h - 160.], e.view.zoom);
            let at = origin.unwrap_or_else(|| {
                e.view.unproject(point((w + 294. - 302.) * 0.5, h * 0.5))
                    - point(width, height) * 0.5
            });
            let mut item = shape(e, asset.kind(), at);
            item.rect = Rect {
                x: at.x,
                y: at.y,
                width,
                height,
            };
            item.name = asset.name();
            item.fill_enabled = false;
            item.layer.aspect_locked = true;
            item.asset = Some(asset);
            commit_shape(e, item);
            studio.changed();
        })
    })
    .detach();
    Ok(())
}
