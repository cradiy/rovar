use super::*;
use crate::scene::bezier::Node;
use crate::scene::bezier::{self, local, ui};
use crate::ui::theme::Color;
use rovar_core::drawing::PathDrag;

pub(in crate::editor) type BezierDraft =
    rovar_core::drawing::BezierDraft<std::sync::Arc<crate::asset::FileAsset>>;

impl Workspace {
    pub(in crate::editor) fn update_bezier_hover(
        &mut self,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let hover = self
            .bounds
            .get()
            .contains(&position)
            .then_some(interaction::pointer(position));
        if let Some(draft) = &mut self.bezier_draft
            && draft.hover != hover
        {
            draft.hover = hover;
            cx.notify();
        }
    }

    fn bezier_preview_nodes(&self) -> Option<[Node; 2]> {
        if self.tools.drawing != Some(DrawTool::Shape(ShapeKind::Bezier)) || self.gesture.is_some()
        {
            return None;
        }
        let draft = self.bezier_draft.as_ref()?;
        let cursor = ui(draft.hover?).map(px);
        if !self.bounds.get().contains(&cursor) {
            return None;
        }
        draft.preview(
            local(self.board_point(draft.shape.board, cursor)),
            self.view.zoom,
        )
    }

    pub(in crate::editor) fn bezier_hover_preview(&self) -> Option<AnyElement> {
        let [from, to] = self.bezier_preview_nodes()?;
        let draft = self.bezier_draft.as_ref()?;
        let origin = self.parent_origin(draft.shape.board);
        let screen = |p: bezier::Point| {
            let p = self.view.screen(origin + ui(p));
            point(px(p.x), px(p.y))
        };
        // Only tessellate the provisional segment; the draft's cached mesh stays untouched.
        let mut path = gpui::PathBuilder::stroke(px(1.5));
        path.move_to(screen(from.anchor));
        path.cubic_bezier_to(
            screen(to.anchor),
            screen(from.outgoing),
            screen(to.incoming),
        );
        let path = path.build().ok()?;
        Some(
            div()
                .id("bezier-hover-preview")
                .debug_selector(|| "bezier-hover-preview".into())
                .absolute()
                .inset_0()
                .child(
                    canvas(
                        move |_, _, _| path.clone(),
                        |bounds, path, window, _| {
                            paint_path(&path, bounds.origin, 1., ACCENT.color().into(), window);
                        },
                    )
                    .size_full(),
                )
                .into_any_element(),
        )
    }

