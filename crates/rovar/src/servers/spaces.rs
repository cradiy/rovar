mod overview;

use super::{Connection, Registry, Workspace, tabs};
use crate::{
    app::App,
    ui::{self, row, show},
};
use anyhow::Result;
use rovar_api::Member;
use rovar_client::account::SpaceAction as Action;
use rovar_i18n::t;
use solor::{
    Context, Div, SharedString, Signal, SignalVec, Styled, component, div, px, text,
    text::TextInputState,
};

#[derive(Clone, Copy, PartialEq)]
enum View {
    Overview,
    Create,
    Join,
}

#[derive(Clone, PartialEq)]
struct Scope {
    space: Workspace,
    user: String,
    owner: bool,
    create: bool,
}

impl Scope {
    fn new(registry: &Registry, account: &Connection) -> Self {
        Self {
            space: Workspace::new(account, registry.read().server_name(&account.url)),
            user: account.identity.user_id.clone(),
            owner: account.space.role == "owner",
            create: account.identity.registration.teams,
        }
    }
}

#[derive(Clone, Copy)]
struct Spaces {
    app: App,
    scope: Signal<Scope>,
    view: Signal<View>,
    draft: Signal<TextInputState>,
    members: SignalVec<Member>,
    teams: SignalVec<Workspace>,
    invitation: Signal<Option<String>>,
    busy: Signal<bool>,
    error: Signal<String>,
}

pub fn dialog(app: App) -> solor::AnyElement {
    super::form_dialog(
        app,
        app.spaces_dialog,
        "space-manage",
        560.,
        move || {
            component(move |cx| {
                let s = cx.read(app.state).expect("workspace");
                let registry = &s.library.servers;
                let Some(account) = s.source_id().and_then(|id| registry.signed_in(id)) else {
                    return div()
                        .child(text(t("server-session-expired")).text_color(app.colors.danger));
                };
                let scope = Scope::new(registry, &account);
                let panel = Spaces {
                    app,
                    scope: cx.signal(scope),
                    view: cx.signal(View::Overview),
                    draft: cx.signal(TextInputState::new("")),
                    members: cx.signal_vec([]),
                    teams: cx.signal_vec([]),
                    invitation: cx.signal(None),
                    busy: cx.signal(false),
                    error: cx.signal(String::new()),
                };
                panel.request(cx, Action::Load, None).expect("load spaces");
                panel.body()
            })
        },
        move |cx| cx.focus(app.focus),
    )
}

impl Spaces {
    fn request(self, cx: &mut Context<'_>, action: Action, target: Option<&str>) -> Result<()> {
        if *cx.read(self.busy)? {
            return Ok(());
        }
        let registry = cx.read(self.app.state)?.library.servers.clone();
        let id = target.unwrap_or(&cx.read(self.scope)?.space.id);
        let Some(account) = registry.signed_in(id) else {
            return cx.set(self.error, t("server-session-expired").into());
        };
        cx.set(self.busy, true)?;
        cx.set(self.error, String::new())?;
        cx.spawn(move |cx| async move {
            let result = account.membership(action).await;
            let result = registry.update(|r, q| r.update_spaces(&account, result, q));
            cx.set(self.busy, false)?;
            let updated = match result {
                Ok(updated) => updated,
                Err(error) => {
                    return cx.set(self.error, rovar_client::HttpError::user_message(&error));
                }
            };
            let account = &updated.connection;
            let scope = Scope::new(&registry, account);
            let switched = cx.read(self.scope, |old| old.space.id != scope.space.id)?;
            if switched {
                cx.set(self.invitation, None)?;
                cx.set(self.view, View::Overview)?;
                cx.update_in_place(self.app.state, |s| {
                    s.select_source(Some(scope.space.clone()))
                })?;
            }
            if updated.invitation.is_some() {
                cx.set(self.invitation, updated.invitation)?;
            }
            let n = cx.items(self.members, |items| items.len())?;
            cx.splice(self.members, 0..n, updated.members)?;
            let n = cx.items(self.teams, |items| items.len())?;
            let engine = registry.read();
            let teams = engine
                .connections()
                .iter()
                .filter(|c| {
                    !scope.space.team
                        && c.authenticated
                        && c.space.kind == "team"
                        && c.url == account.url
                        && c.identity.user_id == account.identity.user_id
                })
                .map(|c| Workspace::new(c, &scope.space.server));
            cx.splice(self.teams, 0..n, teams)?;
            cx.update_in_place(self.draft, |value| *value = TextInputState::new(""))?;
            cx.set(self.scope, scope)
        })
        .detach();
        Ok(())
    }

