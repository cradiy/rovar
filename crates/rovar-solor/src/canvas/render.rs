pub mod color;
mod path;
mod preview;
pub use preview::render as preview;

use super::{
    Gesture,
    interaction::{Action, handles},
    typography,
};
use crate::{
    app::App,
    document::{Asset, Canvas},
    media::Images,
    ui::{Palette, alpha},
};
use anyhow::Result;
use rovar_core::{
    boolean::Contours,
    canvas::{Item, Renderer, Scene},
    effects::backdrop::Filter,
    geometry::{Point, Rect, point},
    image_fill::ImageFill,
    layer::LayerState,
    mask::Outline,
    paint::FillMode,
    path::GeometryKey,
    presentation::scroll::{Node, State},
    scene_index::Index,
    shape::Shape,
    text::TextBuffer,
    viewport::Viewport,
};
use solor::{
    FillRule, PaintContext, Rgba,
    layout::{Origin, Size},
    px, rgb,
};
use std::rc::Rc;

pub fn origin(p: Point) -> Origin {
    Origin {
        x: px(p.x),
        y: px(p.y),
    }
}
pub fn size(w: f32, h: f32) -> Size {
    Size {
        width: px(w.max(0.)),
        height: px(h.max(0.)),
    }
}
pub fn project(view: Viewport, rect: Rect) -> Rect {
    let p = view.project(rect.origin());
    Rect {
        x: p.x,
        y: p.y,
        width: rect.width * view.zoom,
        height: rect.height * view.zoom,
    }
}

enum Element {
    Layer(usize),
    Generated(Box<Shape<Asset>>, Option<Contours>),
    Mask(Viewport, Rc<Outline>, Vec<Element>),
    Group(Vec<Element>, Vec<Element>, LayerState),
}

struct Frame<'a> {
    editor: &'a Canvas,
    index: &'a Index,
    view: Viewport,
    scroll: &'a State,
    typing: Option<usize>,
    paragraphs: &'a typography::Cache,
    images: &'a Images,
}

impl Renderer<Asset, TextBuffer> for Frame<'_> {
    type Element = Element;
    fn draw(
        &mut self,
        id: usize,
        item: Item<'_, Asset, TextBuffer>,
        _: Option<&Node>,
    ) -> Option<Element> {
        match item {
            Item::Group(_) | Item::Shape { paint: false, .. } => None,
            Item::Text(_) if self.typing == Some(id) => None,
            Item::Shape {
                shape, contours, ..
            } if contours.is_some() || !self.index.shapes.contains_key(&id) => {
                Some(Element::Generated(Box::new(shape.clone()), contours))
            }
            _ => Some(Element::Layer(id)),
        }
    }
    fn mask(
        &mut self,
        _: usize,
        view: Viewport,
        children: Vec<Element>,
        outline: Rc<Outline>,
    ) -> Element {
        let offset = (self.editor.view.pan - view.pan) / self.editor.view.zoom;
        let mut adjusted = self.view;
        adjusted.pan -= offset * adjusted.zoom;
        Element::Mask(adjusted, outline, children)
    }
    fn composite(
        &mut self,
        background: Vec<Element>,
        foreground: Vec<Element>,
        state: LayerState,
        _: Option<Filter>,
    ) -> Element {
        Element::Group(background, foreground, state)
    }
}

