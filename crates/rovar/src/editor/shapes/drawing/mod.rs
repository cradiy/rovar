use super::*;
use crate::scene::bezier::{local, ui};
use crate::ui::theme::Color;

pub(in crate::editor) type Draft =
    rovar_core::drawing::Draft<std::sync::Arc<crate::asset::FileAsset>>;

impl Workspace {
    pub(in crate::editor) fn start_drawing(
        &mut self,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(kind) = self.tools.drawing else {
            return;
        };
        if matches!(kind, DrawTool::Board | DrawTool::Text) {
            let start = self.board_point(None, position);
            self.box_draft = Some(BoxDraft {
                kind,
                start,
                rect: Rect {
                    x: start.x,
                    y: start.y,
                    width: 0.,
                    height: 0.,
                },
            });
            self.begin(GestureKind::Draw, position, MouseButton::Left, window, cx);
            let start = self.snap_point(start, [true, true], None);
            if let Some(draft) = &mut self.box_draft {
                draft.start = start;
                draft.rect.x = start.x;
                draft.rect.y = start.y;
            }
            return;
        }
        let DrawTool::Shape(kind) = kind else {
            return;
        };
        if kind.is_asset() {
            return;
        }
        if kind == ShapeKind::Bezier {
            self.place_bezier(position, window, cx);
            return;
        }
        let board = self.board_at(self.board_point(None, position));
        let p = self.board_point(board, position);
        let shape = Shape::new(
            0,
            board,
            kind,
            Rect {
                x: p.x,
                y: p.y,
                width: 0.,
                height: 0.,
            },
        );
        self.draft = Some(Draft::new(shape, local(p), self.selected_shape()));
        self.begin(GestureKind::Draw, position, MouseButton::Left, window, cx);
        if kind != ShapeKind::Pen {
            let origin = self.parent_origin(board);
            let p = self.snap_point(p + origin, [true, true], None) - origin;
            self.draft.as_mut().unwrap().set_start(local(p));
        }
    }
    pub(in crate::editor) fn move_drawing(&mut self, position: Point<Pixels>, shift: bool) {
        let moved = self
            .gesture
            .is_none_or(|g| g.past_threshold(interaction::pointer(position)));
        if let Some(draft) = &self.box_draft {
            let start = draft.start;
            let end = if moved {
                self.board_point(None, position)
            } else {
                start
            };
            let rect = self.snap_box_rect(start, end, shift);
            self.box_draft.as_mut().unwrap().rect = rect;
            return;
        }
        let Some(draft) = self.draft.as_ref() else {
            return;
        };
        let board = draft.shape.board;
        let kind = draft.shape.kind;
        let start = ui(draft.start());
        let origin = self.parent_origin(board);
        let mut p = if moved || kind == ShapeKind::Pen {
            self.board_point(board, position)
        } else {
            start
        };
        if !kind.is_path() {
            let mut rect = self.snap_box_rect(start + origin, p + origin, shift);
            rect.x -= origin.x;
            rect.y -= origin.y;
            self.draft.as_mut().unwrap().shape.rect = rect;
            return;
        } else if kind.is_line() {
            if shift {
                p = snap_line(start, p);
            }
            if moved {
                p = self.snap_point(p + origin, [true, true], shift.then_some(p - start)) - origin;
            }
            self.draft.as_mut().unwrap().set_line_end(local(p));
            return;
        }
        self.draft
            .as_mut()
            .unwrap()
            .sample(local(p), self.view.zoom);
    }
    pub(in crate::editor) fn finish_drawing(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(draft) = self.box_draft.take() {
            if draft.rect.width.min(draft.rect.height) * self.view.zoom >= 2. {
                self.tools.drawing = None;
                if draft.kind == DrawTool::Board {
                    self.add_artboard(draft.rect, cx);
                } else {
                    let (board, rect) = self.parent_for_rect(None, draft.rect);
                    self.add_text(board, rect, window, cx);
                }
            }
            cx.notify();
            return;
        }
        self.shape_paths.borrow_mut().remove(&0);
        let Some(mut draft) = self.draft.take() else {
            return;
        };
        if !draft.large_enough(self.view.zoom) {
            cx.notify();
            return;
        }
        let id = self.next_id;
        self.next_id += 1;
        draft.shape.id = id;
        draft.shape.name = format!("{} {id}", crate::scene::shape::label(draft.shape.kind));
        (draft.shape.board, draft.shape.rect) =
            self.parent_for_rect(draft.shape.board, draft.shape.rect);
        self.shapes.push(draft.shape);
        self.history.borrow_mut().record(
            vec![Change::Shape {
                id,
                index: self.shapes.len() - 1,
                value: None,
            }],
            None,
        );
        self.tools.drawing = None;
        self.select_shape(id, cx);
    }
    pub(in crate::editor) fn move_line_endpoint(
        &mut self,
        id: usize,
        end: usize,
        position: Point<Pixels>,
        shift: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(board) = self.shapes.iter().find(|s| s.id == id).map(|s| s.board) else {
            return;
        };
        let origin = self.parent_origin(board);
        let mut p = self.board_point(board, position);
        let Some(before) = self.path_before.as_ref() else {
            return;
        };
        let before = before.clone();
        let anchor = crate::scene::bezier::ui(before.display_path_point(1 - end));
        if shift {
            p = snap_line(anchor, p);
        }
        // A click on the endpoint must not jump to a nearby target.
        let moved = self
            .gesture
            .is_none_or(|g| g.past_threshold(interaction::pointer(position)));
        if !moved {
            return;
        }
        p = self.snap_point(p + origin, [true, true], shift.then_some(p - anchor)) - origin;
        if let Some(shape) = self.shapes.iter_mut().find(|s| s.id == id) {
            *shape = before;
            rovar_core::drawing::move_endpoint(shape, end, local(p));
        }
        self.sync_fields(cx);
    }
    pub(super) fn line_handles(
        &self,
        shape: &Shape,
        outset: f32,
        cx: &mut Context<Self>,
    ) -> Vec<gpui::Stateful<Div>> {
        let id = shape.id;
        shape
            .points
            .0
            .iter()
            .take(2)
            .enumerate()
            .map(|(end, p)| {
                div()
                    .id(("line-end", end))
                    .debug_selector(move || format!("line-end-{end}"))
                    .absolute()
                    .left(px(outset + p.x * shape.rect.width * self.view.zoom - 6.))
                    .top(px(outset + p.y * shape.rect.height * self.view.zoom - 6.))
                    .size(px(12.))
                    .cursor(CursorStyle::Crosshair)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .size(px(8.))
                            .rounded_full()
                            .bg(Color::Handle.color())
                            .border_1()
                            .border_color(ACCENT.color()),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                            let event = &gpui::MouseDownEvent {
                                position: window.raw_mouse_position(),
                                ..event.clone()
                            };
                            if this.space_down {
                                this.begin(
                                    GestureKind::Pan {
                                        original: crate::scene::bezier::local(this.view.pan),
                                    },
                                    event.position,
                                    event.button,
                                    window,
                                    cx,
                                );
                            } else {
                                this.path_before = this.shapes.iter().find(|s| s.id == id).cloned();
                                this.begin(
                                    GestureKind::LineEnd { id, end },
                                    event.position,
                                    event.button,
                                    window,
                                    cx,
                                );
                            }
                        }),
                    )
            })
            .collect()
    }
}

pub(super) fn snap_line(origin: Point<f32>, p: Point<f32>) -> Point<f32> {
    ui(rovar_core::geometry::snap_line(local(origin), local(p)))
}

#[cfg(test)]
mod tests;
