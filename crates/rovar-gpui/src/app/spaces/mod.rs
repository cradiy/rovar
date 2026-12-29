mod view;
use super::*;
use crate::remote::Connection;
use rovar_client::account::SpaceAction as Action;

#[derive(Clone, Copy, PartialEq)]
enum View {
    Overview,
    Create,
    Join,
}

pub(super) struct Panel {
    view: View,
    connection: Connection,
    name: Entity<TextInput>,
    code: Entity<TextInput>,
    members: Vec<rovar_api::Member>,
    invitation: Option<String>,
    busy: bool,
    error: Option<String>,
    _subscriptions: Vec<Subscription>,
}

impl Studio {
    pub(super) fn open_spaces(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(connection) = self
            .source
            .as_ref()
            .and_then(|id| self.remote.read(cx).connection(id))
            .cloned()
        else {
            return;
        };
        let mut panel = Panel {
            view: View::Overview,
            connection,
            name: cx.new(|cx| TextInput::new(cx).placeholder(t("space-team-name"))),
            code: cx.new(|cx| TextInput::new(cx).placeholder(t("space-invitation"))),
            members: Vec::new(),
            invitation: None,
            busy: false,
            error: None,
            _subscriptions: Vec::new(),
        };
        for (input, create) in [(&panel.name, true), (&panel.code, false)] {
            panel._subscriptions.push(cx.subscribe_in(
                input,
                window,
                move |this, _, event: &InputEvent, window, cx| {
                    if matches!(event, InputEvent::Submit(_))
                        && let Some(panel) = &this.spaces
                    {
                        let action = if create {
                            Action::Create(panel.name.read(cx).value().to_string())
                        } else {
                            Action::Join(panel.code.read(cx).value().to_string())
                        };
                        this.space_action(action, window, cx);
                    }
                },
            ));
        }
        self.spaces = Some(panel);
        self.space_action(Action::Load, window, cx);
    }

    fn space_action(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        let Some(panel) = &mut self.spaces else {
            return;
        };
        if panel.busy {
            return;
        }
        panel.busy = true;
        panel.error = None;
        let connection = panel.connection.clone();
        cx.spawn_in(window, async move |this, cx| {
            let result = connection.membership(action).await;
            let _ = this.update_in(cx, |this, window, cx| {
                let result = this
                    .remote
                    .update(cx, |r, cx| r.update_spaces(&connection, result, cx));
                let Some(panel) = this
                    .spaces
                    .as_mut()
                    .filter(|p| p.connection.id == connection.id)
                else {
                    return;
                };
                panel.busy = false;
                match result {
                    Ok(updated) => {
                        let id = updated.connection.id.clone();
                        if panel.connection.id != id {
                            panel.invitation = None;
                            panel.view = View::Overview;
                        }
                        panel.connection = updated.connection;
                        panel.members = updated.members;
                        if updated.invitation.is_some() {
                            panel.invitation = updated.invitation;
                        }
                        panel.code.update(cx, |input, cx| input.set_value("", cx));
                        panel.name.update(cx, |input, cx| input.set_value("", cx));
                        if this.source.as_ref() != Some(&id) {
                            this.select_source(Some(id), window, cx);
                        }
                    }
                    Err(error) => panel.error = Some(error.to_string()),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}