impl Frame<'_> {
    fn draw_all(&self, cx: &mut PaintContext<'_>, items: Vec<Element>) -> Result<()> {
        for item in items {
            match item {
                Element::Layer(id) => {
                    if let Some(clip) = self.scroll.nodes.get(&id).and_then(|n| n.clip) {
                        let rect = project(self.view, clip);
                        cx.with_clip(origin(rect.origin()), size(rect.width, rect.height), |cx| {
                            self.draw_one(cx, id)
                        })?;
                    } else {
                        self.draw_one(cx, id)?;
                    }
                }
                Element::Generated(shape, contours) => self.shape(cx, &shape, contours)?,
                Element::Mask(view, outline, children) => {
                    let rings = outline.0.iter().map(|ring| {
                        ring.iter()
                            .map(|&p| origin(view.project(p)))
                            .collect::<Vec<_>>()
                    });
                    cx.with_alpha_mask(
                        |cx| cx.fill_contours(rings, rgb(0xffffff), FillRule::EvenOdd),
                        |cx| self.draw_all(cx, children),
                    )?;
                }
                Element::Group(background, foreground, state) => {
                    self.draw_all(cx, background)?;
                    cx.with_blend_mode(color::blend(state.blend), |cx| {
                        cx.with_opacity(state.opacity, |cx| self.draw_all(cx, foreground))
                    })?;
                }
            }
        }
        Ok(())
    }

    fn rect(&self, id: usize, board: Option<usize>, r: Rect) -> Rect {
        let offset = board.map_or(Point::default(), |id| {
            self.editor.boards[self.index.boards[&id]].rect.origin()
        });
        let p = r.origin() + offset - self.scroll.offset(id);
        project(
            self.view,
            Rect {
                x: p.x,
                y: p.y,
                ..r
            },
        )
    }

    fn image_fill(
        &self,
        cx: &mut PaintContext<'_>,
        rect: Rect,
        path: Option<&path::Path>,
        fill: &ImageFill<Asset>,
        opacity: f32,
    ) -> Result<()> {
        let paint = |cx: &mut PaintContext<'_>| self.images.paint_fill(cx, fill, rect, opacity);
        if let Some(path) = path {
            path.clip(cx, paint)
        } else {
            cx.with_clip(origin(rect.origin()), size(rect.width, rect.height), paint)
        }
    }

    fn draw_one(&self, cx: &mut PaintContext<'_>, id: usize) -> Result<()> {
        if let Some(&i) = self.index.boards.get(&id) {
            let board = &self.editor.boards[i];
            let r = self.rect(id, None, board.rect);
            let p = origin(r.origin());
            let bounds = size(r.width, r.height);
            if board.fill_enabled && !board.fill_hidden {
                if board.fill_mode == FillMode::Image {
                    self.image_fill(cx, r, None, &board.image_fill, board.fill_opacity)?;
                } else {
                    cx.fill_rect(
                        p,
                        bounds,
                        color::fill(
                            board.fill_mode,
                            board.color,
                            &board.gradient,
                            board.fill_opacity,
                        ),
                    )?;
                }
            }
            for f in board.fill_layers.iter().filter(|f| f.enabled && !f.hidden) {
                if f.fill_mode == FillMode::Image {
                    self.image_fill(cx, r, None, &f.image_fill, f.opacity)?;
                    continue;
                }
                cx.fill_rect(
                    p,
                    bounds,
                    color::fill(f.fill_mode, f.color, &f.gradient, f.opacity),
                )?;
            }
        } else if let Some(&i) = self.index.shapes.get(&id) {
            self.shape(cx, &self.editor.shapes[i], None)?;
        } else if let Some(&i) = self.index.texts.get(&id) {
            let t = &self.editor.texts[i];
            let rect = self.rect(id, t.board, t.rect);
            self.paragraphs.paint(cx, t, rect, self.view.zoom)?;
        }
        Ok(())
    }

    fn shape(
        &self,
        cx: &mut PaintContext<'_>,
        s: &Shape<Asset>,
        contours: Option<Contours>,
    ) -> Result<()> {
        let rect = self.rect(s.id, s.board, s.rect);
        let mut key = GeometryKey::new(s, self.view.zoom);
        key.contours = contours;
        let path = path::Path::new(rect, s.layer.rotation, key);
        if let Some(asset) = &s.asset {
            path.clip(cx, |cx| self.images.paint(cx, asset, rect))?;
        }
        if s.can_fill() {
            if s.fill_enabled && !s.fill_hidden {
                if s.fill_mode == FillMode::Image {
                    self.image_fill(cx, rect, Some(&path), &s.image_fill, s.fill_opacity)?;
                } else {
                    path.fill(
                        cx,
                        color::fill(s.fill_mode, s.color, &s.gradient, s.fill_opacity),
                    )?;
                }
            }
            for f in s.fill_layers.iter().filter(|f| f.enabled && !f.hidden) {
                if f.fill_mode == FillMode::Image {
                    self.image_fill(cx, rect, Some(&path), &f.image_fill, f.opacity)?;
                    continue;
                }
                path.fill(
                    cx,
                    color::fill(f.fill_mode, f.color, &f.gradient, f.opacity),
                )?;
            }
        }
        for stroke in std::iter::once(&s.stroke)
            .chain(s.stroke_layers.iter())
            .filter(|s| s.enabled && !s.hidden && s.width > 0.)
        {
            let ink = color::ink(
                stroke.fill_mode,
                stroke.color,
                &stroke.gradient,
                stroke.opacity,
            );
            path.stroke(cx, stroke.width * self.view.zoom, stroke.align, ink)?;
        }
        Ok(())
    }
}

