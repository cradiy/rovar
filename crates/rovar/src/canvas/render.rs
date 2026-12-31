pub mod color;
mod connections;
mod dimensions;
mod effects;
mod guides;
mod path;
mod preview;
pub(crate) use preview::COVER_PADDING;
mod vector;
pub(super) use preview::rasterize;
pub use preview::{board_previews, render as preview};

use super::{
    Gesture,
    interaction::{Action, handles},
    typography,
};
use crate::{
    app::App,
    document::{Asset, Canvas},
    media::Surface,
    ui::{Palette, alpha},
};
use anyhow::Result;
use rovar_core::{
    boolean::Contours,
    canvas::{Item, Renderer, Scene},
    effects::backdrop::Filter,
    geometry::{Point, Rect, point},
    image_fill::{
        ImageFill,
        crop::{Crop, Target},
    },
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

fn screen(size: Size) -> Rect {
    Rect {
        x: 0.,
        y: 0.,
        width: size.width.get(),
        height: size.height.get(),
    }
}

enum Element {
    Layer(usize),
    Generated(Box<Shape<Asset>>, Option<Contours>),
    Mask(Viewport, Rc<Outline>, Vec<Element>),
    Group(Vec<Element>, Vec<Element>, LayerState),
    Backdrop(Vec<Element>, Box<Filter>),
}

struct Frame<'a> {
    editor: &'a Canvas,
    index: &'a Index,
    view: Viewport,
    clip: Rect,
    scroll: &'a State,
    typing: Option<usize>,
    selected_text: Option<usize>,
    vector: Option<usize>,
    crop: Option<&'a Crop<Asset>>,
    paragraphs: &'a typography::Cache,
    media: Surface<'a>,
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
        filter: Option<Filter>,
    ) -> Element {
        if let Some(mut filter) = filter {
            // The presentation fits the board to the window independently of the canvas.
            let from = self.editor.view;
            if self.view != from {
                let factor = self.view.zoom / from.zoom;
                let map = Viewport {
                    zoom: factor,
                    pan: self.view.pan - from.pan * factor,
                };
                filter.region.rect = project(map, filter.region.rect);
                filter.region.corners = filter.region.corners.map(|v| v * factor);
                filter.clip = filter.clip.map(|r| project(map, r));
                filter.radius *= factor;
            }
            return Element::Backdrop(foreground, Box::new(filter));
        }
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
                Element::Backdrop(artwork, filter) => {
                    cx.with_layer(|cx| {
                        self.draw_all(cx, artwork)?;
                        effects::background(cx, *filter, self.clip)
                    })?;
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
        layer: (usize, usize),
        fill: &ImageFill<Asset>,
        opacity: f32,
    ) -> Result<()> {
        let fill = self
            .crop
            .filter(|c| matches!(c.target, Target::Fill(i) if (c.id, i) == layer))
            .map_or(fill, |c| &c.image);
        let paint = |cx: &mut PaintContext<'_>| {
            self.media
                .images
                .paint_placed(cx, fill, rect, opacity, path.map_or(0., |p| p.rotation))
        };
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
            self.effects(cx, id, r, 0., 0., |cx| self.board(cx, board, r))?;
        } else if let Some(&i) = self.index.shapes.get(&id) {
            self.shape(cx, &self.editor.shapes[i], None)?;
        } else if let Some(&i) = self.index.texts.get(&id) {
            let t = &self.editor.texts[i];
            let rect = self.rect(id, t.board, t.rect);
            self.effects(cx, id, rect, t.layer.rotation, 0., |cx| {
                self.paragraphs.paint(cx, t, rect, self.view.zoom)
            })?;
            if self.selected_text == Some(id) && t.editor.has_style_selection() {
                self.paragraphs
                    .paint_selection(cx, t, rect, self.media.colors.accent)?;
            }
        }
        Ok(())
    }

    fn board(
        &self,
        cx: &mut PaintContext<'_>,
        board: &rovar_core::shape::Artboard<Asset>,
        r: Rect,
    ) -> Result<()> {
        let id = board.id;
        let p = origin(r.origin());
        let bounds = size(r.width, r.height);
        if board.fill_enabled && !board.fill_hidden {
            if board.fill_mode == FillMode::Image {
                self.image_fill(cx, r, None, (id, 0), &board.image_fill, board.fill_opacity)?;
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
        for (i, f) in board
            .fill_layers
            .iter()
            .enumerate()
            .filter(|(_, f)| f.enabled && !f.hidden)
        {
            if f.fill_mode == FillMode::Image {
                self.image_fill(cx, r, None, (id, i + 1), &f.image_fill, f.opacity)?;
                continue;
            }
            cx.fill_rect(
                p,
                bounds,
                color::fill(f.fill_mode, f.color, &f.gradient, f.opacity),
            )?;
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
        self.effects(cx, s.id, rect, s.layer.rotation, s.stroke_outset(), |cx| {
            self.shape_artwork(cx, s, rect, &path)
        })?;
        if self.vector == Some(s.id) && s.editable_closed() {
            let color = alpha(self.media.colors.accent, 166);
            path.fill(cx, solor::diagonal_stripes(color, px(1.), px(10.))?)?;
        }
        Ok(())
    }

    fn shape_artwork(
        &self,
        cx: &mut PaintContext<'_>,
        s: &Shape<Asset>,
        rect: Rect,
        path: &path::Path,
    ) -> Result<()> {
        if let Some(asset) = &s.asset {
            path.clip(cx, |cx| {
                if s.kind.is_playable() {
                    self.media.paint(cx, s.id, asset, rect, self.view.zoom)
                } else {
                    let image = ImageFill::media(s);
                    let fill = self
                        .crop
                        .filter(|c| c.id == s.id && matches!(c.target, Target::Media))
                        .map_or(&image, |c| &c.image);
                    self.media
                        .images
                        .paint_placed(cx, fill, rect, 1., path.rotation)
                }
            })?;
        }
        if s.can_fill() {
            if s.fill_enabled && !s.fill_hidden {
                if s.fill_mode == FillMode::Image {
                    self.image_fill(
                        cx,
                        rect,
                        Some(path),
                        (s.id, 0),
                        &s.image_fill,
                        s.fill_opacity,
                    )?;
                } else {
                    path.fill(
                        cx,
                        color::fill(s.fill_mode, s.color, &s.gradient, s.fill_opacity),
                    )?;
                }
            }
            for (i, f) in s
                .fill_layers
                .iter()
                .enumerate()
                .filter(|(_, f)| f.enabled && !f.hidden)
            {
                if f.fill_mode == FillMode::Image {
                    self.image_fill(
                        cx,
                        rect,
                        Some(path),
                        (s.id, i + 1),
                        &f.image_fill,
                        f.opacity,
                    )?;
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
            let align = s.stroke_alignment(stroke);
            path.stroke(cx, stroke.width * self.view.zoom, align, ink)?;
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
    let screen = screen(cx.size);
    for board in &e.boards {
        if !index.included.contains(&board.id) {
            continue;
        }
        let label = typography::Label::board(e.view, board.rect);
        if label.visible(screen) {
            label.paint(
                cx,
                &board.name,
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
            let label = typography::Label::selection(
                e.view,
                rovar_core::geometry::bounds(r, e.object_rotation(id)),
            );
            if e.board_by_id(id).is_none() && label.visible(screen) {
                label.paint(cx, &crate::layers::label(e, id), c.accent)?;
            }
            if let Some(shape) = e
                .selected_shape()
                .filter(|s| s.id == id && s.kind.is_line() && s.points.0.len() >= 2)
                && e.vector_edit.is_none()
            {
                for end in 0..2 {
                    let p = e
                        .view
                        .project(e.board_origin(shape.board) + shape.display_path_point(end));
                    vector::dot(cx, p, 4., c.accent, true, false)?;
                }
            } else if e.vector_edit != Some(id) && (resize.is_none() || e.multi_selection.len() > 1)
            {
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
    vector::paint(cx, e, gesture, c.accent)?;
    dimensions::paint(cx, e, gesture, c)
}

fn crop_guides(cx: &mut PaintContext<'_>, frame: &Frame<'_>, crop: &Crop<Asset>) -> Result<()> {
    use rovar_core::geometry::{around, center};
    let rect = project(frame.view, crop.frame);
    let angle = crop.rotation;
    let c = frame.media.colors;
    let at = |u: f32, v: f32| {
        origin(around(
            rect.origin() + point(u * rect.width, v * rect.height),
            center(rect),
            angle,
        ))
    };
    if matches!(crop.target, Target::Action { .. }) {
        // The action's image is a temporary preview. Leave the target's
        // normal fill and the other action steps untouched.
        cx.with_alpha_mask(
            |cx| {
                cx.fill_polygon(
                    [at(0., 0.), at(1., 0.), at(1., 1.), at(0., 1.)],
                    rgb(0xffffff),
                )
            },
            |cx| {
                frame
                    .media
                    .images
                    .paint_placed(cx, &crop.image, rect, 1., angle)
            },
        )?;
    }
    outline(cx, rect, angle, c.accent, false)?;
    for f in [1. / 3., 2. / 3.] {
        for segment in [[at(f, 0.), at(f, 1.)], [at(0., f), at(1., f)]] {
            cx.stroke_polyline(segment, px(1.), alpha(c.text, 48))?;
        }
    }
    Ok(())
}

pub fn paint(app: App, cx: &mut PaintContext<'_>) -> Result<()> {
    let studio = cx.read(app.state)?;
    let review = studio.review_editor();
    let Some(editor) = review.or_else(|| studio.editor()) else {
        return Ok(());
    };
    let gesture = &studio.gesture;
    gesture.size.set(cx.size);
    grid(cx, editor.view, app.colors.grid)?;
    let index = editor.scene_index();
    let scroll = State::default();
    gesture.paragraphs.retain(editor);
    let images = cx.read(app.images)?;
    images.begin_frame(editor.view);
    let mut frame = Frame {
        editor,
        paragraphs: &gesture.paragraphs,
        media: Surface {
            images,
            playback: Some(&studio.playback),
            colors: app.colors,
        },
        index: &index,
        view: editor.view,
        clip: screen(cx.size),
        scroll: &scroll,
        typing: gesture.text,
        selected_text: editor.selected_text.filter(|_| review.is_none()),
        vector: editor.vector_edit,
        crop: gesture.crop.as_deref(),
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
    if review.is_some() {
        for id in editor.selection_ids() {
            if let Some(rect) = editor.world_rect(id) {
                outline(
                    cx,
                    project(editor.view, rect),
                    editor.object_rotation(id),
                    app.colors.accent,
                    false,
                )?;
            }
        }
        return Ok(());
    }
    if let Some(crop) = frame.crop {
        return crop_guides(cx, &frame, crop);
    }
    if studio.grid_guides
        && let Some(tab) = studio.tab()
    {
        guides::paint(cx, tab, editor, app.colors.accent)?;
    }
    decoration(
        cx,
        editor,
        &index,
        gesture,
        *cx.read(app.resize)?,
        app.colors,
    )?;
    super::corners::paint(cx, studio, app.colors)?;
    super::spacing::paint(cx, editor, gesture, app.colors)?;
    if let Some(points) = *cx.read(app.paint.points)? {
        points.paint(cx, editor.view, app.colors)?;
    }
    if *cx.read(app.prototype.enabled)? {
        connections::paint(app, cx, editor, &index, gesture)?;
    }
    if *cx.read(app.picker.open)?
        && let Some((_, id)) = *cx.read(app.picker.preview)?
        && let Some(rect) = editor.world_rect(id)
    {
        outline(
            cx,
            project(editor.view, rect),
            editor.object_rotation(id),
            app.colors.accent,
            false,
        )?;
    }
    Ok(())
}

pub fn present(
    cx: &mut PaintContext<'_>,
    editor: &Canvas,
    root: Option<usize>,
    view: Viewport,
    scroll: &State,
    paragraphs: &typography::Cache,
    media: Surface<'_>,
) -> Result<()> {
    let rect = if let Some(id) = root {
        let Some(rect) = editor.world_rect(id) else {
            return Ok(());
        };
        rect
    } else {
        // A boardless page can still contain artwork on the free canvas.
        view.visible_rect(cx.size.width.get(), cx.size.height.get())
    };
    let index = editor.scene_index();
    let bounds = project(view, rect);
    let mut frame = Frame {
        editor,
        index: &index,
        view,
        clip: bounds.intersect(screen(cx.size)),
        scroll,
        typing: None,
        selected_text: None,
        vector: None,
        crop: None,
        paragraphs,
        media,
    };
    let scene = Scene {
        index: &index,
        root,
        viewport: rect,
        scroll,
    };
    let items = editor.render_canvas(scene, [], &mut frame);
    cx.with_clip(
        origin(bounds.origin()),
        size(bounds.width, bounds.height),
        |cx| {
            frame.draw_all(cx, items)?;
            for bar in root.into_iter().flat_map(|id| scroll.bars(id, view.zoom)) {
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
