use super::{Action, Scope, Spaces};
use crate::ui::{self, center, icon, row, show};
use rovar_api::Member;
use rovar_i18n::{count, t};
use solor::{Context, Div, SharedString, Styled, component, div, px, text};

impl Spaces {
    fn avatar(self, label: &str, size: f32) -> Div {
        let c = self.app.colors;
        let initial = label
            .chars()
            .next()
            .unwrap_or('•')
            .to_uppercase()
            .to_string();
        center()
            .size(px(size))
            .rounded(px(size * 0.28))
            .text_color(c.accent)
            .bg(c.selected)
            .font_weight(600)
            .text_size(px(size * 0.42))
            .child(text(initial))
    }

    fn list(self) -> Div {
        let c = self.app.colors;
        div()
            .items_stretch()
            .max_h(px(200.))
            .overflow_y_scroll()
            .bg(c.surface)
            .border(px(1.))
            .border_color(c.border)
            .rounded(px(12.))
    }

    pub(super) fn personal(self, cx: &mut Context<'_>) -> Div {
        let c = self.app.colors;
        let empty = cx
            .derived(move |r| Ok(self.teams.read_items(r)?.is_empty()))
            .expect("your teams");
        div()
            .items_stretch()
            .gap(px(16.))
            .child(text(t("space-personal-note")).text_color(c.muted))
            .child(
                text(t("space-no-teams"))
                    .text_color(c.muted)
                    .display(empty.map(|v| show(*v))),
            )
            .child(
                self.list()
                    .display(empty.map(|v| show(!*v)))
                    .keyed_children(self.teams, move |team| {
                        component(move |cx| {
                            let space = cx.read(team).expect("team");
                            let label = space.label.clone();
                            let id = space.id.clone();
                            let hover = cx.signal(false);
                            row()
                                .h(px(60.))
                                .rounded(px(11.))
                                .px(px(14.))
                                .gap(px(12.))
                                .flex_shrink(0.)
                                .cursor_pointer()
                                .bg(hover.map(move |v| if *v { c.hover } else { c.surface }))
                                .on_hover(move |over, cx| cx.set(hover, over))
                                .child(self.avatar(&label, 32.))
                                .child(
                                    div()
                                        .min_w(px(0.))
                                        .flex_1()
                                        .child(text(label).truncate().font_weight(500)),
                                )
                                .child(icon(ui::icons::ARROW_RIGHT, 16.).text_color(c.muted))
                                .on_click(move |cx| self.request(cx, Action::Load, Some(&id)))
                        })
                    }),
            )
    }

    pub(super) fn team(self, cx: &mut Context<'_>, scope: Scope) -> Div {
        let c = self.app.colors;
        let total = cx
            .derived(move |r| {
                Ok(SharedString::from(count(
                    "space-member-count",
                    self.members.read_items(r)?.len(),
                )))
            })
            .expect("member count");
        let owner = scope.owner;
        let name = scope.space.label;
        div()
            .items_stretch()
            .gap(px(16.))
            .child(
                row().gap(px(12.)).child(self.avatar(&name, 44.)).child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .gap(px(4.))
                        .child(text(name).text_size(px(17.)).font_weight(600).truncate())
                        .child(text(total).text_size(px(12.)).text_color(c.muted)),
                ),
            )
            .child(self.list().keyed_children(self.members, move |member| {
                let user = scope.user.clone();
                component(move |cx| {
                    self.member(cx.read(member).expect("team member"), &user, owner)
                })
            }))
            .when(owner, |el| el.child(self.invite()))
    }

    fn member(self, member: &Member, user: &str, owner: bool) -> Div {
        let c = self.app.colors;
        let is_owner = member.role == "owner";
        let is_self = member.user_id == user;
        row()
            .h(px(60.))
            .px(px(14.))
            .gap(px(12.))
            .flex_shrink(0.)
            .child(self.avatar(&member.username, 32.))
            .child(
                div()
                    .min_w(px(0.))
                    .flex_1()
                    .child(text(member.username.clone()).truncate()),
            )
            .child(
                center()
                    .px(px(8.))
                    .py(px(3.))
                    .rounded(px(5.))
                    .text_size(px(11.))
                    .text_color(c.muted)
                    .bg(c.selected)
                    .child(text(t(if is_owner {
                        "space-owner"
                    } else {
                        "space-member"
                    }))),
            )
            .when(!is_owner && (owner || is_self), |el| {
                let id = member.user_id.clone();
                el.child(
                    ui::dialog_button(if is_self {
                        "space-leave"
                    } else {
                        "space-remove"
                    })
                    .text_color(c.danger)
                    .inert(self.busy)
                    .on_click(move |cx| self.request(cx, Action::Remove(id.clone()), None)),
                )
            })
    }

    fn invite(self) -> Div {
        let c = self.app.colors;
        let request = move |cx: &mut Context<'_>| self.request(cx, Action::Invite, None);
        div()
            .items_stretch()
            .child_match(self.invitation, move |code| {
                Some(if let Some(code) = code {
                    let code = code.clone();
                    div()
                        .gap(px(8.))
                        .items_stretch()
                        .child(
                            row()
                                .h(px(44.))
                                .px(px(12.))
                                .gap(px(10.))
                                .rounded(px(8.))
                                .bg(c.input)
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w(px(0.))
                                        .child(text(code.clone()).truncate()),
                                )
                                .child(component(move |cx| {
                                    let copied = cx.signal(false);
                                    ui::dialog_button_text(copied.map(|copied| {
                                        SharedString::from(t(if *copied {
                                            "space-copied"
                                        } else {
                                            "space-copy"
                                        }))
                                    }))
                                    .min_w(px(76.))
                                    .text_color(c.accent)
                                    .inert(copied)
                                    .on_click(move |cx| {
                                        cx.clipboard().write_text(code.clone())?;
                                        cx.set(copied, true)?;
                                        cx.spawn(move |cx| async move {
                                            solor_io::sleep(std::time::Duration::from_millis(1500))
                                                .await?;
                                            cx.set(copied, false)
                                        });
                                        Ok(())
                                    })
                                })),
                        )
                        .child(
                            row()
                                .justify_between()
                                .text_size(px(12.))
                                .text_color(c.muted)
                                .child(text(t("space-invite-expiry")))
                                .child(
                                    ui::dialog_button("space-invite-replace")
                                        .text_color(c.accent)
                                        .inert(self.busy)
                                        .on_click(request),
                                ),
                        )
                } else {
                    row()
                        .gap(px(12.))
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .gap(px(4.))
                                .child(text(t("space-invite-members")).font_weight(500))
                                .child(
                                    text(t("space-invite-description"))
                                        .text_size(px(12.))
                                        .text_color(c.muted),
                                ),
                        )
                        .child(
                            ui::dialog_button("space-invite-action")
                                .bg(c.accent)
                                .text_color(c.on_accent)
                                .inert(self.busy)
                                .on_click(request),
                        )
                })
            })
    }
}
