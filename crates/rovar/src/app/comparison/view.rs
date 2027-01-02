use super::{App, Panel, Request, Resolution, Studio};
use crate::{
    canvas,
    ui::{self, button, center, icon, icons, row, show},
};
use anyhow::Result;
use rovar_i18n::{message, t};
use solor::{
    Context, Div, ScrollHandle, SharedString, Signal, Styled, component, div,
    keyboard::{Key, KeyDownContext, KeyEvent, Shortcut},
    px, text,
};

#[derive(Clone, Copy, PartialEq)]
enum Content {
    Local,
    Server,
    Loading,
    Failed,
    Missing,
}

impl Content {
    fn read(s: &Studio) -> Self {
        let Some(p) = &s.comparison else {
            return Self::Missing;
        };
        if p.server {
            if p.failed {
                Self::Failed
            } else if p.version.is_none() {
                Self::Loading
            } else if p.server_editor().is_some() {
                Self::Server
            } else {
                Self::Missing
            }
        } else if s.editor().is_some_and(|e| e.pages.active == p.page_id()) {
            Self::Local
        } else {
            Self::Missing
        }
    }
}

pub(crate) fn back(app: App, cx: &mut Context<'_>) -> Result<()> {
    cx.focus(app.focus)?;
    cx.set(app.menu, None)?;
    cx.update_in_place(app.state, |s| {
        if s.comparison.as_ref().is_some_and(|p| !p.resolving) {
            s.end_comparison();
        }
    })
}

pub(crate) fn key(app: App, event: &KeyEvent, cx: &mut KeyDownContext<'_>) -> Result<()> {
    let s = cx.read(app.state)?;
    if s.comparison.as_ref().is_none_or(|p| p.resolving) {
        cx.prevent_default();
        return Ok(());
    }
    let content = Content::read(s);
    if event.key == Key::Escape && s.gesture.text.is_none() && s.gesture.idle() {
        back(app, cx)?;
    } else if content == Content::Server {
        return review_key(app, event, cx);
    } else if content == Content::Local {
        if event.modifiers.secondary() && !*cx.read(app.typing)? {
            match *Shortcut::from(event.key.clone()).key() {
                Key::Z => app.history(cx, event.modifiers.shift)?,
                Key::Y => app.history(cx, true)?,
                Key::C | Key::X | Key::V | Key::A | Key::D => return canvas::key(app, event, cx),
                _ => {}
            }
        } else if !event.modifiers.secondary() {
            return canvas::key(app, event, cx);
        }
    }
    cx.prevent_default();
    Ok(())
}

pub(crate) fn review_key(app: App, event: &KeyEvent, cx: &mut KeyDownContext<'_>) -> Result<()> {
    if event.modifiers.secondary() {
        match *Shortcut::from(event.key.clone()).key() {
            Key::C => canvas::copy(app, cx, false)?,
            Key::A => cx.update_in_place(app.state, |s| {
                if let Some(editor) = s.review_editor_mut() {
                    editor.select_layers(editor.layer_ids().into_iter().collect());
                }
            })?,
            _ => {}
        }
    } else if event.key == Key::Space {
        cx.update_in_place(app.state, |s| s.gesture.space = true)?;
    }
    cx.prevent_default();
    Ok(())
}

fn navigate(app: App, cx: &mut Context<'_>, server: Option<bool>, delta: isize) -> Result<()> {
    cx.focus(app.focus)?;
    cx.update_in_place(app.state, |s| {
        let Some(p) = &s.comparison else {
            return Ok(());
        };
        let page = p.page.saturating_add_signed(delta);
        s.navigate_comparison(server.unwrap_or(p.server), page)
    })?
}

fn switch(app: App, cx: &mut Context<'_>, server: Signal<bool>) -> Div {
    let local = server.derived(cx, |s| !*s).expect("local view");
    let c = app.colors;
    row()
        .w(px(278.))
        .p(px(3.))
        .gap(px(2.))
        .rounded(px(9.))
        .bg(c.surface)
        .child(
            ui::segment(cx, c, local, None, t("compare-local"))
                .on_click(move |cx| navigate(app, cx, Some(false), 0)),
        )
        .child(
            ui::segment(cx, c, server, None, t("compare-server"))
                .on_click(move |cx| navigate(app, cx, Some(true), 0)),
        )
}

