use super::{Panel, Screen, tabs};
use crate::ui::{self, center, icon, icons, row, show};
use anyhow::Result;
use rovar_api::{AccountSession, ChangePassword};
use rovar_client::{UserMessage, account::AccountAction};
use rovar_i18n::t;
use solor::{
    Context, Div, SharedString, Signal, SignalVec, Styled, component, div, keyboard::FocusHandle,
    px, text, text::TextInputState,
};

#[derive(Clone, Copy)]
struct Settings {
    panel: Panel,
    passwords: [Signal<TextInputState>; 3],
    sessions: SignalVec<AccountSession>,
    others: Signal<bool>,
    notice: Signal<Option<&'static str>>,
}

impl Panel {
    pub(super) fn settings(self, cx: &mut Context<'_>, id: &str) -> Div {
        let c = self.app.colors;
        let username = cx
            .read(self.app.state)
            .expect("workspace")
            .library
            .servers
            .read()
            .connection(id)
            .map(|c| c.identity.username.clone())
            .unwrap_or_default();
        let settings = Settings {
            panel: self,
            passwords: std::array::from_fn(|_| cx.signal(TextInputState::new(""))),
            sessions: cx.signal_vec([]),
            others: cx.signal(false),
            notice: cx.signal(None),
        };
        let sessions = cx.signal(false);
        settings.run(cx, AccountAction::Load).expect("load account");
        div()
            .items_stretch()
            .gap(px(16.))
            .child(
                row()
                    .gap(px(10.))
                    .child(icon(icons::USER, 18.).text_color(c.accent))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .child(text(username).truncate()),
                    ),
            )
            .child(tabs(
                cx,
                self.app,
                sessions,
                [
                    (false, "account-change-password"),
                    (true, "account-sessions"),
                ],
                move |tab, cx| {
                    cx.set(self.error, None)?;
                    cx.set(settings.notice, None)?;
                    cx.set(sessions, tab)
                },
            ))
            .child(
                text(
                    settings
                        .notice
                        .map(|message| SharedString::from(message.map(t).unwrap_or_default())),
                )
                .display(settings.notice.map(|message| show(message.is_some())))
                .text_color(c.success)
                .text_size(px(12.))
                .line_height(px(18.)),
            )
            .child_match(sessions, move |&list| {
                Some(if list {
                    settings.sessions()
                } else {
                    settings.password()
                })
            })
    }
}

impl Settings {
    fn run(self, cx: &mut Context<'_>, action: AccountAction) -> Result<()> {
        let panel = self.panel;
        if *cx.read(panel.busy)? {
            return Ok(());
        }
        let Screen::Account(_, id) = cx.read(panel.screen)? else {
            return Ok(());
        };
        let registry = cx.read(panel.app.state)?.library.servers.clone();
        let Some(account) = registry.signed_in(id) else {
            return cx.set(
                panel.error,
                Some(UserMessage::Key("server-session-expired")),
            );
        };
        cx.set(self.notice, None)?;
        cx.set(panel.error, None)?;
        cx.set(panel.busy, true)?;
        cx.spawn(move |cx| async move {
            let (message, rows) = account.client().account(action).await;
            let result = registry.update(|r, cx| r.session_result(&account, rows, cx));
            cx.set(panel.busy, false)?;
            if message.is_some() {
                cx.set(self.notice, message)?;
                for input in self.passwords {
                    cx.update_in_place(input, |v| *v = TextInputState::new(""))?;
                }
            }
            match result {
                Ok(rows) => {
                    cx.set(self.others, rows.iter().any(|s| !s.current))?;
                    let n = cx.items(self.sessions, |items| items.len())?;
                    cx.splice(self.sessions, 0..n, rows)
                }
                Err(error) => cx.set(panel.error, Some(UserMessage::from_error(&error))),
            }
        })
        .detach();
        Ok(())
    }