fn grid(cx: &mut PaintContext<'_>, view: Viewport, color: Rgba) -> Result<()> {
    let step = (24. * view.zoom).max(12.);
    let mut y = view.pan.y.rem_euclid(step);
    while y < cx.size.height.get() {
        let mut x = view.pan.x.rem_euclid(step);
        while x < cx.size.width.get() {
            cx.fill_rect(origin(point(x.round(), y.round())), size(1., 1.), color)?;
            x += step;
        }
        y += step;
    }
    Ok(())
}

fn outline(
    cx: &mut PaintContext<'_>,
    rect: Rect,
    rotation: f32,
    color: Rgba,
    selected: bool,
) -> Result<()> {
    let corners = handles(rect, rotation)
        .filter(|(h, _)| h.0 != 0 && h.1 != 0)
        .map(|(_, p)| p)
        .collect::<Vec<_>>();
    cx.stroke_polygon(
        corners.iter().copied().map(origin).collect::<Vec<_>>(),
        px(1.),
        color,
    )?;
    if selected {
        for p in corners {
            cx.fill_rect(origin(p - point(3., 3.)), size(6., 6.), color)?;
            cx.fill_rect(origin(p - point(2., 2.)), size(4., 4.), rgb(0xffffff))?;
        }
    }
    Ok(())
}

fn decoration(
    cx: &mut PaintContext<'_>,
    e: &Canvas,
    index: &Index,
    gesture: &Gesture,
    resize: Option<super::ResizeFrame>,
    c: Palette,
) -> Result<()> {
    for board in &e.boards {
        if !index.included.contains(&board.id) {
            continue;
        }
        let r = project(e.view, board.rect);
        if r.y >= 0.
            && r.y < cx.size.height.get() + 24.
            && r.x < cx.size.width.get()
            && r.x + r.width.max(100.) > 0.
        {
            typography::label(
                cx,
                &board.name,
                point(r.x, r.y - 20.),
                r.width.max(24.),
                if e.is_selected(board.id) {
                    c.accent
                } else {
                    c.muted
                },
            )?;
        }
    }
    for id in e.selection_ids() {
        if let Some(r) = e.indexed_world_rect(id, index) {
            let rect = project(e.view, r);
            if e.board_by_id(id).is_none()
                && rect.y > 0.
                && rect.y < cx.size.height.get() + 20.
                && rect.x < cx.size.width.get()
                && rect.x + rect.width > 0.
            {
                let name = crate::layers::label(e, id);
                typography::label(
                    cx,
                    &name,
                    point(rect.x, rect.y - 20.),
                    rect.width.max(24.),
                    c.accent,
                )?;
            }
            if resize.is_none() || e.multi_selection.len() > 1 {
                outline(cx, rect, e.object_rotation(id), c.accent, false)?;
            }
        }
    }
    if let Some(frame) = resize {
        outline(cx, project(e.view, frame.rect), frame.angle, c.accent, true)?;
    }
    if let Some(drag) = &gesture.drag {
        match &drag.action {
            Action::Marquee(m) => {
                let r = project(e.view, m.rect);
                cx.fill_rect(
                    origin(r.origin()),
                    size(r.width, r.height),
                    alpha(c.accent, 30),
                )?;
                outline(cx, r, 0., c.accent, false)?;
            }
            Action::Box(_, rect) => outline(cx, project(e.view, *rect), 0., c.accent, false)?,
            _ => {}
        }
    }
    if let Some(pen) = &gesture.pen {
        for node in pen.nodes() {
            let p = e.view.project(node.anchor);
            cx.fill_circle(origin(p), px(3.5), c.accent)?;
        }
        if let Some(last) = pen.nodes().last()
            && let Some(hover) = pen.hover
        {
            cx.stroke_polyline(
                [
                    origin(e.view.project(last.anchor)),
                    origin(e.view.project(hover)),
                ],
                px(1.),
                c.accent,
            )?;
        }
    }
    Ok(())
}

