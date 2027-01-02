use super::{App, action, center, footer, icon, row, t, ui};
use crate::app::Studio;
use anyhow::Result;
use rovar_client::release::{self, Release};
use rovar_i18n::message;
use solor::{Context, Div, SharedString, Signal, Styled, component, div, px, text};
use solor_widgets::Dialog;

#[derive(PartialEq)]
enum Status {
    Idle,
    Checking,
    Current,
    Available(Release),
    Failed,
}

impl Status {
    fn label(&self) -> SharedString {
        match self {
            Self::Idle => t("updates-hint").into(),
            Self::Checking => t("updates-checking").into(),
            Self::Current => t("updates-current").into(),
            Self::Failed => t("updates-failed").into(),
            Self::Available(release) => {
                message("updates-available", &[("version", release.version.clone())]).into()
            }
        }
    }
}

#[derive(Clone, Copy)]
pub struct Updates {
    pub open: Signal<bool>,
    status: Signal<Status>,
}

impl Updates {
    pub fn start(cx: &mut Context<'_>, state: Signal<Studio>, initial: bool) -> Self {
        let updates = Self {
            open: cx.signal(false),
            status: cx.signal(Status::Idle),
        };
        if initial {
            cx.set(updates.status, Status::Checking)
                .expect("update status");
            updates.check(cx, state, false);
        }
        updates
    }

    fn check(self, cx: &mut Context<'_>, state: Signal<Studio>, manual: bool) {
        cx.spawn(move |cx| async move {
            let status = match solor_io::run_blocking(release::check)
                .await
                .unwrap_or_else(|e| Err(e.into()))
            {
                Ok(Some(release)) => Status::Available(release),
                Ok(None) => Status::Current,
                Err(error) => {
                    log::warn!("Could not check for Rovar updates: {error:#}");
                    Status::Failed
                }
            };
            let show = match &status {
                Status::Available(r) => {
                    manual
                        || cx.read(state, |s| {
                            s.library.config.borrow()["ignored_update_version"].as_str()
                                != Some(&r.version)
                        })?
                }
                _ => false,
            };
            cx.set(self.status, status)?;
            cx.set(self.open, show)
        })
        .detach();
    }

    fn download(self, app: App, cx: &mut Context<'_>) -> Result<()> {
        let Status::Available(release) = cx.read(self.status)? else {
            return Ok(());
        };
        let url = release.url.clone();
        cx.set(self.open, false)?;
        cx.focus(app.focus)?;
        cx.spawn(move |cx| async move {
            if let Err(error) = solor_platform::open_url(&url).await {
                cx.set(app.error, format!("{error:#}"))?;
            }
            Ok(())
        })
        .detach();
        Ok(())
    }

    pub fn panel(self, app: App) -> Div {
        let c = app.colors;
        let check = component(move |cx| {
            action(cx, c, false)
                .when(app.home.mobile(), |b| b.h(px(46.)))
                .when(app.home.is_phone(), |b| {
                    b.rounded(px(23.)).bg(c.selected).text_color(c.on_selected)
                })
                .disabled(self.status.map(|s| *s == Status::Checking))
                .child(text(t("updates-check")))
                .on_click(move |cx| {
                    if *cx.read(self.status)? != Status::Checking {
                        cx.set(self.status, Status::Checking)?;
                        self.check(cx, app.state, true);
                    }
                    Ok(())
                })
        });
        div()
            .mt(px(17.))
            .items_stretch()
            .gap(px(14.))
            .child(
                footer(c)
                    .when(app.home.is_phone(), |f| {
                        f.flex_col().items_stretch().pt(px(14.))
                    })
                    .child(
                        div()
                            .gap(px(6.))
                            .when(!app.home.is_phone(), |d| d.flex_1())
                            .min_w(px(0.))
                            .child(text(t("updates-title")))
                            .child(
                                text(self.status.map(Status::label))
                                    .text_size(px(12.))
                                    .text_color(c.muted),
                            ),
                    )
                    .child(check),
            )
            .child(
                row()
                    .display(
                        self.status
                            .map(|s| ui::show(matches!(s, Status::Available(_)))),
                    )
                    .child(
                        center()
                            .child(text(t("updates-download")))
                            .text_size(px(12.))
                            .text_color(c.accent)
                            .cursor_pointer()
                            .on_click(move |cx| self.download(app, cx)),
                    ),
            )
    }

    pub fn dialog(self, app: App) -> Dialog {
        let c = app.colors;
        ui::dialog(app, self.open, 460.)
            .body(move || {
                div()
                    .gap(px(20.))
                    .text_color(c.text)
                    .child(
                        center()
                            .size(px(44.))
                            .rounded(px(12.))
                            .bg(c.selected)
                            .child(icon(ui::icons::DOWNLOAD, 22.).text_color(c.accent)),
                    )
                    .child(
                        text(self.status.map(Status::label))
                            .text_size(px(20.))
                            .font_weight(600),
                    )
                    .child(
                        text(message(
                            "updates-dialog-hint",
                            &[("version", env!("CARGO_PKG_VERSION").into())],
                        ))
                        .text_color(c.muted)
                        .text_size(px(13.)),
                    )
            })
            .footer(move || {
                component(move |cx| {
                    row()
                        .gap(px(8.))
                        .flex_wrap()
                        .text_size(px(12.))
                        .child(
                            action(cx, c, false)
                                .child(text(t("updates-later")))
                                .on_click(move |cx| {
                                    cx.set(self.open, false)?;
                                    cx.focus(app.focus)
                                }),
                        )
                        .child(
                            action(cx, c, false)
                                .child(text(t("updates-ignore")))
                                .on_click(move |cx| {
                                    if let Status::Available(r) = cx.read(self.status)? {
                                        let version = r.version.clone();
                                        cx.update_in_place(app.state, |s| {
                                            s.set_preference("ignored_update_version", &version)
                                        })?;
                                    }
                                    cx.set(self.open, false)?;
                                    cx.focus(app.focus)
                                }),
                        )
                        .child(
                            action(cx, c, true)
                                .child(text(t("updates-download")))
                                .on_click(move |cx| self.download(app, cx)),
                        )
                })
            })
    }
}
