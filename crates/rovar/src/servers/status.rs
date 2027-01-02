use crate::{
    app::{App, Studio},
    ui::{self, Menu, Palette, alpha, center, icon, icons, menu_button, row, show},
};
use rovar_i18n::t;
use solor::{Context, Div, Rgba, Styled, component, div, px, text};

#[derive(Clone, Copy, PartialEq)]
enum Stage {
    Offline,
    Removed,
    Deleted,
    Conflict,
    Failed,
    Syncing,
    Pending,
    Synced,
}

#[derive(Clone, Copy, PartialEq)]
pub struct Status {
    tab: uuid::Uuid,
    stage: Stage,
    retry: bool,
}

impl Status {
    pub fn read(studio: &Studio) -> Option<Self> {
        let tab = studio.tab()?;
        tab.editor()?;
        let remote = studio.library.servers.read();
        let link = remote.link(&tab.file.path)?;
        let account = remote.connection(&link.connection)?;
        let reloading = tab.reloading || tab.pending_reload();
        let busy = remote.connection_busy(&link.connection) || tab.saving || reloading;
        let pending = link.dirty || remote.download_pending(link);
        let stage = if remote.team_access_removed(account) {
            Stage::Removed
        } else if !account.authenticated {
            Stage::Offline
        } else if link.object.deleted {
            Stage::Deleted
        } else if link.conflict {
            Stage::Conflict
        } else if link.error.is_some() || remote.download_failed(link) || tab.error.is_some() {
            Stage::Failed
        } else if tab.saving || reloading || (pending && busy) {
            Stage::Syncing
        } else if pending || tab.dirty() {
            Stage::Pending
        } else {
            Stage::Synced
        };
        Some(Self {
            tab: tab.token,
            stage,
            retry: !busy && matches!(stage, Stage::Failed | Stage::Pending),
        })
    }
}

impl Stage {
    fn label(self) -> &'static str {
        t(match self {
            Self::Offline => "server-session-expired",
            Self::Removed => "server-team-removed",
            Self::Deleted => "server-document-deleted",
            Self::Conflict => "server-conflict-title",
            Self::Failed => "server-sync-paused",
            Self::Syncing => "server-syncing",
            Self::Pending => "server-pending",
            Self::Synced => "server-synced",
        })
    }

    fn mark(self) -> solor::EmbeddedSvg {
        match self {
            Self::Offline => icons::LOG_OUT,
            Self::Removed | Self::Deleted | Self::Conflict | Self::Failed => icons::CIRCLE_ALERT,
            Self::Syncing => icons::REFRESH_CW,
            Self::Pending => icons::CLOCK,
            Self::Synced => icons::CHECK,
        }
    }

    fn color(self, c: Palette) -> Rgba {
        match self {
            Self::Synced => c.success,
            Self::Syncing => c.accent,
            _ => c.warning,
        }
    }
}

pub fn badge(app: App, cx: &mut Context<'_>) -> Div {
    let c = app.colors;
    let hover = cx.signal(false);
    menu_button(
        app,
        Menu::Sync,
        center()
            .display(app.server_status.map(|v| show(v.is_some())))
            .size(px(32.))
            .mr(px(4.))
            .rounded(px(10.))
            .border(px(1.))
            .bg(hover.map(move |over| if *over { c.hover } else { c.surface }))
            .border_color(hover.map(move |over| alpha(c.accent, if *over { 136 } else { 64 })))
            .on_hover(move |v, cx| cx.set(hover, v))
            .child(icon(icons::CLOUD, 19.).text_color(c.accent))
            .child(
                center()
                    .absolute()
                    .bottom(px(3.))
                    .right(px(3.))
                    .size(px(12.))
                    .rounded(px(6.))
                    .bg(c.surface)
                    .child_when_some(app.server_status, move |status| {
                        icon(status.stage.mark(), 9.).text_color(status.stage.color(c))
                    }),
            ),
    )
}

pub fn details(app: App, popup: Div) -> Div {
    popup
        .w(px(284.))
        .p(px(0.))
        .child_match(app.server_status, move |v| {
            let status = (*v)?;
            Some(component(move |cx| panel(app, status, cx)))
        })
}

fn panel(app: App, status: Status, cx: &mut Context<'_>) -> Div {
    let c = app.colors;
    let stage = status.stage;
    let registry = cx
        .read(app.state)
        .expect("workspace")
        .library
        .servers
        .clone();
    let remote = registry.read();
    let Some((tab, account)) = cx
        .read(app.state)
        .ok()
        .and_then(|s| s.tab())
        .filter(|tab| tab.token == status.tab)
        .and_then(|tab| {
            Some((
                tab,
                remote.connection(&remote.link(&tab.file.path)?.connection)?,
            ))
        })
    else {
        return div();
    };
    let id = account.id.clone();
    let path = tab.file.path.clone();
    let mut body = div()
        .p(px(16.))
        .gap(px(16.))
        .items_stretch()
        .child(
            row()
                .gap(px(10.))
                .child(
                    center()
                        .size(px(32.))
                        .bg(c.selected)
                        .rounded(px(9.))
                        .child(icon(icons::SERVER, 17.).text_color(c.accent)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .gap(px(3.))
                        .child(
                            text(remote.server_name(&account.url).to_owned())
                                .font_weight(600)
                                .text_size(px(14.))
                                .truncate(),
                        )
                        .child(
                            text(format!(
                                "{} · {}",
                                account.identity.username,
                                account.space_label()
                            ))
                            .text_color(c.muted)
                            .text_size(px(11.))
                            .truncate(),
                        ),
                ),
        )
        .child(
            row()
                .gap(px(8.))
                .items_start()
                .child(
                    icon(stage.mark(), 14.)
                        .mt(px(2.))
                        .text_color(stage.color(c)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .gap(px(5.))
                        .child(
                            text(stage.label())
                                .line_height(px(18.))
                                .text_color(stage.color(c)),
                        )
                        .when(matches!(stage, Stage::Conflict | Stage::Failed), |v| {
                            v.child(
                                text(t("server-local-copy"))
                                    .text_color(c.muted)
                                    .text_size(px(11.)),
                            )
                        }),
                ),
        );
    let label = match stage {
        Stage::Offline => "server-reconnect",
        Stage::Removed | Stage::Deleted => "export-document",
        Stage::Conflict => "compare-versions",
        _ if status.retry => "server-retry-now",
        _ => return body,
    };
    let hover = cx.signal(false);
    body = body.child(
        ui::dialog_button(label)
            .bg(hover.map(move |v| if *v { c.hover } else { c.input }))
            .on_hover(move |v, cx| cx.set(hover, v))
            .on_click(move |cx| {
                cx.set(app.menu, None)?;
                if cx
                    .read(app.state)?
                    .tab()
                    .is_none_or(|tab| tab.token != status.tab)
                {
                    return Ok(());
                }
                match stage {
                    Stage::Removed | Stage::Deleted => app.export(cx),
                    Stage::Offline => {
                        app.open_servers(cx, super::Destination::Reconnect(id.clone()))
                    }
                    Stage::Conflict => app.compare(cx, &path),
                    _ => {
                        app.save(cx)?;
                        cx.read(app.state)?.library.servers.update(|r, cx| {
                            r.retry(cx);
                            r.sync(cx);
                        });
                        Ok(())
                    }
                }
            }),
    );
    body
}