pub fn paint(app: App, cx: &mut PaintContext<'_>) -> Result<()> {
    let studio = cx.read(app.state)?;
    let Some(editor) = studio.editor() else {
        return Ok(());
    };
    let gesture = &studio.gesture;
    gesture.size.set(cx.size);
    grid(cx, editor.view, app.colors.grid)?;
    let index = editor.scene_index();
    let scroll = State::default();
    gesture.paragraphs.retain(editor);
    let mut frame = Frame {
        editor,
        paragraphs: &gesture.paragraphs,
        images: cx.read(app.images)?,
        index: &index,
        view: editor.view,
        scroll: &scroll,
        typing: gesture.text,
    };
    let scene = Scene {
        index: &index,
        root: None,
        viewport: editor
            .view
            .visible_rect(cx.size.width.get(), cx.size.height.get()),
        scroll: &scroll,
    };
    let draft = gesture.drag.as_ref().and_then(|d| match &d.action {
        Action::Draw(draft) => Some(&draft.shape),
        _ => None,
    });
    let drafts = draft
        .into_iter()
        .chain(gesture.pen.as_ref().map(|p| &p.shape));
    let items = editor.render_canvas(scene, drafts, &mut frame);
    frame.draw_all(cx, items)?;
    decoration(
        cx,
        editor,
        &index,
        gesture,
        *cx.read(app.resize)?,
        app.colors,
    )
}

pub fn present(
    cx: &mut PaintContext<'_>,
    editor: &Canvas,
    root: usize,
    view: Viewport,
    scroll: &State,
    paragraphs: &typography::Cache,
    images: &Images,
) -> Result<()> {
    let Some(rect) = editor.world_rect(root) else {
        return Ok(());
    };
    let index = editor.scene_index();
    let mut frame = Frame {
        editor,
        index: &index,
        view,
        scroll,
        typing: None,
        paragraphs,
        images,
    };
    let scene = Scene {
        index: &index,
        root: Some(root),
        viewport: rect,
        scroll,
    };
    let items = editor.render_canvas(scene, [], &mut frame);
    let bounds = project(view, rect);
    cx.with_clip(
        origin(bounds.origin()),
        size(bounds.width, bounds.height),
        |cx| {
            frame.draw_all(cx, items)?;
            for bar in scroll.bars(root, view.zoom) {
                let r = project(view, bar.bounds);
                cx.fill_rounded_rect(
                    origin(r.origin()),
                    size(r.width, r.height),
                    px(3.),
                    solor::rgba(0x66708580),
                )?;
            }
            Ok(())
        },
    )
}