    pub(super) fn place_bezier(
        &mut self,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let board = self
            .bezier_draft
            .as_ref()
            .map(|d| d.shape.board)
            .unwrap_or_else(|| self.board_at(self.board_point(None, position)));
        let p = local(self.board_point(board, position));
        if let Some(draft) = &mut self.bezier_draft {
            if draft.place(p, self.view.zoom) {
                self.finish_bezier(cx);
                cx.stop_propagation();
                return;
            }
        } else {
            let shape = Shape::new(
                0,
                board,
                ShapeKind::Bezier,
                Rect {
                    x: p.x,
                    y: p.y,
                    width: 1.,
                    height: 1.,
                },
            );
            self.select(board, cx);
            self.bezier_draft = Some(BezierDraft::new(shape, p, interaction::pointer(position)));
        }
        self.begin(
            GestureKind::BezierPlace,
            position,
            MouseButton::Left,
            window,
            cx,
        );
    }
    pub(in crate::editor) fn move_bezier_place(&mut self, position: Point<Pixels>, shift: bool) {
        let Some(board) = self.bezier_draft.as_ref().map(|d| d.shape.board) else {
            return;
        };
        let p = local(self.board_point(board, position));
        let draft = self.bezier_draft.as_mut().unwrap();
        draft.drag_handle(p, shift, self.view.zoom);
    }
    pub(in crate::editor) fn cancel_bezier_place(&mut self) {
        if let Some(draft) = &mut self.bezier_draft {
            draft.cancel_place();
        }
    }
    pub(in crate::editor) fn discard_bezier(&mut self) {
        self.bezier_draft = None;
        self.shape_paths.borrow_mut().remove(&0);
    }
    pub(in crate::editor) fn finish_bezier(&mut self, cx: &mut Context<Self>) {
        let Some(mut draft) = self.bezier_draft.take() else {
            return;
        };
        self.shape_paths.borrow_mut().remove(&0);
        self.tools.drawing = None;
        if draft.nodes().len() < 2 {
            cx.notify();
            return;
        }
        let id = self.next_id;
        self.next_id += 1;
        draft.shape.id = id;
        draft.shape.name = crate::i18n::message("pen-name", &[("id", id.to_string())]);
        (draft.shape.board, draft.shape.rect) =
            self.parent_for_rect(draft.shape.board, draft.shape.rect);
        self.shapes.push(draft.shape);
        self.history.borrow_mut().break_group();
        self.history.borrow_mut().record(
            vec![Change::Shape {
                id,
                index: self.shapes.len() - 1,
                value: None,
            }],
            None,
        );
        self.select_shape(id, cx);
    }
    pub(in crate::editor) fn bezier_history(
        &mut self,
        redo: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.gesture.is_some() {
            self.finish_gesture(window, cx);
        }
        if let Some(draft) = &mut self.bezier_draft {
            draft.replay(redo);
            cx.notify();
        }
    }
    pub(in crate::editor) fn move_bezier_node(
        &mut self,
        id: usize,
        index: usize,
        part: usize,
        position: Point<Pixels>,
        shift: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(before) = self.path_before.as_ref() else {
            return;
        };
        if self
            .gesture
            .is_some_and(|g| !g.past_threshold(interaction::pointer(position)))
        {
            if let Some(shape) = self.shapes.iter_mut().find(|s| s.id == id)
                && shape != before
            {
                shape.clone_from(before);
                self.sync_fields(cx);
                cx.notify();
            }
            return;
        }
        let drag = if part >= 3 {
            let cursor = ui(self.gesture.unwrap().start).map(px);
            PathDrag::Segment {
                start: local(self.board_point(before.board, cursor)),
                t: (part != 3).then_some(self.vector_segment_t),
            }
        } else {
            PathDrag::Handle(part)
        };
        let p = local(self.board_point(before.board, position));
        if let Some(shape) = self.shapes.iter_mut().find(|s| s.id == id) {
            rovar_core::drawing::edit_path(shape, before, index, drag, p, shift);
        }
        self.sync_fields(cx);
    }
    pub(super) fn bezier_handles(
        &self,
        shape: &Shape,
        outset: f32,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let id = shape.id;
        let nodes: Vec<_> = shape
            .nodes
            .0
            .iter()
            .map(|node| {
                node.map(|p| {
                    bezier::point(
                        outset + p.x * shape.rect.width * self.view.zoom,
                        outset + p.y * shape.rect.height * self.view.zoom,
                    )
                })
            })
            .collect();
        // Node stores f32 coordinates; build the control guide in screen-local pixels.
        let mut guide = gpui::PathBuilder::stroke(px(1.));
        if self.vector_edit == Some(id) && !nodes.is_empty() {
            guide.move_to(ui(nodes[0].anchor).map(px));
            for i in 0..nodes.len() - 1 + usize::from(shape.closed) {
                let a = nodes[i];
                let b = nodes[(i + 1) % nodes.len()];
                guide.cubic_bezier_to(
                    ui(b.anchor).map(px),
                    ui(a.outgoing).map(px),
                    ui(b.incoming).map(px),
                );
            }
            if shape.closed {
                guide.close();
            }
        }
        for node in &nodes {
            guide.move_to(point(px(node.incoming.x), px(node.incoming.y)));
            guide.line_to(point(px(node.anchor.x), px(node.anchor.y)));
            guide.line_to(point(px(node.outgoing.x), px(node.outgoing.y)));
        }
        let path = guide.build().ok();
        let mut elements = vec![
            div()
                .debug_selector(move || format!("bezier-guides-{id}"))
                .absolute()
                .inset_0()
                .child(
                    canvas(
                        move |_, _, _| path.clone(),
                        |bounds, path, window, _| {
                            if let Some(path) = path {
                                paint_path(&path, bounds.origin, 1., ACCENT.color().into(), window);
                            }
                        },
                    )
                    .size_full(),
                )
                .into_any_element(),
        ];
        let selected_node = self.active_node();
        for (index, node) in nodes.iter().enumerate() {
            let active = selected_node == Some((id, index));
            for (part, p) in [(1, node.incoming), (2, node.outgoing), (0, node.anchor)] {
                if part != 0 && p == node.anchor {
                    continue;
                }
                elements.push(
                    div()
                        .id(("bezier-node", index * 3 + part))
                        .debug_selector(move || format!("bezier-node-{index}-{part}"))
                        .absolute()
                        .left(px(p.x - 6.))
                        .top(px(p.y - 6.))
                        .size(px(12.))
                        .cursor(if self.vector_edit == Some(id) {
                            CursorStyle::Arrow
                        } else {
                            CursorStyle::Crosshair
                        })
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            div()
                                .size(px(if part == 0 { 8. } else { 6. }))
                                .when(part != 0 || node.smooth, |el| el.rounded_full())
                                .bg(if active && part == 0 {
                                    ACCENT.color()
                                } else {
                                    Color::Handle.color()
                                })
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
                                } else if id != 0 {
                                    if !this.layer_editable(id) {
                                        cx.stop_propagation();
                                        return;
                                    }
                                    this.selected_node = Some((id, index));
                                    this.path_before =
                                        this.shapes.iter().find(|s| s.id == id).cloned();
                                    this.begin(
                                        GestureKind::BezierEdit { id, index, part },
                                        event.position,
                                        event.button,
                                        window,
                                        cx,
                                    );
                                }
                            }),
                        )
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(move |this, _: &gpui::MouseDownEvent, window, cx| {
                                if id != 0 && this.layer_editable(id) {
                                    this.selected_node = Some((id, index));
                                    this.open_context_menu(
                                        Some(id),
                                        false,
                                        window.raw_mouse_position(),
                                        window,
                                        cx,
                                    );
                                }
                                cx.stop_propagation();
                            }),
                        )
                        .into_any_element(),
                );
            }
        }
        elements
    }
}

#[cfg(test)]
mod tests;
