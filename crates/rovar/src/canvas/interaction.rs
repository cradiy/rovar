use super::{Edit, Zoom, choose, commands::context_target, vector, zoom};
use super::{
    Inline, corners, shape_label, spacing,
    typography::{self, Label},
};
use anyhow::Result;
use rovar_core::{
    drawing::{BezierDraft, Draft},
    geometry::{Point, Rect, around, center, point, snap_line},
    history::Change,
    layer::LayerState,
    presentation::{MediaCommand, connections::Connection},
    selection::{
        Marquee, PointerAction, drag_rect, pointer_action,
        resize::{Drag, Handle, Item},
    },
    shape::{Shape, ShapeKind},
    snapping::Snapping,
    text::TextBuffer,
    tools::{DrawTool, Tool},
    viewport::Viewport,
};
use rovar_i18n::{message, t};
use solor::{
    AnchorOptions, Context, Div, Overlay, OverlayAlignment, OverlayPlacement, ParentElement,
    Styled, component, div,
    keyboard::{Key, KeyDownContext, KeyEvent, Modifier, NamedKey, Shortcut},
    layout::{Origin, Size},
    pointer::{Modifiers, PinchPhase, PointerButton, PointerEvent, PointerId, PointerKind},
    px,
    style::Cursor,
    text,
};
use std::cell::Cell;
use uuid::Uuid;

use crate::{
    app::{App, Studio},
    document::{Asset, Canvas},
    inspector::typography::toggle_format,
    media::Playback,
};

#[derive(Default)]
pub struct Gesture {
    pub size: Cell<Size>,
    pub paragraphs: super::typography::Cache,
    pub pen: Option<BezierDraft<Asset>>,
    pub crop: Option<Box<super::crop::State>>,
    pub(super) corner_hover: Option<rovar_core::drawing::corners::Target>,
    pub(super) snapping: Snapping,
    pub(super) measure_target: Option<usize>,
    pointer: Cell<Option<Point>>,
    pub inline: Option<Inline>,
    pub(super) gap_hover: Option<usize>,
    pub text: Option<usize>,
    pub drag: Option<Motion>,
    touch: Cell<Option<Touch>>,
    pub space: bool,
    pub(super) inactive_layer: Option<usize>,
    pub(super) context_origin: Point,
    clicks: crate::ui::DoubleClick<(usize, usize)>,
}

#[derive(Clone, Copy)]
struct Touch {
    down: PointerEvent,
    started: solor::Instant,
}

pub struct Motion {
    pointer: PointerId,
    start: Point,
    screen: Point,
    pub(super) action: Action,
    moved: bool,
}

pub(super) enum Action {
    Pan(Point),
    Path(Box<vector::Drag>),
    Corner(Box<corners::Edit>),
    Gradient(Box<super::gradient::Drag>),
    Spacing(Box<spacing::Drag>),
    Rotate {
        id: usize,
        pivot: Point,
        before: LayerState,
    },
    Connect(Box<Connection<Asset>>, (f32, f32)),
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
    let (editor, gesture, _) = input_parts(studio)?;
    Some((editor, gesture))
}

fn input_parts(studio: &mut Studio) -> Option<(&mut Canvas, &mut Gesture, &mut Playback)> {
    let index = studio.active?;
    Some((
        studio.tabs.get_mut(index)?.editor_mut()?,
        &mut studio.gesture,
        &mut studio.playback,
    ))
}

fn pos(p: Origin) -> Point {
    point(p.x.get(), p.y.get())
}

pub(super) enum ViewDelta {
    Scroll(Point),
    Pinch { scale: f32, pan: Point },
}

impl ViewDelta {
    fn apply(self, view: &mut Viewport, pointer: &PointerEvent) {
        let anchor = pos(pointer.content_position());
        match self {
            Self::Scroll(delta) => {
                let mods = pointer.sample.modifiers;
                view.scroll(anchor, delta, mods.control || mods.secondary());
            }
            Self::Pinch { scale, pan } => pinch(view, anchor, scale, pan),
        }
    }
}

fn pinch(view: &mut Viewport, anchor: Point, scale: f32, pan: Point) {
    // Keep the world point under the previous midpoint under the new one.
    if scale != 1. {
        view.zoom_at(anchor - pan, view.zoom * scale);
    }
    view.pan += pan;
}

