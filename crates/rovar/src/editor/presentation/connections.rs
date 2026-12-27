use super::*;
use crate::scene::bezier::{local, ui};
use gpui::{PathBuilder, canvas};

pub(super) type Connection =
    rovar_core::presentation::connections::Connection<std::sync::Arc<crate::asset::FileAsset>>;

impl Workspace {
    pub(in crate::editor) fn move_connection(&mut self, position: Point<Pixels>) {
        let end = local(self.board_point(None, position));
        let (left, right) = self.canvas_insets();
        let bounds = self.bounds.get();
        let x = f32::from(position.x - bounds.origin.x);
        let over_canvas =
            bounds.contains(&position) && x >= left && x <= f32::from(bounds.size.width) - right;
        if let Some(drag) = &mut self.presentation.connection {
            drag.update(&self.model, end, over_canvas);
        }
    }

    pub(in crate::editor) fn finish_connection(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(connection) = self.presentation.connection.take()
            && connection.target.is_some()
            && !self.preview_read_only()
        {
            self.suspend(window, cx);
            connection.finish(&mut self.model);
            cx.notify();
        }
    }

    pub(in crate::editor) fn cancel_connection(&mut self) {
        self.presentation.connection = None;
    }

    fn begin_connection(
        &mut self,
        source: usize,
        event: &gpui::MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.preview_read_only() || !self.presentation.tab || !self.layer_editable(source) {
            return;
        }
        self.suspend(window, cx);
        let trigger = self.presentation.trigger;
        self.presentation.connection = Some(Connection::new(
            &self.model,
            source,
            trigger,
            self.prototype_action_index(source, trigger),
            local(self.board_point(None, event.position)),
            || self.snapshot_page_state(cx),
        ));
        self.begin(
            GestureKind::PrototypeConnection,
            event.position,
            event.button,
            window,
            cx,
        );
    }

    pub(in crate::editor) fn prototype_connections(
        &self,
        index: &scene_index::Index,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        if !self.presentation.tab || self.preview.is_some() || self.preview_read_only() {
            return None;
        }
        let drag = self.presentation.connection.as_ref();
        let wires = self.connection_wires(index, self.presentation.trigger, drag);
        let line_count = wires.len();
        let mut overlay = div()
            .debug_selector(move || format!("prototype-wires-{line_count}"))
            .absolute()
            .inset_0()
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, _| {
                        let screen = |p| ui(p).map(px) + bounds.origin;
                        for wire in &wires {
                            if !wire.visible(bounds.size.width.into(), bounds.size.height.into()) {
                                continue;
                            }
                            let mut line =
                                PathBuilder::stroke(px(if wire.active { 2. } else { 1.5 }));
                            if wire.trigger == Trigger::Hover {
                                line = line.dash_array(&[px(5.), px(4.)]);
                            }
                            let to = screen(wire.to);
                            line.move_to(screen(wire.from));
                            line.cubic_bezier_to(to, screen(wire.first), screen(wire.last));
                            line.move_to(to + point(px(7. * wire.direction), px(-4.)));
                            line.line_to(to);
                            line.line_to(to + point(px(7. * wire.direction), px(4.)));
                            let color = if wire.trigger == Trigger::Click {
                                ACCENT.color()
                            } else {
                                TEXT.color()
                            };
                            if let Ok(path) = line.build() {
                                window.paint_path(
                                    path,
                                    color.opacity(if wire.active { 1. } else { 0.55 }),
                                );
                            }
                        }
                    },
                )
                .absolute()
                .size_full(),
            );
        if let Some(rect) = drag
            .and_then(|c| c.target.as_ref())
            .and_then(|(id, _)| self.indexed_world_bounds(*id, index))
        {
            let p = self.view.project(rect.origin());
            overlay = overlay.child(
                div()
                    .debug_selector(|| "prototype-target".into())
                    .absolute()
                    .left(px(p.x))
                    .top(px(p.y))
                    .w(px(rect.width * self.view.zoom))
                    .h(px(rect.height * self.view.zoom))
                    .border_2()
                    .border_color(ACCENT.color()),
            );
        }
        if self.gesture.is_none()
            && let Some((source, p)) = self.connection_port(index)
        {
            overlay = overlay.child(
                div()
                    .id("prototype-port")
                    .debug_selector(|| "prototype-port".into())
                    .absolute()
                    .left(px(p.x - 8.))
                    .top(px(p.y - 8.))
                    .size(px(16.))
                    .rounded_full()
                    .bg(ACCENT.color())
                    .border_2()
                    .border_color(PANEL.color())
                    .cursor_crosshair()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event, window, cx| {
                            this.begin_connection(source, event, window, cx)
                        }),
                    ),
            );
        }
        Some(overlay.into_any_element())
    }
}