fn resolve(app: App, cx: &mut Context<'_>, both: bool) -> Result<()> {
    cx.focus(app.focus)?;
    cx.update_in_place(app.state, |s| {
        s.cancel_gesture();
        let Some(p) = &mut s.comparison else { return };
        if p.resolving || (!both && p.version.is_none()) {
            return;
        }
        p.resolving = true;
        p.error.clear();
        let choice = if both {
            Resolution::Both
        } else if p.server {
            Resolution::Server
        } else {
            Resolution::Local
        };
        let id = p.id;
        s.request(Request::Resolve(id, choice));
    })
}

fn header(
    app: App,
    cx: &mut Context<'_>,
    server: Signal<bool>,
    busy: Signal<bool>,
    narrow: bool,
) -> Div {
    let c = app.colors;
    let ready = cx
        .derived(move |r| {
            Ok(!*r.read(busy)?
                && r.read(app.state)?
                    .comparison
                    .as_ref()
                    .is_some_and(|p| p.version.is_some()))
        })
        .expect("reviewed version");
    let both_hover = cx.signal(false);
    let bar = row()
        .gap(px(12.))
        .px(px(16.))
        .py(px(10.))
        .child(
            row()
                .min_w(px(0.))
                .flex_1()
                .gap(px(10.))
                .child(button(cx, c, icons::ARROW_LEFT, 16.).on_click(move |cx| back(app, cx)))
                .child(
                    text(app.state.map(|s| {
                        SharedString::from(
                            s.tab().map(|t| t.file.title.clone()).unwrap_or_default(),
                        )
                    }))
                    .truncate(),
                ),
        )
        .when(!narrow, |v| v.child(switch(app, cx, server)))
        .child(
            row()
                .when(!narrow, |v| v.flex_1())
                .justify_end()
                .gap(px(10.))
                .child(
                    ui::dialog_button("server-save-copy")
                        .h(px(34.))
                        .bg(both_hover.map(move |over| if *over { c.hover } else { c.surface }))
                        .on_hover(move |v, cx| cx.set(both_hover, v))
                        .inert(busy)
                        .opacity(busy.map(|b| if *b { 0.5 } else { 1. }))
                        .on_click(move |cx| resolve(app, cx, true)),
                )
                .child(
                    center()
                        .h(px(34.))
                        .px(px(16.))
                        .rounded(px(8.))
                        .cursor_pointer()
                        .inert(ready.map(|b| !*b))
                        .font_weight(500)
                        .bg(ready.map(move |v| if *v { c.accent } else { c.selected }))
                        .text_color(ready.map(move |v| if *v { c.on_accent } else { c.muted }))
                        .child(
                            text(app.state.map(|s| {
                                SharedString::from(t(match s.comparison.as_deref() {
                                    Some(p) if p.resolving => "compare-resolving",
                                    Some(p) if p.server => "compare-use-server",
                                    _ => "compare-submit-local",
                                }))
                            }))
                            .whitespace_nowrap(),
                        )
                        .on_click(move |cx| resolve(app, cx, false)),
                ),
        );
    div().items_stretch().child(bar).when(narrow, |v| {
        v.child(center().pb(px(8.)).child(switch(app, cx, server)))
    })
}

fn metadata(p: &Panel) -> String {
    if p.server {
        p.version
            .as_ref()
            .map(|v| {
                format!(
                    "v{} · {}",
                    v.object.revision,
                    crate::home::elapsed(v.object.modified)
                )
            })
            .unwrap_or_default()
    } else {
        message("compare-local-base", &[("revision", p.base.to_string())])
    }
}