    fn body(self) -> Div {
        let app = self.app;
        let c = app.colors;
        let close = move |cx: &mut Context<'_>| {
            cx.set(app.spaces_dialog, false)?;
            cx.focus(app.focus)
        };
        div()
            .items_stretch()
            .gap(px(18.))
            .text_color(c.text)
            .text_size(px(13.))
            .child(component(move |cx| {
                row()
                    .justify_between()
                    .child(
                        div()
                            .gap(px(5.))
                            .child(text(t("space-manage")).text_size(px(22.)).font_weight(600))
                            .child(
                                text(
                                    self.scope
                                        .map(|scope| SharedString::from(scope.space.user.clone())),
                                )
                                .text_size(px(12.))
                                .text_color(c.muted),
                            ),
                    )
                    .child(
                        ui::button(cx, c, ui::icons::X, 18.)
                            .text_color(c.muted)
                            .on_click(close),
                    )
            }))
            .child_match(self.scope, move |scope| {
                let scope = scope.clone();
                Some(component(move |cx| self.content(cx, scope)))
            })
            .child(
                text(
                    self.error
                        .map(|message| SharedString::from(message.clone())),
                )
                .text_color(c.danger)
                .line_height(px(18.))
                .display(self.error.map(|e| show(!e.is_empty()))),
            )
            .child(div().h(px(1.)).bg(c.border))
            .child(
                row()
                    .justify_between()
                    .child(
                        text(self.busy.map(|busy| {
                            SharedString::from(t(if *busy {
                                "server-connecting"
                            } else {
                                "space-private-footer"
                            }))
                        }))
                        .text_size(px(12.))
                        .text_color(c.muted),
                    )
                    .child(ui::dialog_button("close").bg(c.input).on_click(close)),
            )
    }

    fn content(self, cx: &mut Context<'_>, scope: Scope) -> Div {
        let team = scope.space.team;
        let choices = [
            (
                View::Overview,
                if team {
                    "space-members"
                } else {
                    "space-your-teams"
                },
            ),
            (View::Create, "space-create-team"),
            (View::Join, "space-join-team"),
        ]
        .into_iter()
        .filter(|(view, _)| *view != View::Create || scope.create);
        let nav = tabs(cx, self.app, self.view, choices, move |view, cx| {
            if view == *cx.read(self.view)? {
                return Ok(());
            }
            cx.set(self.error, String::new())?;
            cx.update_in_place(self.draft, |value| *value = TextInputState::new(""))?;
            cx.set(self.view, view)
        })
        .inert(self.busy);
        div()
            .gap(px(20.))
            .items_stretch()
            .child(nav)
            .child_match(self.view, move |&view| {
                let scope = scope.clone();
                Some(component(move |cx| match view {
                    View::Overview if team => self.team(cx, scope),
                    View::Overview => self.personal(cx),
                    View::Create | View::Join => self.form(view == View::Create),
                }))
            })
    }

    fn form(self, create: bool) -> Div {
        let app = self.app;
        let c = app.colors;
        let (title, hint, label, action) = if create {
            (
                "space-create-title",
                "space-create-description",
                "space-team-name",
                "space-create-team",
            )
        } else {
            (
                "space-join-title",
                "space-join-description",
                "space-invitation",
                "space-join-team",
            )
        };
        let submit = move |cx: &mut Context<'_>| {
            let value = cx.read(self.draft)?.text().trim().to_owned();
            self.request(
                cx,
                if create {
                    Action::Create(value)
                } else {
                    Action::Join(value)
                },
                None,
            )
        };
        div()
            .items_stretch()
            .gap(px(16.))
            .child(
                div()
                    .gap(px(6.))
                    .child(text(t(title)).font_weight(600).text_size(px(17.)))
                    .child(text(t(hint)).text_color(c.muted).line_height(px(18.))),
            )
            .child(super::server_input(
                app,
                ui::text_input(app, self.draft)
                    .placeholder(t(label))
                    .auto_focus(true)
                    .on_submit(move |_, cx| submit(cx)),
            ))
            .child(
                ui::dialog_button(action)
                    .bg(c.accent)
                    .text_color(c.on_accent)
                    .h(px(38.))
                    .inert(self.busy)
                    .on_click(submit),
            )
    }
}
