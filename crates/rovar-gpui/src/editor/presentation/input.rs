use super::*;
use crate::scene::bezier::local;
use rovar_core::presentation::scroll::Press;
#[cfg(test)]
mod tests;

impl Workspace {
    pub(super) fn playback_target(&self, world: Point<f32>) -> Option<usize> {
        let playback = self.presentation.playback.as_ref()?;
        let root = playback.overlay.map_or(playback.current, |o| o.target);
        self.model
            .playback_target(&self.presentation.scroll, root, local(world))
    }

    pub(super) fn playback_hit(
        &self,
        world: Point<f32>,
        trigger: Trigger,
    ) -> Option<(usize, Action)> {
        self.playback_action_at(self.playback_target(world), trigger)
    }

    pub(super) fn playback_press(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        self.presentation.press = None;
        if self.overlay_outside_click(position, cx) {
            return;
        }
        let world = self.playback_world(position);
        let hit = self.playback_target(world);
        self.presentation.press = Some(Press::new(
            local(position.map(f32::from)),
            self.playback_action_at(hit, Trigger::Click),
            self.playback_scroll_containers(&self.presentation.scroll, hit),
            self.playback_scrollbar(world),
        ));
    }

    pub(super) fn playback_drag(
        &mut self,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(mut press) = self.presentation.press.take() else {
            return false;
        };
        let position = local(position.map(f32::from));
        if press.moved(position) {
            self.leave_playback_hover(window, cx);
        }
        let zoom = self.playback_coordinates().0.zoom;
        if press.drag(&self.model, &mut self.presentation.scroll, position, zoom) {
            self.playback_hover(false, cx);
            cx.notify();
        }
        self.presentation.press = Some(press);
        true
    }

    pub(super) fn playback_release(
        &mut self,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(press) = self.presentation.press.take() else {
            return;
        };
        if self.playback_coordinates().1.contains(&position)
            && let Some((source, action)) = press.click(local(position.map(f32::from)), || {
                self.playback_hit(self.playback_world(position), Trigger::Click)
            })
        {
            self.playback_click(source, action, window, cx);
        }
    }
}
