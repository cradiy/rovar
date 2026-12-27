use super::{Edit, choose, commands::context_target, zoom};
use anyhow::Result;
use rovar_core::{
    drawing::{BezierDraft, Draft},
    geometry::{Point, Rect, around, center, point, snap_line},
    history::Change,
    selection::{
        Marquee, drag_rect,
        resize::{Drag, Handle, Item},
    },
    shape::{Shape, ShapeKind},
    text::TextBuffer,
    tools::{DrawTool, Tool},
};
use rovar_i18n::{message, t};
use solor::{
    Context, Div, Instant, Styled,
    keyboard::{Key, KeyDownContext, KeyEvent, Shortcut},
    layout::{Origin, Size},
    pointer::{Modifiers, PointerButton, PointerEvent, PointerId},
    style::Cursor,
};
use std::{cell::Cell, time::Duration};
use uuid::Uuid;

use crate::{
    app::{App, Studio},
    document::{Asset, Canvas},
};

#[derive(Default)]
pub struct Gesture {
    pub size: Cell<Size>,
    pub paragraphs: super::typography::Cache,
    pub pen: Option<BezierDraft<Asset>>,
    pub text: Option<usize>,
    pub drag: Option<Motion>,
    pub space: bool,
    pub(super) inactive_layer: Option<usize>,
    pub(super) context_origin: Point,
    last: Option<(Instant, usize, Point)>,
}

pub struct Motion {
    pointer: PointerId,
    start: Point,
    screen: Point,
    pub action: Action,
    moved: bool,
}

pub enum Action {
    Pan(Point),
    Move(Vec<Change<Asset>>),
    Marquee(Marquee),
    Resize {
        id: usize,
        parent: Option<usize>,
        original: Rect,
        handle: Handle,
        before: Vec<Change<Asset>>,
    },
    ResizeSelection {
        items: Vec<Item>,
        original: Rect,
        handle: Handle,
        before: Vec<Change<Asset>>,
    },
    Draw(Box<Draft<Asset>>),
    Box(DrawTool, Rect),
    Pen,
}

pub(super) fn split(studio: &mut Studio) -> Option<(&mut Canvas, &mut Gesture)> {
    let index = studio.active?;
    Some((
        studio.tabs.get_mut(index)?.editor_mut()?,
        &mut studio.gesture,
    ))
}

fn pos(p: Origin) -> Point {
    point(p.x.get(), p.y.get())
}

pub fn shape_label(kind: ShapeKind) -> &'static str {
    t(match kind {
        ShapeKind::Rectangle => "shape-rectangle",
        ShapeKind::Ellipse => "shape-ellipse",
        ShapeKind::Polygon => "shape-polygon",
        ShapeKind::Star => "shape-star",
        ShapeKind::Arrow => "shape-arrow",
        ShapeKind::Image | ShapeKind::Svg => "shape-image",
        ShapeKind::Video => "shape-video",
        ShapeKind::Audio => "shape-audio",
        ShapeKind::Line => "shape-line",
        ShapeKind::Pen => "tool-pencil",
        ShapeKind::Bezier => "tool-pen",
    })
}

pub(super) fn shape(editor: &Canvas, kind: ShapeKind, start: Point) -> Shape<Asset> {
    let name = message(
        "object-name",
        &[
            ("kind", shape_label(kind).into()),
            ("id", editor.next_id.to_string()),
        ],
    );
    Shape::named(Uuid::new_v4(), name, 0, None, kind, drag_rect(start, start))
}

pub fn handles(rect: Rect, angle: f32) -> impl Iterator<Item = (Handle, Point)> {
    Handle::ALL.into_iter().map(move |h| {
        let pos = point(
            rect.x + rect.width * (h.0 + 1) as f32 * 0.5,
            rect.y + rect.height * (h.1 + 1) as f32 * 0.5,
        );
        (h, around(pos, center(rect), angle))
    })
}

#[derive(Clone, Copy, PartialEq)]
pub struct ResizeFrame {
    pub rect: Rect,
    pub angle: f32,
}

