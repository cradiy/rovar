use super::{App, Player, stop};
use crate::ui;
use rovar_i18n::{count, message};
use solor::{
    Div, Instant, SharedString, SnapshotTransition, Styled, component, div, percent, px, text,
};
use std::time::Duration;
use uuid::Uuid;

const TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Clone)]
pub(crate) struct Session {
    pub(crate) tab: Uuid,
    pub(crate) id: Uuid,
    exit: Exit,
}

#[derive(Clone)]
enum Exit {
    Idle,
    Pending {
        agent: SharedString,
        deadline: Instant,
    },
    Rejected(SharedString),
}

impl Session {
    pub(super) fn start(tab: Uuid, current: Option<&Self>) -> Self {
        // Restarting the prototype is still the same presentation.
        current
            .filter(|s| s.tab == tab)
            .cloned()
            .unwrap_or_else(|| Self {
                tab,
                id: Uuid::new_v4(),
                exit: Exit::Idle,
            })
    }

    pub(crate) fn request(&mut self, agent_name: &str, now: Instant) {
        if matches!(self.exit, Exit::Idle) {
            self.exit = Exit::Pending {
                agent: agent_name.to_owned().into(),
                deadline: now + TIMEOUT,
            };
        }
    }

    pub(crate) fn status(&self, now: Instant) -> (&'static str, Option<&str>, Option<u64>) {
        match &self.exit {
            Exit::Idle => ("idle", None, None),
            Exit::Pending { agent, deadline } => {
                ("pending", Some(agent), Some(seconds_left(*deadline, now)))
            }
            Exit::Rejected(agent) => ("rejected", Some(agent), None),
        }
    }

    fn pending(&self) -> Option<(Uuid, Instant)> {
        match self.exit {
            Exit::Pending { deadline, .. } => Some((self.id, deadline)),
            Exit::Idle | Exit::Rejected(_) => None,
        }
    }

    fn reject(&mut self, id: Uuid) {
        if self.id == id
            && let Exit::Pending { agent, .. } = &self.exit
        {
            self.exit = Exit::Rejected(agent.clone());
        }
    }
}

fn seconds_left(deadline: Instant, now: Instant) -> u64 {
    let left = deadline.saturating_duration_since(now);
    left.as_secs() + u64::from(left.subsec_nanos() != 0)
}

fn pending(player: &Option<Player>) -> Option<(Uuid, Instant)> {
    player.as_ref()?.session.pending()
}

pub(super) fn notice(app: App, motion: SnapshotTransition) -> Div {
    let c = app.colors;
    let prompt = app.player.map(|player| {
        let session = &player.as_ref()?.session;
        let Exit::Pending { agent, deadline } = &session.exit else {
            return None;
        };
        Some((session.id, *deadline, agent.clone()))
    });
    div()
        .absolute()
        .top(px(64.))
        .left(px(12.))
        .right(px(12.))
        .items_center()
        .child_match(prompt, move |request| {
            let (id, deadline, agent) = request.clone()?;
            let title = message("presentation-exit-request", &[("name", agent.to_string())]);
            let motion = motion.clone();
            Some(component(move |cx| {
                let seconds = cx.signal(seconds_left(deadline, Instant::now()));
                cx.spawn(move |cx| async move {
                    loop {
                        let now = Instant::now();
                        let remaining = seconds_left(deadline, now);
                        if remaining == 0 {
                            // Do not depend on a frame callback in a covered window.
                            cx.update_in_place(app.player, |player| {
                                if pending(player) == Some((id, deadline)) {
                                    *player = None;
                                }
                            })?;
                            return Ok(());
                        }
                        cx.set(seconds, remaining)?;
                        let next = deadline - Duration::from_secs(remaining - 1);
                        solor_io::sleep(next.saturating_duration_since(now)).await?;
                    }
                });
                ui::row()
                    .max_w(percent(100.))
                    .gap(px(16.))
                    .px(px(16.))
                    .py(px(12.))
                    .rounded(px(14.))
                    .border(px(1.))
                    .border_color(c.border)
                    .shadow(ui::floating_shadow())
                    .bg(c.panel)
                    .on_pointer_down(|_, _| Ok(()))
                    .child(
                        div()
                            .min_w(px(0.))
                            .gap(px(4.))
                            .child(text(title).font_weight(600))
                            .child(
                                text(seconds.map(|&n| {
                                    SharedString::from(count(
                                        "presentation-exit-countdown",
                                        n as usize,
                                    ))
                                }))
                                .text_color(c.muted),
                            ),
                    )
                    .child(ui::dialog_choices(
                        app,
                        cx,
                        ("presentation-exit-deny", move |cx| {
                            cx.update_in_place(app.player, |player| {
                                if let Some(player) = player {
                                    player.session.reject(id);
                                }
                            })
                        }),
                        ("presentation-exit-allow", move |cx| {
                            if pending(cx.read(app.player)?) == Some((id, deadline)) {
                                stop(app, cx, &motion)?;
                            }
                            Ok(())
                        }),
                        false,
                    ))
            }))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retry_and_restart_keep_the_first_request_and_fixed_deadline() {
        let tab = Uuid::new_v4();
        let mut session = Session::start(tab, None);
        let start = Instant::now();
        assert_eq!(session.status(start), ("idle", None, None));
        session.request("Codex", start);
        let deadline = start + Duration::from_secs(60);
        assert_eq!(session.pending(), Some((session.id, deadline)));
        assert_eq!(session.status(start), ("pending", Some("Codex"), Some(60)));

        let mut resumed = Session::start(tab, Some(&session));
        resumed.request("Pi", start + Duration::from_secs(40));
        assert_eq!(resumed.pending(), session.pending());
        assert_eq!(
            resumed.status(deadline - Duration::from_millis(1)),
            ("pending", Some("Codex"), Some(1))
        );
        assert_eq!(seconds_left(deadline, deadline), 0);
        assert_eq!(seconds_left(deadline, deadline + Duration::from_secs(5)), 0);
    }

    #[test]
    fn rejection_and_stale_callbacks_are_scoped_to_one_presentation() {
        let now = Instant::now();
        let tab = Uuid::new_v4();
        let mut session = Session::start(tab, None);
        session.request("Pi", now);
        let previous = session.pending();
        session.reject(session.id);
        let mut resumed = Session::start(tab, Some(&session));
        resumed.request("Codex", now + TIMEOUT);
        assert_eq!(
            resumed.status(now + TIMEOUT),
            ("rejected", Some("Pi"), None)
        );
        assert_eq!(resumed.pending(), None);

        for mut next in [
            Session::start(tab, None),
            Session::start(Uuid::new_v4(), Some(&session)),
        ] {
            next.request("Codex", now);
            next.reject(session.id);
            assert_ne!(next.pending(), previous);
            assert_eq!(next.status(now), ("pending", Some("Codex"), Some(60)));
        }
    }
}
