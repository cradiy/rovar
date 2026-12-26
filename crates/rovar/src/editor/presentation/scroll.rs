use super::*;
use crate::scene::bezier::{local, ui};
use crate::scene::presentation::ScrollAxis;
pub(in crate::editor) use rovar_core::presentation::scroll::State;

mod controls;
pub(super) mod paint;
#[cfg(test)]
mod tests;

impl Workspace {
    pub(in crate::editor) fn refresh_playback_scroll(&mut self) {
        let roots = self.presentation.playback.as_ref().map(|playback| {
            [
                playback.current,
                playback
                    .overlay
                    .map_or(playback.current, |overlay| overlay.target),
            ]
        });
        self.presentation.scroll.refresh(&self.model, roots);
    }

    pub(in crate::editor) fn playback_scroll_offset(&self, id: usize) -> Point<f32> {
        ui(self.presentation.scroll.offset(id))
    }

    pub(in crate::editor::presentation) fn scroll_by(
        &mut self,
        containers: &[usize],
        delta: Point<f32>,
    ) -> bool {
        self.presentation
            .scroll
            .scroll_by(&self.model, containers, local(delta))
    }

    pub(super) fn playback_wheel(
        &mut self,
        event: &gpui::ScrollWheelEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.leave_playback_hover(window, cx);
        let world = self.playback_world(event.position);
        let containers =
            self.playback_scroll_containers(&self.presentation.scroll, self.playback_target(world));
        let delta = event
            .delta
            .pixel_delta(px(24.))
            .map(|v| -f32::from(v) / self.playback_coordinates().0.zoom);
        let delta = if event.modifiers.shift && delta.x == 0. {
            point(delta.y, 0.)
        } else {
            delta
        };
        if delta != point(0., 0.)
            && let Some(press) = &mut self.presentation.press
        {
            press.cancel_click();
        }
        if self.scroll_by(&containers, delta) {
            self.playback_hover(false, cx);
            cx.notify();
        }
        cx.stop_propagation();
    }

    pub(super) fn playback_scroll_to(
        &mut self,
        target: usize,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.presentation.scroll.scroll_to(&self.model, target);
        self.playback_hover(false, cx);
        cx.notify();
    }
}
