use super::{App, action, card, center, footer, icon, icons, row, t, ui};
use crate::storage;
use anyhow::{Context as _, Result};
use rovar_client::skill::{self, Status};
use rovar_i18n::message;
use solor::{Context, Div, SharedString, Signal, Styled, div, px, text};
use solor_io::FileHandle;
use solor_platform::{PickerOptions, pick_directory_for_edit};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

#[derive(Default, PartialEq)]
struct Info {
    status: Status,
    installed_now: bool,
    verified: bool,
    failed: bool,
}

async fn check(directory: &Path, install: bool) -> Result<Status> {
    let path = directory.join("rovar-design/SKILL.md");
    if install {
        storage::location(directory.into())
            .create_dir("rovar-design")
            .await?;
        storage::replace(path.clone(), skill::bundled().as_bytes()).await?;
    }
    match FileHandle::from_path(path).read_limited(256 * 1024).await {
        Ok(bytes) => Ok(Status::from_source(std::str::from_utf8(&bytes)?)),
        Err(error)
            if !install
                && error
                    .downcast_ref::<std::io::Error>()
                    .is_some_and(|e| e.kind() == std::io::ErrorKind::NotFound) =>
        {
            Ok(Status::default())
        }
        Err(error) => Err(error),
    }
}

#[derive(Clone, Copy)]
struct Panel {
    directory: Signal<Option<PathBuf>>,
    busy: Signal<bool>,
    info: Signal<Info>,
}

#[derive(Clone, Copy, PartialEq)]
enum Task {
    Inspect,
    Verify,
    Install,
    Choose,
}

impl Panel {
    fn run(self, app: App, task: Task, cx: &mut Context<'_>) -> Result<()> {
        if *cx.read(self.busy)? {
            return Ok(());
        }
        cx.set(self.busy, true)?;
        cx.spawn(move |cx| async move {
            let result = async {
                if task == Task::Choose {
                    let options = PickerOptions::default().title(t("settings-skill-folder"));
                    let Some(folder) = pick_directory_for_edit(options).await? else {
                        return Ok(None);
                    };
                    let dir = folder
                        .path()
                        .context("A local skills directory is required")?;
                    let value = dir.to_str().context("Invalid skills directory")?;
                    cx.update_in_place(app.state, |s| {
                        s.set_preference("agent_skill_directory", value)
                    })?;
                    cx.set(self.directory, Some(dir.to_owned()))?;
                }
                let Some(dir) = cx.read(self.directory, Clone::clone)? else {
                    return Ok(None);
                };
                check(&dir, task == Task::Install).await.map(Some)
            }
            .await;
            cx.set(self.busy, false)?;
            let info = match result {
                Ok(None) => return Ok(()),
                Ok(Some(status)) => Info {
                    verified: task == Task::Verify && status.current,
                    installed_now: task == Task::Install && status.current,
                    status,
                    failed: false,
                },
                Err(error) => {
                    log::error!("Could not check or install rovar-design: {error:#}");
                    Info {
                        failed: true,
                        ..Default::default()
                    }
                }
            };
            let verified = info.verified;
            cx.set(self.info, info)?;
            if verified {
                solor_io::sleep(Duration::from_secs(2)).await?;
                cx.update_in_place(self.info, |info| info.verified = false)?;
            }
            Ok(())
        });
        Ok(())
    }
}