impl ResizeFrame {
    pub fn new(e: &Canvas) -> Option<Self> {
        if e.tools.hand || e.tools.drawing.is_some() {
            return None;
        }
        if !e.multi_selection.is_empty() {
            return Some(Self {
                rect: e.selection_resize_bounds()?,
                angle: 0.,
            });
        }
        let id = e.selected_text.or(e.selected_shape).or(e.selected)?;
        Some(Self {
            rect: e.world_rect(id)?,
            angle: e.object_rotation(id),
        })
    }

    fn hit(self, point: Point, zoom: f32) -> Option<Handle> {
        let r = self.rect;
        let p = around(point, center(r), -self.angle);
        let tolerance = 6. / zoom;
        let axis = |v: f32, size: f32| {
            if v < -tolerance || v > size + tolerance {
                None
            } else if size > 0. && v.min(size - v) <= tolerance.min(size / 3.) {
                Some(if v < size * 0.5 { -1 } else { 1 })
            } else {
                Some(0)
            }
        };
        let x = axis(p.x - r.x, r.width)?;
        let y = axis(p.y - r.y, r.height)?;
        (x != 0 || y != 0).then_some(Handle(x, y))
    }

    fn cursor(self, handle: Handle) -> Cursor {
        let angle = (handle.1 as f32).atan2(handle.0 as f32).to_degrees() + self.angle;
        match ((angle / 45.).round() as i32).rem_euclid(4) {
            0 => Cursor::EwResize,
            1 => Cursor::NwseResize,
            2 => Cursor::NsResize,
            _ => Cursor::NeswResize,
        }
    }
}

pub fn select(editor: &mut Canvas, id: usize, add: bool) {
    if add {
        let mut selected = editor.selection_ids();
        if !selected.remove(&id) {
            selected.insert(id);
        }
        editor.select_layers(selected);
    } else {
        editor.select_layer(Some(id));
    }
    if let Some(t) = editor.selected_text_mut() {
        t.editor.editing = false;
    }
    editor.reveal_selected_layer();
}

pub(super) fn commit_shape(editor: &mut Canvas, shape: Shape<Asset>) {
    let id = editor.add_shape(shape);
    select(editor, id, false);
    editor.tools.choose(Tool::Move);
}

impl Gesture {
    pub fn idle(&self) -> bool {
        self.drag.is_none() && self.pen.is_none()
    }

    fn finish_pen(&mut self, editor: &mut Canvas) {
        if let Some(draft) = self.pen.take()
            && draft.nodes().len() >= 2
        {
            commit_shape(editor, draft.shape);
        }
    }

    fn press(&mut self, editor: &mut Canvas, event: &PointerEvent) {
        if self.drag.is_some() {
            return;
        }
        let pan = event.button == Some(PointerButton::Middle) || self.space || editor.tools.hand;
        if !pan && let Some(t) = editor.selected_text_mut() {
            t.editor.editing = false;
        }
        let screen = pos(event.content_position());
        let start = editor.view.unproject(screen);
        let mods = event.sample.modifiers;
        let action = if pan {
            Action::Pan(editor.view.pan)
        } else if let Some(tool) = editor.tools.drawing {
            editor.select_layer(None);
            match tool {
                DrawTool::Shape(ShapeKind::Bezier) => {
                    if let Some(draft) = self.pen.as_mut() {
                        if draft.place(start, editor.view.zoom) {
                            self.finish_pen(editor);
                            return;
                        }
                    } else {
                        self.pen = Some(BezierDraft::new(
                            shape(editor, ShapeKind::Bezier, start),
                            start,
                            start,
                        ));
                    }
                    Action::Pen
                }
                DrawTool::Shape(kind) => Action::Draw(Box::new(Draft::new(
                    shape(editor, kind, start),
                    start,
                    editor.shapes.iter().rev().find(|s| s.kind == kind),
                ))),
                _ => Action::Box(tool, drag_rect(start, start)),
            }
        } else if let Some(action) = self.pick(editor, start, screen, mods) {
            action
        } else {
            return;
        };
        self.drag = Some(Motion {
            pointer: event.pointer_id(),
            screen,
            start,
            action,
            moved: false,
        });
    }