    fn password(self) -> Div {
        let panel = self.panel;
        let c = panel.app.colors;
        let focus = self.passwords.map(|_| FocusHandle::new());
        let save = move |cx: &mut Context<'_>| {
            let [old, new, confirm] = self.passwords;
            let current_password = cx.read(old)?.text().to_owned();
            let new_password = cx.read(new)?.text().to_owned();
            cx.set(self.notice, None)?;
            if current_password.is_empty() {
                return cx.focus(focus[0]);
            }
            if new_password.chars().count() < 6 {
                cx.set(panel.error, Some(UserMessage::Key("server-password-short")))?;
                return cx.focus(focus[1]);
            }
            if new_password != cx.read(confirm)?.text() {
                cx.set(
                    panel.error,
                    Some(UserMessage::Key("account-password-mismatch")),
                )?;
                return cx.focus(focus[2]);
            }
            self.run(
                cx,
                AccountAction::Password(ChangePassword {
                    current_password,
                    new_password,
                }),
            )
        };
        let labels = [
            "account-current-password",
            "account-new-password",
            "account-confirm-password",
        ];
        div()
            .items_stretch()
            .gap(px(14.))
            .children(labels.into_iter().zip(self.passwords).zip(focus).map(
                |((label, field), focus)| {
                    let input = panel
                        .password(field)
                        .focus_handle(focus)
                        .placeholder(t(label))
                        .on_submit(move |_, cx| save(cx));
                    panel.field(label, input)
                },
            ))
            .child(
                text(t("account-password-hint"))
                    .text_color(c.muted)
                    .text_size(px(12.))
                    .line_height(px(18.)),
            )
            .child(
                ui::dialog_button("account-change-password")
                    .h(px(38.))
                    .bg(c.accent)
                    .text_color(c.on_accent)
                    .inert(panel.busy)
                    .on_click(save),
            )
    }

    fn sessions(self) -> Div {
        let c = self.panel.app.colors;
        div()
            .items_stretch()
            .gap(px(12.))
            .child(
                row()
                    .justify_between()
                    .child(text(t("account-sessions")).font_weight(500))
                    .child(
                        ui::dialog_button("server-refresh")
                            .text_color(c.accent)
                            .inert(self.panel.busy)
                            .on_click(move |cx| self.run(cx, AccountAction::Load)),
                    ),
            )
            .child(
                div()
                    .items_stretch()
                    .gap(px(6.))
                    .max_h(px(266.))
                    .overflow_y_scroll()
                    .keyed_children(self.sessions, move |item| {
                        component(move |cx| self.session(cx.read(item).expect("device")))
                    }),
            )
            .child(
                ui::dialog_button("account-revoke-others")
                    .text_color(c.accent)
                    .display(self.others.map(|yes| show(*yes)))
                    .inert(self.panel.busy)
                    .on_click(move |cx| self.run(cx, AccountAction::Revoke(None))),
            )
    }

    fn session(self, session: &AccountSession) -> Div {
        let c = self.panel.app.colors;
        let device = &session.device;
        let glyph = match device.system.as_str() {
            "Android" | "iOS" | "iPadOS" => icons::SMARTPHONE,
            _ => icons::MONITOR,
        };
        let name = if device.name.is_empty() {
            t("account-device-unknown").to_owned()
        } else {
            device.name.clone()
        };
        let details = [device.system.as_str(), device.client.as_str()]
            .into_iter()
            .filter(|d| !d.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        let created = jiff::Timestamp::from_second(session.created_at)
            .map(|ts| ts.strftime("%Y-%m-%d %H:%M UTC").to_string())
            .unwrap_or_default();
        let id = session.id.clone();
        row()
            .flex_shrink(0.)
            .p(px(10.))
            .gap(px(10.))
            .bg(c.input)
            .rounded(px(9.))
            .child(
                center()
                    .size(px(30.))
                    .text_color(c.accent)
                    .child(icon(glyph, 18.)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .gap(px(4.))
                    .child(text(name).font_weight(500).truncate())
                    .when(!details.is_empty(), |el| {
                        el.child(
                            text(details)
                                .text_size(px(11.))
                                .text_color(c.muted)
                                .truncate(),
                        )
                    })
                    .child(text(created).text_size(px(11.)).text_color(c.muted)),
            )
            .child(if session.current {
                center()
                    .px(px(10.))
                    .text_size(px(12.))
                    .text_color(c.success)
                    .child(text(t("account-current-session")))
            } else {
                ui::dialog_button("server-sign-out")
                    .text_color(c.muted)
                    .inert(self.panel.busy)
                    .on_click(move |cx| self.run(cx, AccountAction::Revoke(Some(id.clone()))))
            })
    }
}
