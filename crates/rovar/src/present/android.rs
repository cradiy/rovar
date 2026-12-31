use super::{App, Context, Player, Result, SnapshotTransition, State, Transition, animate, stop};

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Back {
    Controls,
    Overlay(usize),
    Frame(usize),
    Editor,
}

impl Player {
    pub(crate) fn back(&self) -> Back {
        if self.fullscreen {
            Back::Controls
        } else if let Some(overlay) = self.overlay {
            Back::Overlay(overlay.id)
        } else if let Some(&id) = self.history.last() {
            Back::Frame(id)
        } else {
            Back::Editor
        }
    }

    // Resolve the destination once without popping history, dropping media,
    // or replacing the current frame's scroll and hit-test state.
    pub(crate) fn preview_back(&self) -> Option<(usize, State)> {
        let id = match self.back() {
            Back::Overlay(_) => self.frame,
            Back::Frame(id) => id,
            Back::Controls | Back::Editor => return None,
        };
        let mut scroll = State::default();
        scroll.active = true;
        scroll.offsets.clone_from(&self.scroll.offsets);
        scroll.refresh(&self.editor, Some([id, id]));
        Some((id, scroll))
    }
}

impl Back {
    pub(crate) fn commit(
        self,
        app: App,
        cx: &mut Context<'_>,
        motion: &SnapshotTransition,
    ) -> Result<()> {
        match self {
            Self::Controls => cx.update_in_place(app.player, |p| {
                if let Some(p) = p {
                    p.fullscreen = false;
                    p.press = None;
                }
            }),
            Self::Editor => stop(app, cx, motion),
            Self::Overlay(_) => {
                animate(app, cx, motion, Transition::Instant, Player::close_overlay)
            }
            Self::Frame(_) => animate(app, cx, motion, Transition::Instant, Player::previous),
        }
    }
}