    fn pick(
        &mut self,
        editor: &mut Canvas,
        p: Point,
        screen: Point,
        mods: Modifiers,
    ) -> Option<Action> {
        let selected = editor.selection_ids();
        if let Some(frame) = ResizeFrame::new(editor)
            && let Some(handle) = frame.hit(p, editor.view.zoom)
        {
            if !editor.multi_selection.is_empty() {
                let items = editor.selection_resize_items();
                if !items.is_empty() {
                    return Some(Action::ResizeSelection {
                        items,
                        original: frame.rect,
                        handle,
                        before: editor.geometry_changes(editor.descendants(&selected)),
                    });
                }
            }
            let &id = selected.first()?;
            let (parent, original) = editor.object_rect(id)?;
            return Some(Action::Resize {
                id,
                parent,
                original,
                handle,
                before: editor.before_geometry(),
            });
        }
        if let Some(id) = Self::hit_layer(editor, p, screen) {
            let now = Instant::now();
            let double = self.last.is_some_and(|(time, last, point)| {
                let d = screen - point;
                last == id
                    && now.duration_since(time) < Duration::from_millis(400)
                    && d.x.hypot(d.y) < 5.
            });
            self.last = Some((now, id, screen));
            if double && editor.texts.iter().any(|item| item.id == id) {
                select(editor, id, false);
                self.text = Some(id);
                return None;
            }
            let target = if mods.secondary() || double || selected.contains(&id) {
                id
            } else {
                editor.group_target(id)
            };
            if mods.shift {
                select(editor, target, true);
                return None;
            }
            if !selected.contains(&target) {
                select(editor, target, false);
            }
            Some(Action::Move(editor.before_geometry()))
        } else {
            self.last = None;
            if !mods.shift {
                editor.select_layer(None);
            }
            Some(Action::Marquee(Marquee::new(p, selected, mods.shift)))
        }
    }

    fn hit_layer(editor: &Canvas, p: Point, screen: Point) -> Option<usize> {
        let title = editor
            .boards
            .iter()
            .rev()
            .find(|board| {
                let at = editor.view.project(board.rect.origin());
                screen.y >= at.y - 24.
                    && screen.y < at.y
                    && screen.x >= at.x
                    && screen.x
                        <= at.x
                            + (board.rect.width * editor.view.zoom)
                                .min(board.name.chars().count() as f32 * 8. + 8.)
                    && editor.layer_editable(board.id)
            })
            .map(|board| board.id);
        title.or_else(|| {
            editor
                .layers_at(p)
                .into_iter()
                .find(|&id| editor.layer_editable(id))
        })
    }