pub(super) fn viewport_events(
    surface: Div,
    apply: impl Fn(&PointerEvent, ViewDelta, &mut Context<'_>) -> Result<()> + Copy + 'static,
) -> Div {
    #[cfg(target_family = "wasm")]
    let surface = surface.on_pointer_move(|event, _| {
        crate::web::track_control(event.sample.modifiers);
        Ok(())
    });
    let midpoint = Cell::new(None);
    surface
        .on_scroll(move |event, cx| {
            #[cfg(not(target_family = "wasm"))]
            let y = event.delta.y.get();
            #[cfg(target_family = "wasm")]
            let Some(y) = crate::web::canvas_scroll_y(event) else {
                cx.propagate();
                return Ok(());
            };
            let delta = point(-event.delta.x.get(), -y);
            apply(&event.pointer, ViewDelta::Scroll(delta), cx)
        })
        .on_pinch(move |event, cx| {
            let at = pos(event.pointer.content_position());
            match event.phase {
                PinchPhase::Start => midpoint.set(Some(at)),
                PinchPhase::End | PinchPhase::Cancel => midpoint.set(None),
                PinchPhase::Update => {
                    let pan = if event.pointer.sample.kind == PointerKind::Touch {
                        at - midpoint.replace(Some(at)).unwrap_or(at)
                    } else {
                        Point::default()
                    };
                    if event.scale != 1. || pan != Point::default() {
                        apply(
                            &event.pointer,
                            ViewDelta::Pinch {
                                scale: event.scale,
                                pan,
                            },
                            cx,
                        )?;
                    }
                }
            }
            Ok(())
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
        if e.tools.hand
            || e.tools.drawing.is_some()
            || e.vector_edit.is_some()
            || e.selected_shape().is_some_and(|s| s.kind.is_line())
        {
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

fn rotation_handle(e: &Canvas, p: Point) -> Option<(usize, Point, LayerState)> {
    let id = e.selected_text.or(e.selected_shape)?;
    if !e.multi_selection.is_empty()
        || e.vector_edit.is_some()
        || e.tools.hand
        || e.tools.drawing.is_some()
        || !e.layer_editable(id)
    {
        return None;
    }
    let rect = e.world_rect(id)?;
    let layer = e.layer_info(id)?.0;
    let pivot = center(rect);
    let local = around(p, pivot, -layer.rotation) - pivot;
    let dx = (local.x.abs() - rect.width * 0.5) * e.view.zoom;
    let dy = (local.y.abs() - rect.height * 0.5) * e.view.zoom;
    ((9. ..=25.).contains(&dx) && (9. ..=25.).contains(&dy)).then_some((
        id,
        e.view.project(pivot),
        layer,
    ))
}

impl Gesture {
    pub fn release_modifiers(&mut self) {
        self.space = false;
        self.measure_target = None;
    }

    pub fn idle(&self) -> bool {
        self.drag.is_none() && self.pen.is_none()
    }

    pub(crate) fn cancel_touch(&self) {
        self.touch.take();
    }

    fn can_hold(&self, editor: &Canvas) -> bool {
        self.idle()
            && !self.space
            && self.inline.is_none()
            && self.crop.is_none()
            && editor.tools.active(self.text.is_some()) == Tool::Move
    }

    pub fn selection_shortcuts(&self, editor: &Canvas) -> bool {
        self.idle() && editor.tools.drawing.is_none()
    }

    pub(super) fn port(
        &self,
        e: &Canvas,
        index: &rovar_core::scene_index::Index,
    ) -> Option<(usize, Point)> {
        if !self.idle()
            || e.vector_edit.is_some()
            || self.space
            || self.text.is_some()
            || e.tools.hand
            || e.tools.drawing.is_some()
        {
            return None;
        }
        e.connection_port(index)
    }

    pub(crate) fn finish_pen(&mut self, editor: &mut Canvas) -> bool {
        let Some(draft) = self.pen.take() else {
            return false;
        };
        self.drag = None;
        if draft.nodes().len() < 2 {
            editor.tools.choose(Tool::Move);
            return false;
        }
        editor.history.borrow_mut().break_group();
        commit_shape(editor, draft.shape);
        true
    }

    fn press(
        &mut self,
        editor: &mut Canvas,
        playback: &mut Playback,
        event: &PointerEvent,
        handle: Option<Action>,
    ) {
        if self.drag.is_some() {
            return;
        }
        let pan = event.button == Some(PointerButton::Middle) || self.space || editor.tools.hand;
        if !pan && let Some(t) = editor.selected_text_mut() {
            t.editor.editing = false;
        }
        let screen = pos(event.content_position());
        self.measure_target = None;
        let mut start = editor.view.unproject(screen);
        let mods = event.sample.modifiers;
        self.snapping.bypass = mods.alt;
        let action = if pan {
            Action::Pan(editor.view.pan)
        } else if let Some(action) = handle {
            if matches!(action, Action::Gradient(_)) {
                self.clicks.clear();
                editor.history.borrow_mut().begin_preview();
            }
            action
        } else if let Some(tool) = editor.tools.drawing {
            editor.select_layer(None);
            if !matches!(tool, DrawTool::Shape(ShapeKind::Pen | ShapeKind::Bezier)) {
                editor.prepare_snapping(&mut self.snapping, &Default::default(), false);
                start = self
                    .snapping
                    .snap_point(editor.view.zoom, start, [true; 2], None);
            }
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
        } else if let Some(action) = self.pick(editor, playback, start, screen, mods) {
            action
        } else {
            return;
        };
        self.corner_hover = None;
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
        playback: &mut Playback,
        p: Point,
        screen: Point,
        mods: Modifiers,
    ) -> Option<Action> {
        let generation = editor.pages.generation;
        if let Some(id) = editor.vector_edit {
            if let Some(hit) = vector::hit(editor, p) {
                let double = self.clicks.press((generation, id), screen);
                return vector::Drag::begin(editor, hit, double).map(Action::Path);
            }
            editor.selected_node = None;
            editor.vector_hover = None;
            if Self::hit_layer(editor, p, screen) == Some(id) {
                self.clicks.clear();
                return None;
            }
            editor.end_vector_edit();
            self.clicks.clear();
        }
        if let Some(drag) = spacing::Drag::begin(editor, screen) {
            self.clicks.clear();
            return Some(Action::Spacing(drag));
        }
        if let Some((target, true)) = corners::near(editor, screen, self.corner_hover) {
            if self.clicks.press((generation, target.id), screen) {
                editor.start_vector_edit(target.id);
                return None;
            }
            let edit = corners::Edit::new(target, editor.selected_shape()?.clone(), mods.alt);
            return Some(Action::Corner(Box::new(edit)));
        }
        if let Some(end) = vector::Drag::endpoint(editor, screen) {
            self.clicks.clear();
            return Some(Action::Path(vector::Drag::line(
                editor.selected_shape()?,
                end,
            )));
        }
        if let Some((id, pivot, before)) = rotation_handle(editor, p) {
            self.clicks.clear();
            return Some(Action::Rotate { id, pivot, before });
        }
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
        let Some(id) = Self::hit_layer(editor, p, screen) else {
            self.clicks.clear();
            if !mods.shift {
                editor.select_layer(None);
            }
            return Some(Action::Marquee(Marquee::new(p, selected, mods.shift)));
        };
        let double = self.clicks.press((generation, id), screen);
        match pointer_action(
            id,
            selected.contains(&id),
            &editor.multi_selection,
            mods.control || mods.meta,
            mods.shift,
            double,
            || editor.group_target(id),
        ) {
            PointerAction::Toggle(target) => {
                self.clicks.clear();
                select(editor, target, true);
                if editor.is_selected(target) {
                    editor.reveal_layer(target);
                }
                return None;
            }
            PointerAction::SelectChild => {
                select(editor, id, false);
                return None;
            }
            PointerAction::SelectAndMove(target) => select(editor, target, false),
            PointerAction::MoveSelection => editor.reveal_layer(id),
            PointerAction::Pass if double => {
                select(editor, id, false);
                if let Some(crop) = editor.layer_crop(id, 0) {
                    self.crop = Some(Box::new(crop));
                    return None;
                }
                if editor.selected_text == Some(id) {
                    self.text = Some(id);
                    return None;
                }
                if let Some(shape) = editor.selected_shape() {
                    if let Some(asset) = &shape.asset {
                        if shape.kind.is_playable() {
                            playback.editor_command(id, asset, MediaCommand::Toggle);
                        }
                    } else {
                        editor.start_vector_edit(id);
                    }
                    return None;
                }
            }
            PointerAction::Pass if selected.contains(&id) => editor.reveal_layer(id),
            PointerAction::Pass => select(editor, id, false),
        }
        Some(Action::Move(editor.before_geometry()))
    }

    fn hit_layer(editor: &Canvas, p: Point, screen: Point) -> Option<usize> {
        let title = editor
            .boards
            .iter()
            .rev()
            .find(|board| {
                Label::board(editor.view, board.rect).hit(screen, &board.name)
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
        self.pointer.set(Some(screen));
        if self
            .drag
            .as_ref()
            .is_some_and(|d| d.pointer != event.pointer_id())
        {
            return;
        }
        self.update_drag(editor, screen, event.sample.modifiers);
    }

    fn measurement(&self, e: &Canvas, alt: bool) -> Option<usize> {
        if !alt
            || self.space
            || self.crop.is_some()
            || self.text.is_some()
            || !self.idle()
            || e.tools.hand
            || e.tools.drawing.is_some()
            || e.vector_edit.is_some()
        {
            return None;
        }
        e.measurement_target(e.view.unproject(self.pointer.get()?))
    }

    fn update_drag(&mut self, editor: &mut Canvas, screen: Point, mods: Modifiers) {
        let world = editor.view.unproject(screen);
        let Some(motion) = self.drag.as_mut() else {
            if let Some(draft) = &mut self.pen {
                draft.hover = Some(world);
            }
            return;
        };
        let delta = screen - motion.screen;
        if !motion.moved && delta.x.hypot(delta.y) < 2. {
            return;
        }
        if !motion.moved
            && (matches!(
                motion.action,
                Action::Move(_) | Action::Resize { .. } | Action::ResizeSelection { .. }
            ) || matches!(motion.action, Action::Path(_) if editor.vector_edit.is_none()))
        {
            editor.prepare_snapping(
                &mut self.snapping,
                &editor.selection_ids(),
                matches!(motion.action, Action::Move(_)),
            );
        }
        motion.moved = true;
        self.snapping.bypass = mods.alt;
        self.clicks.clear();
        let shift = mods.shift;
        let start = motion.start;
        let d = world - start;
        let z = editor.view.zoom;
        match &mut motion.action {
            Action::Pan(pan) => editor.view.pan = *pan + delta,
            Action::Path(drag) => drag.update(editor, start, world, shift, &mut self.snapping),
            Action::Gradient(drag) => drag.update(editor, delta, shift),
            Action::Spacing(drag) => drag.update(editor, delta, shift),
            Action::Rotate { id, pivot, before } => {
                if let Some(angle) = rovar_core::selection::rotation(
                    before.rotation,
                    *pivot,
                    motion.screen,
                    screen,
                    shift,
                ) && let Some(layer) = editor.layer_state_mut(*id)
                {
                    layer.rotation = angle;
                }
            }
            Action::Corner(edit) => corners::update(editor, edit, d, mods.alt),
            Action::Connect(drag, (left, right)) => {
                let size = self.size.get();
                let inside = screen.x >= *left
                    && screen.x <= size.width.get() - *right
                    && screen.y >= 0.
                    && screen.y <= size.height.get();
                drag.update(editor, world, inside);
            }
            Action::Move(before) => {
                let (d, axes) = match (shift, d.x.abs() > d.y.abs()) {
                    (true, true) => (point(d.x, 0.), [true, false]),
                    (true, false) => (point(0., d.y), [false, true]),
                    _ => (d, [true; 2]),
                };
                editor.move_selection(before, self.snapping.snap_delta_on_axes(z, d, axes));
            }
            Action::Resize {
                id,
                parent,
                original,
                handle,
                ..
            } => {
                let locked = editor.layer_info(*id).is_some_and(|(s, _)| s.aspect_locked);
                let origin = editor.board_origin(*parent);
                let resize = Drag::single(
                    Rect {
                        x: original.x + origin.x,
                        y: original.y + origin.y,
                        ..*original
                    },
                    *handle,
                    editor.object_rotation(*id),
                    shift,
                    locked,
                );
                let mut rect = self.snapping.resize_bounds_with_snapping(z, resize, d);
                rect.x -= origin.x;
                rect.y -= origin.y;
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
                let rect = self.snapping.resize_bounds_with_snapping(z, drag, d);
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
            Action::Box(_, rect) => *rect = self.snapping.snap_box_rect(z, start, world, shift),
            Action::Draw(draft) => {
                if draft.shape.kind.is_line() {
                    let p = if shift {
                        snap_line(start, world)
                    } else {
                        world
                    };
                    draft.set_line_end(self.snapping.snap_point(
                        z,
                        p,
                        [true; 2],
                        shift.then_some(p - start),
                    ));
                } else if draft.shape.kind == ShapeKind::Pen {
                    draft.sample(world, z);
                } else {
                    draft.shape.rect = self.snapping.snap_box_rect(z, start, world, shift);
                }
            }
            Action::Pen => {
                if let Some(draft) = &mut self.pen {
                    draft.drag_handle(world, shift, z);
                }
            }
        }
    }

    pub(crate) fn cancel_drag(&mut self, editor: &mut Canvas) {
        self.snapping.clear();
        self.measure_target = None;
        self.gap_hover = None;
        self.corner_hover = None;
        if let Some(motion) = self.drag.take() {
            match motion.action {
                Action::Pan(pan) => editor.view.pan = pan,
                Action::Path(drag) => drag.cancel(editor),
                Action::Gradient(_) => editor.finish_property_preview(false, TextBuffer::restore),
                Action::Spacing(drag) => {
                    drag.finish(editor, false, motion.moved);
                }
                Action::Rotate { id, before, .. } => {
                    if let Some(layer) = editor.layer_state_mut(id) {
                        *layer = before;
                    }
                }
                Action::Corner(edit) => {
                    corners::finish(editor, *edit, false);
                }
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
        }
    }

    fn escape(&mut self, editor: &mut Canvas) {
        let dragging = self.drag.is_some();
        self.cancel_drag(editor);
        if !dragging && editor.vector_edit.is_some() {
            editor.end_vector_edit();
        } else {
            self.pen = None;
            editor.tools.choose(Tool::Move);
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
        self.snapping.clear();
        let Some(motion) = self.drag.take() else {
            return;
        };
        match motion.action {
            Action::Connect(drag, _) => drag.finish(editor),
            Action::Gradient(_) => editor.finish_property_preview(true, TextBuffer::restore),
            Action::Rotate { id, before, .. } if editor.object_rotation(id) != before.rotation => {
                editor
                    .history
                    .borrow_mut()
                    .record(vec![Change::Layer { id, value: before }], None);
            }
            Action::Path(drag) if motion.moved => drag.finish(editor),
            Action::Corner(edit) => {
                self.inline = corners::finish(editor, *edit, true).map(Inline::Corner)
            }
            Action::Spacing(drag) => {
                self.gap_hover = None;
                self.inline = drag.finish(editor, true, motion.moved);
            }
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
            } if motion.moved => {
                if let Some((_, after)) = editor.object_rect(id)
                    && after != original
                {
                    editor.fix_layout_size(id, original, after);
                    editor.duplicate = None;
                    editor.history.borrow_mut().record(before, None);
                }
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

pub fn modifiers(app: App, event: &KeyEvent, cx: &mut Context<'_>) -> Result<()> {
    use solor::keyboard::{KeyState, NamedKey};
    let mut mods = event.modifiers;
    let down = event.state == KeyState::Down;
    match event.key {
        Key::Named(NamedKey::Alt) => mods.alt = down,
        Key::Named(NamedKey::Shift) => mods.shift = down,
        _ => return Ok(()),
    }
    let s = cx.read(app.state)?;
    if event.repeat || s.editor().is_none() || s.gesture.pointer.get().is_none() {
        return Ok(());
    }
    cx.update_in_place(app.state, |s| {
        if let Some((e, g)) = split(s) {
            if let Some(drag) = &g.drag
                && drag.moved
                && let Some(screen) = g.pointer.get()
            {
                g.update_drag(e, screen, mods);
            }
            g.measure_target = g.measurement(e, mods.alt);
        }
    })
}

fn handle_hint(
    app: App,
    cx: &mut Context<'_>,
    key: &'static str,
    at: solor::Signal<Origin>,
) -> Div {
    // The timer belongs to the hovered handle and is cancelled when it unmounts.
    let visible = cx.signal(false);
    cx.spawn(move |cx| async move {
        solor::sleep(std::time::Duration::from_millis(500)).await?;
        cx.set(visible, true)
    });
    let options = AnchorOptions::new()
        .placement(OverlayPlacement::Above)
        .alignment(OverlayAlignment::Center)
        .gap(px(16.));
    let c = app.colors;
    let hint = Overlay::new(visible, move || {
        div()
            .inert(true)
            .px(px(9.))
            .py(px(6.))
            .bg(c.surface)
            .rounded(px(7.))
            .border(px(1.))
            .border_color(c.border)
            .text_size(px(12.))
            .text_color(c.text)
            .child(text(t(key)).whitespace_nowrap().line_height(px(17.)))
    })
    .at_point(at, options)
    .consume_outside_pointer(false)
    .on_dismiss(move |cx| cx.set(visible, false));
    div().absolute().overlay(hint)
}

pub(super) fn open_menu(
    app: App,
    event: Option<&PointerEvent>,
    cx: &mut Context<'_>,
) -> Result<()> {
    let studio = cx.read(app.state)?;
    let Some(editor) = studio.editor() else {
        return Ok(());
    };
    let screen = if let Some(event) = event {
        pos(event.content_position())
    } else {
        let size = studio.gesture.size.get();
        let (left, right) = super::insets(app, cx)?;
        let right = size.width.get() - right;
        editor
            .content_bounds(true)
            .map(|bounds| editor.view.project(center(bounds)))
            .filter(|p| (left..right).contains(&p.x) && (0.0..size.height.get()).contains(&p.y))
            .unwrap_or_else(|| point((left + right) / 2., size.height.get() / 2.))
    };
    let origin = editor.view.unproject(screen);
    let hits = editor.layers_at(origin);
    app.picker.prepare(cx, hits)?;
    cx.update_in_place(app.state, |studio| {
        studio.gesture.context_origin = origin;
        studio.gesture.clicks.clear();
        studio.gesture.inactive_layer = None;
        // A keyboard invocation keeps the current selection, including groups.
        let Some(event) = event else { return };
        let Some(e) = studio.editor_mut() else { return };
        if let Some(id) = e.vector_edit
            && let Some(hit) = vector::hit(e, origin)
        {
            if let vector::Hit::Handle(i, ..) = hit {
                e.selected_node = Some((id, i));
            }
            return;
        }
        let target = Gesture::hit_layer(e, origin, screen).map(|id| {
            if event.sample.modifiers.secondary() || e.is_selected(id) {
                id
            } else {
                e.group_target(id)
            }
        });
        context_target(studio, target);
    })?;
    super::clipboard::refresh(app, cx)?;
    cx.set(app.picker.position, super::render::origin(screen))?;
    cx.set(app.picker.context, true)
}

pub fn bind(app: App, cx: &mut Context<'_>, canvas: Div) -> Div {
    let s = app.state;
    let port = cx
        .derived(move |r| {
            if !*r.read(app.prototype.enabled)? {
                return Ok(None);
            }
            let studio = r.read(s)?;
            Ok(studio
                .editor()
                .and_then(|e| studio.gesture.port(e, &e.scene_index())))
        })
        .expect("prototype port");
    let port_hit = move |port: &Option<(usize, Point)>, event: &PointerEvent| {
        let (source, center) = (*port)?;
        let d = pos(event.content_position()) - center;
        (d.x.abs() <= 8. && d.y.abs() <= 8.).then_some(source)
    };
    let press = move |event: &PointerEvent, cx: &mut Context<'_>| -> Result<()> {
        let handle = if event.is_primary_action()
            && let Some(source) = port_hit(cx.read(port)?, event)
            && let Some(e) = cx.read(s)?.editor()
        {
            let world = e.view.unproject(pos(event.content_position()));
            let insets = super::insets(app, cx)?;
            app.prototype
                .connection(cx, cx.read(s)?, source, world)?
                .map(|drag| Action::Connect(Box::new(drag), insets))
        } else if event.is_primary_action()
            && let Some(points) = *cx.read(app.paint.points)?
            && let Some(e) = cx.read(s)?.editor()
            && let Some(drag) = points.hit(e.view, pos(event.content_position()))
        {
            app.paint.select_point(app, cx, drag.field())?;
            Some(Action::Gradient(Box::new(drag)))
        } else {
            None
        };
        cx.update_in_place(s, |studio| {
            if let Some((e, g, playback)) = input_parts(studio) {
                g.press(e, playback, event, handle);
            }
        })?;
        Ok(())
    };
    let hover = cx.signal(Cursor::Default);
    let hint = cx.signal(None::<&'static str>);
    let hint_at = cx.signal(Origin::default());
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
                } else if studio.editor().is_some_and(|e| e.tools.drawing.is_some())
                    || matches!(
                        studio.gesture.drag.as_ref().map(|d| &d.action),
                        Some(Action::Connect(..))
                    )
                {
                    Cursor::Crosshair
                } else {
                    *r.read(hover)?
                },
            )
        })
        .expect("canvas cursor");
    let held = cx.signal(None::<solor::Instant>);
    let canvas = canvas
        .cursor(cursor)
        .when(app.home.mobile(), |canvas| {
            canvas.on_frame_when(held.map(Option::is_some), move |_, cx| {
                let started = cx.update_in_place(held, Option::take)?;
                let studio = cx.read(s)?;
                if let Some(touch) = studio.gesture.touch.get()
                    && Some(touch.started) == started
                    && studio.editor().is_some_and(|e| studio.gesture.can_hold(e))
                {
                    studio.gesture.cancel_touch();
                    app.after_input(cx, move |cx| open_menu(app, Some(&touch.down), cx))?;
                }
                Ok(())
            })
        })
        .child_when_some(hint, move |&key| {
            component(move |cx| handle_hint(app, cx, key, hint_at))
        })
        .on_hover(move |over, cx| {
            if !over {
                cx.set(hint, None)?;
                cx.set(hover, Cursor::Default)?;
                cx.read(s)?.gesture.pointer.set(None);
                if cx.read(s)?.gesture.corner_hover.is_some()
                    || cx.read(s)?.gesture.gap_hover.is_some()
                    || cx.read(s)?.gesture.measure_target.is_some()
                    || cx
                        .read(s)?
                        .editor()
                        .is_some_and(|e| e.vector_hover.is_some())
                {
                    cx.update_in_place(s, |s| {
                        s.gesture.corner_hover = None;
                        s.gesture.gap_hover = None;
                        s.gesture.measure_target = None;
                        if let Some(e) = s.editor_mut() {
                            e.vector_hover = None;
                        }
                    })?;
                }
            }
            Ok(())
        })
        .on_pointer_down(move |event, cx| {
            cx.set(hint, None)?;
            if event.is_primary_action() || event.button == Some(PointerButton::Middle) {
                cx.focus(app.focus)?;
                cx.capture_pointer();
                // Solor cancels the first contact when a second starts a pinch.
                // Wait for a real drag or tap before picking a layer or drawing.
                if event.sample.kind == PointerKind::Touch {
                    let studio = cx.read(s)?;
                    let started = solor::Instant::now();
                    studio.gesture.touch.set(Some(Touch {
                        down: *event,
                        started,
                    }));
                    if app.home.mobile()
                        && studio.editor().is_some_and(|e| studio.gesture.can_hold(e))
                    {
                        // Pointer IDs are reused. Only wake the canvas for this same contact.
                        cx.spawn(move |cx| async move {
                            solor::sleep(std::time::Duration::from_millis(450)).await?;
                            if cx.read(s, |s| {
                                s.gesture.touch.get().is_some_and(|t| t.started == started)
                            })? {
                                cx.set(held, Some(started))?;
                            }
                            Ok(())
                        });
                    }
                } else {
                    press(event, cx)?;
                }
            }
            Ok(())
        })
        .on_pointer_move(move |event, cx| {
            if let Some(Touch { down, .. }) = cx.read(s)?.gesture.touch.get()
                && down.pointer_id() == event.pointer_id()
            {
                let delta = pos(event.content_position()) - pos(down.content_position());
                if delta.x.hypot(delta.y) < 5. {
                    return Ok(());
                }
                cx.read(s)?.gesture.cancel_touch();
                press(&down, cx)?;
            }
            if !cx.read(s)?.gesture.idle() {
                cx.update_in_place(s, |studio| {
                    if let Some((e, g)) = split(studio) {
                        g.motion(e, event);
                        if let Some(Motion {
                            moved: true,
                            action: Action::Resize { id, .. },
                            ..
                        }) = g.drag.as_ref()
                        {
                            let sizing = e.sizing(*id);
                            use rovar_core::auto_layout::Mode;
                            if sizing.constraints.is_none()
                                && sizing.width == Mode::Fixed
                                && sizing.height == Mode::Fixed
                            {
                                studio.reflow(true);
                            }
                        }
                    }
                })?;
            } else if let Some(e) = cx.read(s)?.editor() {
                let screen = pos(event.content_position());
                let p = e.view.unproject(screen);
                let g = &cx.read(s)?.gesture;
                g.pointer.set(Some(screen));
                let measure = g.measurement(e, event.sample.modifiers.alt);
                let gap = spacing::hit(e, screen);
                let corner = if g.space || g.inline.is_some() {
                    None
                } else {
                    corners::near(e, screen, g.corner_hover)
                };
                let mut label = None;
                let next = if let Some(id) = e.vector_edit
                    && !cx.read(s)?.gesture.space
                {
                    let (segment, cursor) = match vector::hit(e, p) {
                        Some(vector::Hit::Midpoint(i)) => {
                            label = Some("insert-midpoint");
                            (Some((id, i)), Cursor::Crosshair)
                        }
                        Some(vector::Hit::Segment(i, _)) => {
                            ((!e.vector_bend).then_some((id, i)), Cursor::Grab)
                        }
                        Some(vector::Hit::Handle(..)) => (None, Cursor::Pointer),
                        None => (None, Cursor::Default),
                    };
                    if e.vector_hover != segment {
                        cx.update_in_place(s, |s| {
                            if let Some(e) = s.editor_mut() {
                                e.vector_hover = segment;
                            }
                        })?;
                    }
                    cursor
                } else if port_hit(cx.read(port)?, event).is_some()
                    || vector::Drag::endpoint(e, screen).is_some()
                {
                    Cursor::Crosshair
                } else if !g.space && rotation_handle(e, p).is_some() {
                    label = Some("rotate-hint");
                    Cursor::Crosshair
                } else if cx
                    .read(app.paint.points)?
                    .is_some_and(|p| p.hit(e.view, screen).is_some())
                {
                    Cursor::Grabbing
                } else if let Some((_, cursor)) = gap {
                    cursor
                } else if matches!(corner, Some((_, true))) {
                    Cursor::Pointer
                } else {
                    cx.read(app.resize)?
                        .and_then(|frame| {
                            frame.hit(p, e.view.zoom).map(|handle| frame.cursor(handle))
                        })
                        .unwrap_or(Cursor::Default)
                };
                let target = corner.map(|v| v.0);
                let gap = gap.map(|(h, _)| h.index);
                if cx.read(s)?.gesture.corner_hover != target
                    || cx.read(s)?.gesture.gap_hover != gap
                    || cx.read(s)?.gesture.measure_target != measure
                {
                    cx.update_in_place(s, |s| {
                        s.gesture.corner_hover = target;
                        s.gesture.gap_hover = gap;
                        s.gesture.measure_target = measure;
                    })?;
                }
                if label.is_some() {
                    cx.set(hint_at, event.sample.position)?;
                }
                if *cx.read(hint)? != label {
                    cx.set(hint, label)?;
                }
                if *cx.read(hover)? != next {
                    cx.set(hover, next)?;
                }
            }
            Ok(())
        })
        .on_pointer_up(move |event, cx| {
            let tap = cx
                .read(s)?
                .gesture
                .touch
                .get()
                .map(|t| t.down)
                .filter(|down| down.pointer_id() == event.pointer_id());
            if let Some(down) = tap {
                cx.read(s)?.gesture.cancel_touch();
                press(&down, cx)?;
            } else if event.sample.kind == PointerKind::Touch && cx.read(s)?.gesture.drag.is_none()
            {
                return Ok(());
            }
            cx.update_in_place(s, |studio| {
                if let Some((e, g)) = split(studio) {
                    g.release(e, tap.as_ref().unwrap_or(event));
                    studio.changed();
                }
            })
        })
        .on_pointer_cancel(move |pointer, cx| {
            let touch = &cx.read(s)?.gesture.touch;
            if touch.get().is_some_and(|t| t.down.pointer_id() == pointer) {
                touch.take();
                return Ok(());
            }
            cx.update_in_place(s, |studio| {
                if let Some((e, g)) = split(studio)
                    && g.drag.as_ref().is_some_and(|drag| drag.pointer == pointer)
                {
                    g.cancel_drag(e);
                    studio.reflow(false);
                }
            })
        });
    let surface = div()
        .w_full()
        .h_full()
        .child(canvas)
        .child_when_some(s.map(|s| s.gesture.text), move |&id| {
            component(move |cx| typography::input(app, cx, id))
        });
    viewport_events(surface, move |pointer, delta, cx| {
        if cx.read(s)?.gesture.drag.is_some() {
            return Ok(());
        }
        cx.set(hint, None)?;
        cx.update_in_place(s, |studio| {
            if let Some((e, g)) = split(studio) {
                delta.apply(&mut e.view, pointer);
                e.vector_hover = None;
                g.corner_hover = None;
                g.gap_hover = None;
                g.pointer.set(Some(pos(pointer.content_position())));
                g.measure_target = g.measurement(e, pointer.sample.modifiers.alt);
                studio.schedule_save();
            }
        })
    })
}

pub(crate) fn review(app: App, cx: &mut Context<'_>) -> Div {
    let pan = cx.signal(None::<(PointerId, Point, Point)>);
    let canvas = solor::div()
        .absolute()
        .inset(solor::px(0.))
        .overflow_hidden()
        .paint(move |cx| super::render::paint(app, cx))
        .on_pointer_down(move |event, cx| {
            let screen = pos(event.content_position());
            cx.focus(app.focus)?;
            if event.button == Some(PointerButton::Middle) || cx.read(app.state)?.gesture.space {
                if let Some(e) = cx.read(app.state)?.review_editor() {
                    let start = e.view.pan;
                    cx.capture_pointer();
                    cx.set(pan, Some((event.pointer_id(), screen, start)))?;
                }
            } else if event.is_primary_action() {
                cx.update_in_place(app.state, |s| {
                    let Some(e) = s.review_editor_mut() else {
                        return;
                    };
                    if let Some(hit) = Gesture::hit_layer(e, e.view.unproject(screen), screen) {
                        let mods = event.sample.modifiers;
                        let id = if mods.secondary() {
                            hit
                        } else {
                            e.group_target(hit)
                        };
                        select(e, id, mods.shift);
                    } else {
                        e.select_layer(None);
                    }
                })?;
            }
            Ok(())
        })
        .on_pointer_move(move |event, cx| {
            if let Some((id, start, origin)) = *cx.read(pan)?
                && id == event.pointer_id()
            {
                cx.update_in_place(app.state, |s| {
                    if let Some(e) = s.review_editor_mut() {
                        e.view.pan = origin + (pos(event.content_position()) - start);
                    }
                })?;
            }
            Ok(())
        })
        .on_pointer_up(move |_, cx| cx.set(pan, None))
        .on_pointer_cancel(move |_, cx| cx.set(pan, None));
    viewport_events(canvas, move |pointer, delta, cx| {
        if cx.read(pan)?.is_some() {
            return Ok(());
        }
        cx.update_in_place(app.state, |s| {
            if let Some(e) = s.review_editor_mut() {
                delta.apply(&mut e.view, pointer);
            }
        })
    })
}

pub(crate) fn escape(app: App, cx: &mut Context<'_>) -> Result<()> {
    cx.update_in_place(app.state, |s| {
        if let Some((e, g)) = split(s) {
            g.escape(e);
            s.reflow(false);
        }
    })
}

pub fn key(app: App, event: &KeyEvent, cx: &mut KeyDownContext<'_>) -> Result<()> {
    let studio = cx.read(app.state)?;
    let Some(editor) = studio.editor() else {
        return Ok(());
    };
    if *cx.read(app.typing)? {
        return Ok(());
    }
    let mods = event.modifiers;
    if (mods.alt && !matches!(event.key, Key::Escape | Key::Space))
        || (!mods.secondary() && (mods.control || mods.meta))
    {
        return Ok(());
    }
    let sidebar_drag = app.sidebar_dragging(cx)?;
    let dragging = sidebar_drag || studio.gesture.drag.is_some();
    let selecting = !sidebar_drag && studio.gesture.selection_shortcuts(editor);
    let pen_tool = editor.tools.drawing == Some(DrawTool::Shape(ShapeKind::Bezier));
    let shortcut = Shortcut::from(event.key.clone());
    if Key::F10.with(Modifier::Shift).matches(event)
        || Shortcut::from(Key::Named(NamedKey::ContextMenu)).matches(event)
    {
        if !event.repeat && !sidebar_drag && studio.gesture.idle() {
            open_menu(app, None, cx)?;
        }
    } else if let Some(format) = typography::format_shortcut(event)
        && !dragging
        && editor.selected_text.is_some()
    {
        if !event.repeat {
            app.edit(cx, |e| toggle_format(e, format))?;
        }
    } else if let Some(edit) = Edit::selection_shortcut(shortcut.key(), mods) {
        if selecting {
            edit.run(app, cx)?;
        }
    } else if mods.secondary() {
        match *shortcut.key() {
            Key::K if mods.shift && !event.repeat && !dragging => choose(app, cx, Tool::Image)?,
            Key::Digit0 => zoom(app, cx, Zoom::Scale(1.))?,
            Key::Equal | Key::Character('+') => zoom(app, cx, Zoom::In)?,
            Key::Minus => zoom(app, cx, Zoom::Out)?,
            _ => return Ok(()),
        }
    } else {
        match event.key {
            Key::Escape => escape(app, cx)?,
            Key::Space => cx.update_in_place(app.state, |s| s.gesture.space = true)?,
            Key::Digit1 | Key::Character('!') if mods.shift => zoom(app, cx, Zoom::Fit)?,
            Key::Digit2 | Key::Character('@') if mods.shift => zoom(app, cx, Zoom::Selection)?,
            Key::Delete | Key::Backspace if studio.gesture.pen.is_some() => {
                app.history(cx, false)?
            }
            Key::Delete | Key::Backspace if dragging => {}
            Key::Delete | Key::Backspace if cx.read(app.nodes)?.is_some() => {
                vector::perform(app, cx, rovar_core::drawing::nodes::NodeAction::Delete)?
            }
            Key::Delete | Key::Backspace => Edit::Delete.run(app, cx)?,
            Key::Enter if event.repeat || (!selecting && !pen_tool) => {}
            Key::Enter => cx.update_in_place(app.state, |s| {
                if let Some((e, g)) = split(s) {
                    if pen_tool {
                        if g.pen.is_some() {
                            g.finish_pen(e);
                        } else {
                            e.tools.choose(Tool::Move);
                        }
                    } else if e.vector_edit.is_some() {
                        e.end_vector_edit();
                    } else if let Some(id) = e.selected_shape {
                        e.start_vector_edit(id);
                    } else {
                        g.text = e.selected_text;
                    }
                    s.changed();
                }
            })?,
            Key::ArrowUp | Key::ArrowDown | Key::ArrowLeft | Key::ArrowRight => {
                if !selecting || editor.selection_ids().is_empty() {
                    return Ok(());
                }
                let node = cx.read(app.nodes)?.is_some_and(|c| c.selected);
                app.edit(cx, |e| {
                    let d = if mods.shift { 10. } else { 1. };
                    let delta = match event.key {
                        Key::ArrowUp => point(0., -d),
                        Key::ArrowDown => point(0., d),
                        Key::ArrowLeft => point(-d, 0.),
                        _ => point(d, 0.),
                    };
                    if node {
                        vector::nudge(e, delta);
                        return;
                    }
                    let before = e.before_geometry();
                    e.move_selection(&before, delta);
                    e.finish_selection_move(before);
                })?
            }
            Key::Character(ch) if !event.repeat && !dragging => {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_finger_translation_and_zoom_follow_the_midpoint_even_at_zoom_limits() {
        let mut view = Viewport {
            pan: point(-42., 80.),
            zoom: 2.,
        };
        let mut anchor = point(215., 391.);
        let world = view.unproject(anchor);
        for (scale, delta) in [
            (1., point(60., -15.)),
            (2., point(-5., 13.)),
            (100., point(27., -80.)),
            (0.0001, point(20., 11.)),
        ] {
            anchor += delta;
            pinch(&mut view, anchor, scale, delta);
            let error = view.project(world) - anchor;
            assert!(error.x.hypot(error.y) < 0.005);
        }
    }
}
