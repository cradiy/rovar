use super::{
    Panel,
    session::{Change, Form, Mode},
};
use crate::ui::{self, center, show};
use rovar_client::UserMessage;
use rovar_i18n::t;
use solor::{
    Context, Div, SharedString, Signal, Styled, div, keyboard::FocusHandle, px, text,
    text::TextInputState,
};

#[derive(Clone, Copy)]
pub(super) struct LoginFields {
    user: Signal<TextInputState>,
    password: Signal<TextInputState>,
    team: Signal<TextInputState>,
}

impl LoginFields {
    pub fn new(cx: &mut Context<'_>, username: &str) -> Self {
        Self {
            user: cx.signal(TextInputState::new(username)),
            password: cx.signal(TextInputState::new("")),
            team: cx.signal(TextInputState::new("")),
        }
    }
}

impl Panel {
    pub(super) fn login(
        self,
        cx: &mut Context<'_>,
        form: Form,
        mode: Signal<Mode>,
        fields: LoginFields,
    ) -> Div {
        let app = self.app;
        let c = app.colors;
        let LoginFields {
            user,
            password,
            team,
        } = fields;
        let user_focus = FocusHandle::new();
        let password_focus = FocusHandle::new();
        let team_focus = FocusHandle::new();
        let has_username = !cx.read(user).expect("account").text().is_empty();
        let register = form.resume.is_none() && (form.personal || form.teams);
        let choose_team = form.personal && form.teams;
        let default_mode = if form.personal {
            Mode::Personal
        } else {
            Mode::Team
        };
        let submit = move |cx: &mut Context<'_>| {
            if *cx.read(self.busy)? {
                return Ok(());
            }
            let username = cx.read(user)?.text().trim().to_owned();
            let secret = cx.read(password)?.text();
            let mode = *cx.read(mode)?;
            if username.is_empty() {
                return cx.focus(user_focus);
            }
            if secret.is_empty() {
                return cx.focus(password_focus);
            }
            if mode != Mode::Login && secret.chars().count() < 6 {
                cx.set(self.error, Some(UserMessage::Key("server-password-short")))?;
                return cx.focus(password_focus);
            }
            let team_name = cx.read(team)?.text().trim().to_owned();
            if mode == Mode::Team && team_name.is_empty() {
                cx.set(self.error, Some(UserMessage::Key("server-team-required")))?;
                return cx.focus(team_focus);
            }
            let change = Change::Authenticate {
                form: form.clone(),
                mode,
                username,
                password: secret.to_owned(),
                team: team_name,
            };
            cx.update_in_place(password, |value| *value = TextInputState::new(""))?;
            self.submit(cx, change)
        };
        let enter = submit.clone();
        let label = cx
            .derived(move |r| {
                Ok(SharedString::from(t(if *r.read(self.busy)? {
                    "server-connecting"
                } else if *r.read(mode)? == Mode::Login {
                    "server-sign-in"
                } else {
                    "server-register"
                })))
            })
            .expect("account action");
        div()
            .items_stretch()
            .gap(px(18.))
            .when(register && choose_team, |el| {
                el.child(
                    super::tabs(
                        cx,
                        app,
                        mode,
                        [
                            (Mode::Personal, "server-register-personal"),
                            (Mode::Team, "server-register-team"),
                        ],
                        move |option, cx| {
                            cx.set(self.error, None)?;
                            cx.set(mode, option)
                        },
                    )
                    .display(mode.map(|m| show(*m != Mode::Login))),
                )
            })
            .child(
                self.field(
                    "server-username",
                    ui::text_input(app, user)
                        .placeholder(t("server-username"))
                        .focus_handle(user_focus)
                        .auto_focus(!has_username)
                        .on_submit({
                            let submit = submit.clone();
                            move |_, cx| submit(cx)
                        }),
                ),
            )
            .child(
                self.field(
                    "server-password",
                    self.password(password)
                        .placeholder(t("server-password"))
                        .focus_handle(password_focus)
                        .auto_focus(has_username)
                        .on_submit(move |_, cx| enter(cx)),
                ),
            )
            .child(
                self.field(
                    "space-team-name",
                    ui::text_input(app, team)
                        .placeholder(t("space-team-name"))
                        .focus_handle(team_focus)
                        .on_submit({
                            let submit = submit.clone();
                            move |_, cx| submit(cx)
                        }),
                )
                .display(mode.map(|m| show(*m == Mode::Team))),
            )
            .child(
                center()
                    .h(px(44.))
                    .mt(px(4.))
                    .rounded(px(9.))
                    .cursor_pointer()
                    .bg(c.accent)
                    .text_color(c.on_accent)
                    .opacity(self.busy.map(|busy| if *busy { 0.5 } else { 1. }))
                    .child(text(label).font_weight(600))
                    .on_click(submit),
            )
            .when(register, |el| {
                el.child(
                    center()
                        .gap(px(6.))
                        .border_t(px(1.))
                        .border_color(c.border)
                        .pt(px(18.))
                        .h(px(43.))
                        .text_size(px(12.))
                        .text_color(c.muted)
                        .child(text(mode.map(|m| {
                            SharedString::from(t(if *m == Mode::Login {
                                "server-new-account"
                            } else {
                                "server-existing-account"
                            }))
                        })))
                        .child(
                            text(mode.map(|m| {
                                SharedString::from(t(if *m == Mode::Login {
                                    "server-register"
                                } else {
                                    "server-sign-in"
                                }))
                            }))
                            .text_color(c.accent),
                        )
                        .cursor_pointer()
                        .on_click(move |cx| {
                            let next = if *cx.read(mode)? == Mode::Login {
                                default_mode
                            } else {
                                Mode::Login
                            };
                            cx.set(self.error, None)?;
                            cx.set(mode, next)
                        }),
                )
            })
    }
}