    fn motion(&mut self, editor: &mut Canvas, event: &PointerEvent) {
        let screen = pos(event.content_position());
        let world = editor.view.unproject(screen);
        let Some(motion) = self
            .drag
            .as_mut()
            .filter(|drag| drag.pointer == event.pointer_id())
        else {
            if let Some(draft) = &mut self.pen {
                draft.hover = Some(world);
            }
            return;
        };
        let delta = screen - motion.screen;
        if !motion.moved && delta.x.hypot(delta.y) < 2. {
            return;
        }
        motion.moved = true;
        let shift = event.sample.modifiers.shift;
        let start = motion.start;
        let d = world - start;
        let z = editor.view.zoom;
        match &mut motion.action {
            Action::Pan(pan) => editor.view.pan = *pan + delta,
            Action::Move(before) => {
                let d = if shift {
                    if d.x.abs() > d.y.abs() {
                        point(d.x, 0.)
                    } else {
                        point(0., d.y)
                    }
                } else {
                    d
                };
                editor.move_selection(before, d);
            }
            Action::Resize {
                id,
                parent,
                original,
                handle,
                ..
            } => {
                let locked = editor.layer_info(*id).is_some_and(|(s, _)| s.aspect_locked);
                let resize = Drag::single(
                    *original,
                    *handle,
                    editor.object_rotation(*id),
                    shift,
                    locked,
                );
                let (rect, _) = resize.apply(d, z, |p, _, _| p);
                editor.set_object_rect(*id, *parent, rect);
            }
            Action::ResizeSelection {
                items,
                original,
                handle,
                before,
            } => {
                editor.restore_batch(before, TextBuffer::restore);
                let proportional = shift || items.iter().any(|item| item.proportional);
                let drag = Drag::selection(*original, *handle, proportional, items);
                let (rect, _) = drag.apply(d, z, |p, _, _| p);
                let scale = point(rect.width / original.width, rect.height / original.height);
                editor.transform_selection_items(items, *original, rect, scale);
            }
            Action::Marquee(m) => {
                let boards = editor
                    .boards
                    .iter()
                    .filter(|b| editor.layer_editable(b.id))
                    .map(|b| (b.id, b.rect));
                let objects = editor
                    .shapes
                    .iter()
                    .map(|s| s.id)
                    .chain(editor.texts.iter().map(|t| t.id))
                    .filter(|&id| editor.layer_editable(id))
                    .filter_map(|id| {
                        Some((id, editor.world_rect(id)?, editor.object_rotation(id)))
                    });
                if let Some(ids) = m.update(world, z, boards, objects, |id| editor.group_target(id))
                {
                    editor.select_layers(ids);
                }
            }
            Action::Box(_, rect) => *rect = drag_rect(start, world),
            Action::Draw(draft) => {
                if draft.shape.kind.is_line() {
                    draft.set_line_end(if shift {
                        snap_line(start, world)
                    } else {
                        world
                    });
                } else if draft.shape.kind == ShapeKind::Pen {
                    draft.sample(world, z);
                } else {
                    let size = d.x.abs().max(d.y.abs());
                    let end = if shift {
                        start + point(size.copysign(d.x), size.copysign(d.y))
                    } else {
                        world
                    };
                    draft.shape.rect = drag_rect(start, end);
                }
            }
            Action::Pen => {
                if let Some(draft) = &mut self.pen {
                    draft.drag_handle(world, shift, z);
                }
            }
        }
    }

    pub fn cancel(&mut self, editor: &mut Canvas) {
        if let Some(motion) = self.drag.take() {
            match motion.action {
                Action::Pan(pan) => editor.view.pan = pan,
                Action::Move(before) => editor.move_selection(&before, Point::default()),
                Action::Resize { before, .. } | Action::ResizeSelection { before, .. } => {
                    editor.restore_batch(&before, TextBuffer::restore);
                }
                Action::Marquee(m) => {
                    editor.select_layers(m.initial);
                }
                Action::Pen => {
                    if let Some(draft) = &mut self.pen {
                        draft.cancel_place();
                    }
                }
                _ => {}
            }
        } else if self.pen.take().is_none() {
            editor.tools.choose(Tool::Move);
            editor.select_layer(None);
        }
    }

    fn release(&mut self, editor: &mut Canvas, event: &PointerEvent) {
        if !self
            .drag
            .as_ref()
            .is_some_and(|drag| drag.pointer == event.pointer_id())
        {
            return;
        }
        self.motion(editor, event);
        let Some(motion) = self.drag.take() else {
            return;
        };
        match motion.action {
            Action::Move(before) if motion.moved => editor.finish_selection_move(before),
            Action::ResizeSelection { items, before, .. }
                if motion.moved && editor.batch_changed(&before, TextBuffer::snapshot) =>
            {
                for item in items {
                    if let Some((_, after)) = editor.object_rect(item.id) {
                        editor.fix_layout_size(item.id, item.local, after);
                    }
                }
                editor.duplicate = None;
                editor.history.borrow_mut().record(before, None);
            }
            Action::Resize {
                before,
                id,
                original,
                ..
            } if editor
                .object_rect(id)
                .is_some_and(|(_, rect)| rect != original) =>
            {
                editor.duplicate = None;
                editor.history.borrow_mut().record(before, None)
            }
            Action::Draw(draft) if draft.large_enough(editor.view.zoom) => {
                commit_shape(editor, draft.shape)
            }
            Action::Box(tool, rect) => self.insert_box(editor, tool, rect),
            _ => {}
        }
        editor.reveal_selected_layer();
    }

