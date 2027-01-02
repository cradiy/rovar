use super::{
    Panel, Screen, Server, Workspace,
    session::{Change, Form},
};
use crate::ui::{self, center, icon, icons, row, show};
use rovar_i18n::t;
use solor::{Context, Div, Styled, div, px, text};
use solor_widgets::{Accordion, AccordionItem, ChevronPlacement};

impl Panel {
    pub(super) fn accounts(self, server: Server) -> Div {
        let c = self.app.colors;
        let origin = server.clone();
        div()
            .items_stretch()
            .gap(px(16.))
            .child_match(self.app.server_rows.memberships, move |_| {
                let server = origin.clone();
                Some(solor::component(move |cx| self.account_list(cx, server)))
            })
            .child(
                center()
                    .h(px(38.))
                    .rounded(px(8.))
                    .bg(c.accent)
                    .text_color(c.on_accent)
                    .gap(px(6.))
                    .cursor_pointer()
                    .child(icon(icons::PLUS, 15.))
                    .child(text(t("server-add-account")))
                    .on_click(move |cx| self.submit(cx, Change::Check(server.clone()))),
            )
    }

    fn account_list(self, cx: &mut Context<'_>, server: Server) -> Div {
        let app = self.app;
        let c = app.colors;
        let registry = cx
            .read(app.state)
            .expect("workspace")
            .library
            .servers
            .clone();
        let engine = registry.read();
        let accounts = engine.accounts(&server.address);
        if accounts.is_empty() {
            div()
                .items_center()
                .py(px(18.))
                .gap(px(8.))
                .child(icon(icons::SERVER, 25.).text_color(c.accent))
                .child(text(t("server-no-accounts")).font_weight(500))
                .child(
                    text(t("server-account-hint"))
                        .text_color(c.muted)
                        .text_size(px(12.)),
                )
        } else {
            let expanded = cx
                .read(self.expanded_account)
                .expect("expanded account")
                .clone()
                .filter(|id| {
                    accounts
                        .iter()
                        .any(|a| a.id == id.as_str() && a.authenticated)
                });
            let items = accounts.into_iter().map(|account| {
                let mut spaces = div()
                    .items_stretch()
                    .gap(px(2.))
                    .text_color(c.text)
                    .text_size(px(13.));
                for connection in engine.connections().iter().filter(|c| {
                    c.authenticated
                        && c.url == server.address
                        && c.identity.server_id == account.identity.server_id
                        && c.identity.user_id == account.identity.user_id
                }) {
                    let space = Workspace::new(connection, &server.name);
                    spaces = spaces.child(self.workspace_row(cx, space));
                }
                let id = account.id;
                let item = AccordionItem::new(id.clone(), account.identity.username, spaces)
                    .icon(icons::USER)
                    .subtitle(t(if account.authenticated {
                        "server-workspaces"
                    } else {
                        "server-sign-in"
                    }));
                if !account.authenticated {
                    return item.extra(icon(icons::CHEVRON_RIGHT, 16.).text_color(c.muted));
                }
                let current = id.clone();
                let open = self
                    .expanded_account
                    .map(move |active| active.as_deref() == Some(current.as_str()));
                let settings = Screen::Account(server.clone(), id.clone());
                let sign_out = Screen::SignOut(server.clone(), id);
                item.extra(
                    row()
                        .gap(px(8.))
                        .text_color(c.muted)
                        .child(
                            icon(icons::CHEVRON_RIGHT, 16.).display(open.clone().map(|v| show(!v))),
                        )
                        .child(icon(icons::CHEVRON_DOWN, 16.).display(open.map(show)))
                        .child(ui::hint(
                            t("account-settings"),
                            ui::button(cx, c, icons::SETTINGS, 16.)
                                .text_color(c.muted)
                                .on_click(move |cx| self.show(cx, settings.clone())),
                        ))
                        .child(
                            ui::dialog_button("server-sign-out")
                                .text_color(c.muted)
                                .on_click(move |cx| self.show(cx, sign_out.clone())),
                        ),
                )
            });
            let selected = server.clone();
            let list = Accordion::new(items)
                .accessible_label(t("server-accounts"))
                .default_expanded(expanded)
                .chevron_placement(ChevronPlacement::None)
                .on_change(move |open, cx| {
                    let current = open.first().cloned();
                    if let Some(id) = &current
                        && cx
                            .read(app.state)?
                            .library
                            .servers
                            .read()
                            .connection(id.as_str())
                            .is_some_and(|a| !a.authenticated)
                    {
                        return self.show(
                            cx,
                            Screen::Login(Form::resume(selected.clone(), id.to_string())),
                        );
                    }
                    cx.set(self.expanded_account, current)
                })
                .style_with(move |style| {
                    style.gap = px(8.);
                    style.border_width = px(0.);
                    style.bg = solor::rgba(0).into();
                })
                .item_style_with(move |s, state| {
                    s.item_radius = px(11.);
                    s.item_bg = c.input.into();
                    s.item_border_width = px(0.);
                    s.item_divider_width = px(0.);
                    s.trigger_height = px(60.);
                    s.trigger_padding_x = px(14.);
                    s.trigger_radius = px(11.);
                    s.trigger_bg = if state.hovered { c.hover } else { c.input }.into();
                    s.title_fg = c.text;
                    s.title_font_size = px(13.);
                    s.title_font_weight = 600;
                    s.icon_fg = c.accent;
                    s.icon_size = px(18.);
                    s.content_bg = solor::rgba(0).into();
                    s.content_fg = c.accent;
                    s.content_font_size = px(12.);
                    s.content_padding_x = px(8.);
                    s.content_padding_y = px(8.);
                });
            div()
                .items_stretch()
                .max_h(px(280.))
                .overflow_y_scroll()
                .child(list)
        }
    }

    fn workspace_row(self, cx: &mut Context<'_>, space: Workspace) -> Div {
        let app = self.app;
        let c = app.colors;
        let hover = cx.signal(false);
        let selected = cx.read(app.state).expect("workspace").source_id() == Some(&space.id);
        row()
            .h(px(36.))
            .px(px(9.))
            .gap(px(10.))
            .rounded(px(7.))
            .cursor_pointer()
            .bg(hover.map(move |over| if *over { c.hover } else { c.input }))
            .on_hover(move |value, cx| cx.set(hover, value))
            .child(
                icon(
                    if space.team {
                        icons::USERS
                    } else {
                        icons::HOUSE
                    },
                    16.,
                )
                .text_color(c.muted),
            )
            .child(
                div()
                    .min_w(px(0.))
                    .flex_1()
                    .child(text(space.label.clone()).truncate()),
            )
            .when(selected, |el| {
                el.child(icon(icons::CHECK, 14.).text_color(c.accent))
            })
            .on_click(move |cx| app.select_source(cx, Some(space.clone())))
    }
}