pub fn panel(app: App, cx: &mut Context<'_>) -> Div {
    let c = app.colors;
    let directory = cx
        .read(app.state)
        .expect("workspace")
        .library
        .config
        .borrow()["agent_skill_directory"]
        .as_str()
        .map(PathBuf::from)
        .or_else(|| std::env::home_dir().map(|p| p.join(".agents/skills")));
    let panel = Panel {
        directory: cx.signal(directory),
        busy: cx.signal(false),
        info: cx.signal(Info::default()),
    };
    panel
        .run(app, Task::Inspect, cx)
        .expect("inspect bundled skill");
    let Panel {
        directory,
        busy,
        info,
    } = panel;
    let label = cx
        .derived(move |r| {
            let state = r.read(info)?;
            Ok(SharedString::from(t(if *r.read(busy)? {
                "settings-skill-working"
            } else if r.read(directory)?.is_none() {
                "settings-skill-no-directory"
            } else if state.failed {
                "settings-skill-error"
            } else if state.status.current {
                "settings-skill-current"
            } else if state.status.installed {
                "settings-skill-outdated"
            } else {
                "settings-skill-missing"
            })))
        })
        .expect("skill status");
    let disabled = cx
        .derived(move |r| Ok(*r.read(busy)? || r.read(info)?.verified))
        .expect("skill action availability");
    let action = action(cx, c, info.map(|i| !i.status.current || i.verified))
        .disabled(disabled)
        .display(directory.map(|d| ui::show(d.is_some())))
        .child_match(
            info.map(|i| (i.status.current, i.verified)),
            move |(current, verified)| {
                current.then(|| {
                    icon(
                        if *verified {
                            icons::CHECK
                        } else {
                            icons::ROTATE_CW
                        },
                        14.,
                    )
                })
            },
        )
        .child(text(info.map(|i| {
            SharedString::from(t(if i.verified {
                "settings-skill-verified"
            } else if i.status.current {
                "settings-skill-check"
            } else if i.status.installed {
                "settings-skill-update"
            } else {
                "settings-skill-install"
            }))
        })))
        .on_click(move |cx| {
            let task = if cx.read(info)?.status.current {
                Task::Verify
            } else {
                Task::Install
            };
            panel.run(app, task, cx)
        });
    let details = div()
        .gap(px(5.))
        .text_size(px(11.))
        .text_color(c.muted)
        .child(text(format!("Rovar {}", env!("CARGO_PKG_VERSION"))))
        .child_match(
            info.map(|i| {
                (i.status.installed && !i.status.current).then(|| i.status.version.clone())
            }),
            |version| {
                version.as_ref().map(|v| {
                    text(message(
                        "settings-skill-version",
                        &[(
                            "version",
                            v.clone()
                                .unwrap_or_else(|| t("settings-skill-unknown").to_owned()),
                        )],
                    ))
                })
            },
        );
    let content = card(c)
        .gap(px(22.))
        .child(
            row()
                .gap(px(14.))
                .child(
                    center()
                        .size(px(42.))
                        .rounded(px(12.))
                        .bg(c.selected)
                        .child(icon(icons::SPARKLES, 22.).text_color(c.accent)),
                )
                .child(
                    div()
                        .gap(px(5.))
                        .child(text("rovar-design").text_size(px(16.)).font_weight(600))
                        .child(
                            text(t("settings-skill-description"))
                                .text_size(px(12.))
                                .text_color(c.muted),
                        ),
                ),
        )
        .child(
            row()
                .gap(px(6.))
                .text_size(px(12.))
                .text_color(info.map(move |i| {
                    if i.failed {
                        c.danger
                    } else if i.status.current {
                        c.accent
                    } else {
                        c.muted
                    }
                }))
                .child(icon(icons::CHECK, 14.).display(info.map(|i| ui::show(i.status.current))))
                .child(text(label)),
        )
        .child(footer(c).child(details).child(action))
        .child(
            text(t("settings-skill-reload"))
                .text_size(px(11.))
                .text_color(c.muted)
                .display(info.map(|i| ui::show(i.installed_now))),
        );
    let choose = super::entry(cx, c, false)
        .disabled(busy)
        .child(text(t("settings-skill-folder")))
        .on_click(move |cx| panel.run(app, Task::Choose, cx));
    div().gap(px(24.)).items_stretch().child(content).child(
        card(c).child(
            row()
                .gap(px(16.))
                .justify_between()
                .child(
                    div()
                        .flex_1()
                        .gap(px(6.))
                        .child(text(t("settings-skill-location")))
                        .child(
                            text(t("settings-skill-location-description"))
                                .text_size(px(12.))
                                .text_color(c.muted),
                        ),
                )
                .child(choose),
        ),
    )
}