    pub(super) fn insert_box(&mut self, editor: &mut Canvas, tool: DrawTool, mut rect: Rect) {
        match tool {
            DrawTool::Board if rect.width >= 1. && rect.height >= 1. => {
                let name = message("frame-name", &[("id", editor.next_id.to_string())]);
                let id = editor.add_artboard(rect, name);
                select(editor, id, false);
                editor.tools.choose(Tool::Move);
            }
            DrawTool::Text => {
                if rect.width < 4. {
                    rect.width = 200.;
                }
                let style = rovar_core::text::TextStyle::default();
                rect.height = rect.height.max(style.size * style.line_height);
                let (board, rect) = editor.parent_for_rect(None, rect);
                let id = editor.add_text(board, rect, TextBuffer::new());
                select(editor, id, false);
                editor.tools.choose(Tool::Move);
                self.text = Some(id);
            }
            _ => {}
        }
    }
}

pub fn bind(app: App, cx: &mut Context<'_>, canvas: Div) -> Div {
    let s = app.state;
    let hover = cx.signal(Cursor::Default);
    let cursor = cx
        .derived(move |r| {
            let studio = r.read(s)?;
            Ok(
                if studio.gesture.space || studio.editor().is_some_and(|e| e.tools.hand) {
                    if studio.gesture.drag.is_some() {
                        Cursor::Grabbing
                    } else {
                        Cursor::Grab
                    }
                } else if studio.editor().is_some_and(|e| e.tools.drawing.is_some()) {
                    Cursor::Crosshair
                } else {
                    *r.read(hover)?
                },
            )
        })
        .expect("canvas cursor");
    canvas
        .cursor(cursor)
        .on_hover(move |over, cx| {
            if !over {
                cx.set(hover, Cursor::Default)?;
            }
            Ok(())
        })
        .on_pointer_down(move |event, cx| {
            if event.button == Some(PointerButton::Secondary) && cx.read(s)?.gesture.idle() {
                cx.focus(app.focus)?;
                let screen = pos(event.content_position());
                return cx.update_in_place(s, |studio| {
                    let Some(e) = studio.editor() else { return };
                    let origin = e.view.unproject(screen);
                    let target = Gesture::hit_layer(e, origin, screen).map(|id| {
                        if event.sample.modifiers.secondary() || e.is_selected(id) {
                            id
                        } else {
                            e.group_target(id)
                        }
                    });
                    studio.gesture.context_origin = origin;
                    studio.gesture.last = None;
                    context_target(studio, target);
                });
            }
            if event.is_primary_action() || event.button == Some(PointerButton::Middle) {
                cx.focus(app.focus)?;
                cx.capture_pointer();
                cx.update_in_place(s, |studio| {
                    if let Some((e, g)) = split(studio) {
                        g.press(e, event);
                    }
                })?;
            }
            Ok(())
        })
        .on_pointer_move(move |event, cx| {
            if !cx.read(s)?.gesture.idle() {
                cx.update_in_place(s, |studio| {
                    if let Some((e, g)) = split(studio) {
                        g.motion(e, event);
                    }
                })?;
            } else if let Some(e) = cx.read(s)?.editor() {
                let p = e.view.unproject(pos(event.content_position()));
                let next = cx
                    .read(app.resize)?
                    .and_then(|frame| frame.hit(p, e.view.zoom).map(|handle| frame.cursor(handle)))
                    .unwrap_or(Cursor::Default);
                if *cx.read(hover)? != next {
                    cx.set(hover, next)?;
                }
            }
            Ok(())
        })
        .on_pointer_up(move |event, cx| {
            cx.update_in_place(s, |studio| {
                if let Some((e, g)) = split(studio) {
                    g.release(e, event);
                    studio.changed();
                }
            })
        })
        .on_pointer_cancel(move |pointer, cx| {
            cx.update_in_place(s, |studio| {
                if let Some((e, g)) = split(studio)
                    && g.drag.as_ref().is_some_and(|drag| drag.pointer == pointer)
                {
                    g.cancel(e);
                }
            })
        })
        .on_scroll(move |event, cx| {
            let delta = point(-event.delta.x.get(), -event.delta.y.get());
            let anchor = pos(event.pointer.content_position());
            app.edit(cx, |e| {
                e.view
                    .scroll(anchor, delta, event.pointer.sample.modifiers.secondary())
            })
        })
}