pub(crate) fn view(app: App, cx: &mut Context<'_>) -> Div {
    let c = app.colors;
    let state = app.state;
    let server = state
        .derived(cx, |s| s.comparison.as_ref().is_some_and(|p| p.server))
        .expect("visible version");
    let resolving = state
        .derived(cx, |s| s.comparison.as_ref().is_some_and(|p| p.resolving))
        .expect("resolution");
    let busy = cx
        .derived(move |r| {
            r.read(app.server_status)?;
            let s = r.read(state)?;
            Ok(s.comparison
                .as_ref()
                .is_none_or(|p| p.resolving || s.library.servers.read().path_busy(&p.path)))
        })
        .expect("sync state");
    let (track, metrics) = ScrollHandle::with_metrics_signal(cx);
    let narrow = metrics
        .derived(cx, |m| m.is_some_and(|m| m.viewport.width.get() < 820.))
        .expect("header width");
    div()
        .flex_1()
        .min_h(px(0.))
        .items_stretch()
        .inert(resolving)
        .child(
            div()
                .items_stretch()
                .overflow_x_auto()
                .scrollbar_width(px(0.))
                .track_scroll(&track)
                .child_match(narrow, move |&n| {
                    Some(component(move |cx| header(app, cx, server, busy, n)))
                }),
        )
        .child(
            row()
                .px(px(18.))
                .h(px(38.))
                .gap(px(12.))
                .text_color(c.muted)
                .text_size(px(11.))
                .child_match(server, move |&sv| {
                    Some(
                        row()
                            .gap(px(6.))
                            .child(icon(if sv { icons::LOCK } else { icons::PENCIL }, 12.))
                            .child(text(t(if sv {
                                "compare-copy-only"
                            } else {
                                "compare-merge-local"
                            }))),
                    )
                })
                .child(
                    div().flex_1().min_w(px(0.)).child(
                        text(state.map(|s| {
                            SharedString::from(
                                s.comparison.as_deref().map(metadata).unwrap_or_default(),
                            )
                        }))
                        .truncate(),
                    ),
                )
                .child(
                    row()
                        .gap(px(5.))
                        .max_w(px(240.))
                        .display(state.map(|s| {
                            show(s.comparison.as_ref().is_some_and(|p| p.pages.len() > 1))
                        }))
                        .child(
                            button(cx, c, icons::ARROW_LEFT, 14.)
                                .on_click(move |cx| navigate(app, cx, None, -1)),
                        )
                        .child(
                            text(state.map(|s| {
                                SharedString::from(
                                    s.comparison
                                        .as_ref()
                                        .map(|p| p.pages[p.page].1.clone())
                                        .unwrap_or_default(),
                                )
                            }))
                            .truncate(),
                        )
                        .child(
                            button(cx, c, icons::ARROW_RIGHT, 14.)
                                .on_click(move |cx| navigate(app, cx, None, 1)),
                        ),
                ),
        )
        .child(
            text(state.map(|s| {
                SharedString::from(
                    s.comparison
                        .as_ref()
                        .map(|p| p.error.clone())
                        .unwrap_or_default(),
                )
            }))
            .display(
                state.map(|s| show(s.comparison.as_ref().is_some_and(|p| !p.error.is_empty()))),
            )
            .text_color(c.danger)
            .px(px(18.))
            .pb(px(10.)),
        )
        .child(div().h(px(1.)).bg(c.border))
        .child(div().flex_1().min_h(px(0.)).overflow_hidden().child_match(
            state.map(Content::read),
            move |&body| {
                Some(component(move |cx| match body {
                    Content::Local => canvas::view(app, cx),
                    Content::Server => canvas::review(app, cx),
                    Content::Loading | Content::Failed | Content::Missing => {
                        let label = match body {
                            Content::Loading => "compare-loading",
                            Content::Failed => "compare-failed",
                            _ => "compare-page-missing",
                        };
                        center()
                            .flex_1()
                            .gap(px(12.))
                            .text_color(c.muted)
                            .child(text(t(label)))
                            .when(body == Content::Failed, |v| {
                                v.child(
                                    ui::dialog_button("server-retry-now")
                                        .bg(c.surface)
                                        .text_color(c.text)
                                        .on_click(move |cx| {
                                            let Some(path) = cx
                                                .read(state)?
                                                .tab()
                                                .map(|tab| tab.file.path.clone())
                                            else {
                                                return Ok(());
                                            };
                                            app.compare(cx, &path)
                                        }),
                                )
                            })
                    }
                }))
            },
        ))
}
