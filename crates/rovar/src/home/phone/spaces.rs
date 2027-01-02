use super::{sheet, sheet_option};
use crate::{
    app::App,
    home::refresh_button,
    ui::{icon, icons, row},
};
use rovar_i18n::t;
use solor::{Context, Div, SharedString, Signal, Styled, component, div, px, text};

pub(super) fn trigger(app: App, cx: &mut Context<'_>, compact: bool) -> Div {
    let c = app.colors;
    let mark = row()
        .h(px(44.))
        .min_w(px(0.))
        .gap(px(9.))
        .when(compact, |r| r.justify_center())
        .child(icon(icons::MARK, 28.).preserve_colors());
    if crate::LOCAL_WEB {
        return mark.when(!compact, |r| {
            r.flex_1()
                .child(text("Rovar").font_weight(650).text_size(px(18.)))
        });
    }
    let open = cx.signal(false);
    row()
        .min_w(px(0.))
        .when(!compact, |r| r.flex_1())
        .when(compact, |r| r.justify_center())
        .child(
            mark.label(t("space-switch"))
                .cursor_pointer()
                .when(!compact, |r| {
                    r.child(
                        text(app.state.map(|s| SharedString::from(s.source_label())))
                            .text_size(px(16.))
                            .font_weight(600)
                            .min_w(px(0.))
                            .truncate(),
                    )
                })
                .child(icon(icons::CHEVRON_DOWN, 16.).text_color(c.muted))
                .on_click(move |cx| cx.set(open, true)),
        )
        .child(sheet(app, open).content(move |cx| options(app, cx, open)))
}

fn options(app: App, cx: &mut Context<'_>, open: Signal<bool>) -> Div {
    let c = app.colors;
    let current = cx
        .read(app.state)
        .expect("current workspace")
        .source
        .clone();
    let select = move |source, cx: &mut Context<'_>| {
        cx.set(open, false)?;
        cx.focus(app.focus)?;
        app.select_source(cx, source)
    };
    let list = div()
        .items_stretch()
        .gap(px(3.))
        .flex_shrink(0.)
        .when(!cfg!(target_family = "wasm"), |d| {
            d.child(
                sheet_option(app, icons::SMARTPHONE, t("server-local"), current.is_none())
                    .on_click(move |cx| select(None, cx)),
            )
        })
        .keyed_children(app.server_rows.workspaces, move |item| {
            component(move |cx| {
                let workspace = cx.read(item).expect("workspace").clone();
                let active = cx.read(app.state).expect("source").source_id() == Some(&workspace.id);
                let glyph = if workspace.team {
                    icons::USERS
                } else {
                    icons::HOUSE
                };
                let label = if cfg!(target_family = "wasm") {
                    workspace.label.clone()
                } else {
                    format!(
                        "{} · {} · {}",
                        workspace.label, workspace.user, workspace.server
                    )
                };
                sheet_option(app, glyph, label, active)
                    .on_click(move |cx| select(Some(workspace.clone()), cx))
            })
        })
        .child(div().flex_shrink(0.).h(px(1.)).my(px(6.)).bg(c.border))
        .when_some(current, |d, source| {
            d.child(
                sheet_option(app, icons::USER, t("account-settings"), false).on_click(move |cx| {
                    cx.set(open, false)?;
                    app.open_servers(cx, crate::servers::Destination::Account(source.id.clone()))
                }),
            )
            .child(
                sheet_option(app, icons::SETTINGS, t("space-manage"), false).on_click(move |cx| {
                    cx.set(open, false)?;
                    cx.focus(app.focus)?;
                    cx.set(app.spaces_dialog, true)
                }),
            )
        })
        .child(
            sheet_option(app, icons::SERVER, t(crate::ui::server_action()), false).on_click(
                move |cx| {
                    cx.set(open, false)?;
                    app.servers(cx)
                },
            ),
        );
    div()
        .items_stretch()
        .flex_shrink(0.)
        .gap(px(8.))
        .child(
            row()
                .px(px(12.))
                .h(px(40.))
                .justify_between()
                .child(text(t("space-switch")).font_weight(650).text_size(px(18.)))
                .child(refresh_button(app, cx)),
        )
        .child(list)
}