pub fn key(app: App, event: &KeyEvent, cx: &mut KeyDownContext<'_>) -> Result<()> {
    if *cx.read(app.typing)? || cx.read(app.state)?.editor().is_none() {
        return Ok(());
    }
    let mods = event.modifiers;
    if mods.secondary() {
        match *Shortcut::from(event.key.clone()).key() {
            Key::C => Edit::Copy.run(app, cx)?,
            Key::X => Edit::Cut.run(app, cx)?,
            Key::V if mods.shift => Edit::PasteInPlace.run(app, cx)?,
            Key::V => Edit::Paste.run(app, cx)?,
            Key::D => Edit::Duplicate.run(app, cx)?,
            Key::BracketLeft | Key::Character('{') if mods.shift => Edit::Back.run(app, cx)?,
            Key::BracketRight | Key::Character('}') if mods.shift => Edit::Front.run(app, cx)?,
            Key::BracketLeft => Edit::Lower.run(app, cx)?,
            Key::BracketRight => Edit::Raise.run(app, cx)?,
            Key::A => app.edit(cx, |e| {
                e.select_layers(e.layer_ids().into_iter().collect());
                e.reveal_selected_layer();
            })?,
            Key::G if mods.shift => Edit::Ungroup.run(app, cx)?,
            Key::G => Edit::Group.run(app, cx)?,
            Key::Digit0 => zoom(app, cx, 1.)?,
            Key::Equal | Key::Minus => {
                let scale = if event.key == Key::Equal { 1.25 } else { 0.8 };
                let current = cx.read(app.state)?.editor().map_or(1., |e| e.view.zoom);
                zoom(app, cx, current * scale)?;
            }
            _ => return Ok(()),
        }
    } else {
        match event.key {
            Key::F2 => Edit::Rename.run(app, cx)?,
            Key::Character('H' | 'h') if mods.shift => Edit::FlipHorizontal.run(app, cx)?,
            Key::Character('V' | 'v') if mods.shift => Edit::FlipVertical.run(app, cx)?,
            Key::Escape => cx.update_in_place(app.state, |s| {
                if let Some((e, g)) = split(s) {
                    g.cancel(e);
                }
            })?,
            Key::Space => cx.update_in_place(app.state, |s| s.gesture.space = true)?,
            Key::Digit1 if mods.shift => zoom(app, cx, 0.)?,
            Key::Delete | Key::Backspace => Edit::Delete.run(app, cx)?,
            Key::Enter => cx.update_in_place(app.state, |s| {
                if let Some((e, g)) = split(s) {
                    if g.pen.is_some() {
                        g.finish_pen(e);
                    } else {
                        g.text = e.selected_text;
                    }
                    s.changed();
                }
            })?,
            Key::ArrowUp | Key::ArrowDown | Key::ArrowLeft | Key::ArrowRight => {
                app.edit(cx, |e| {
                    if e.selection_ids().is_empty() {
                        return;
                    }
                    let d = if mods.shift { 10. } else { 1. };
                    let delta = match event.key {
                        Key::ArrowUp => point(0., -d),
                        Key::ArrowDown => point(0., d),
                        Key::ArrowLeft => point(-d, 0.),
                        _ => point(d, 0.),
                    };
                    let before = e.before_geometry();
                    e.move_selection(&before, delta);
                    e.finish_selection_move(before);
                })?
            }
            Key::Character(ch) => {
                if let Some(tool) = Tool::shortcut(&ch.to_ascii_lowercase().to_string(), mods.shift)
                {
                    choose(app, cx, tool)?;
                } else {
                    return Ok(());
                }
            }
            _ => return Ok(()),
        }
    }
    cx.prevent_default();
    Ok(())
}
