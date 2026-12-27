use crate::{
    app::{App, Studio},
    media, ui,
};
use anyhow::Result;
use rovar_core::{geometry::Rect, tools::Tool};
use rovar_i18n::{message, t};
use solor::{Context, SharedString, Signal, Styled, component, div, px, text};
use solor_widgets::Dialog;
use std::path::PathBuf;

#[derive(Clone, Copy)]
pub struct Prompt {
    pub open: Signal<bool>,
    pub(super) pending: Signal<Option<Pending>>,
}

impl Prompt {
    pub fn new(cx: &mut Context<'_>) -> Self {
        Self {
            open: cx.signal(false),
            pending: cx.signal(None),
        }
    }
}

pub(super) struct Pending {
    pub target: (PathBuf, String),
    pub imported: media::Import,
    pub rect: Rect,
}

impl Pending {
    pub fn insert(self, studio: &mut Studio, convert: bool) {
        if studio.editing_page().as_ref() != Some(&self.target) {
            return;
        }
        let Some(e) = studio.editor_mut() else {
            return;
        };
        e.seal_text_edits();
        let media::Import { asset, size, nodes } = self.imported;
        if convert {
            let before = e.current_checkpoint();
            let mut page = e.capture_page(|t| t);
            let (board, rect) = e.parent_for_rect(None, self.rect);
            let root = rovar_core::svg::Import {
                board,
                parent: None,
                rect,
                name: &asset.name(),
                size,
                nodes: &nodes,
            }
            .insert(&mut page, |id| {
                message(
                    "object-name",
                    &[("kind", t("tool-pen").into()), ("id", id.to_string())],
                )
            });
            e.apply_live_page(page);
            e.select_layers([root].into());
            e.reveal_selected_layer();
            e.tools.choose(Tool::Move);
            e.record_page_edit(before);
        } else {
            let mut item = super::interaction::shape(e, asset.kind(), self.rect.origin());
            item.rect = self.rect;
            item.name = asset.name();
            item.fill_enabled = false;
            item.layer.aspect_locked = true;
            item.asset = Some(asset);
            super::interaction::commit_shape(e, item);
        }
        studio.changed();
    }
}

fn submit(app: App, cx: &mut Context<'_>, convert: bool) -> Result<()> {
    let pending = cx.update_in_place(app.svg.pending, Option::take)?;
    cx.set(app.svg.open, false)?;
    cx.focus(app.focus)?;
    if let Some(item) = pending {
        cx.update_in_place(app.state, |s| item.insert(s, convert))?;
    }
    Ok(())
}

pub fn dialog(app: App) -> Dialog {
    ui::dialog(app, app.svg.open, 376.)
        .title(t("svg-import-convert-title"))
        .confirm_on_enter(true)
        .on_confirm(move |cx| submit(app, cx, true))
        .on_close(move |cx| {
            cx.update_in_place(app.svg.pending, |p| *p = None)?;
            cx.focus(app.focus)
        })
        .body(move || {
            div()
                .items_stretch()
                .gap(px(8.))
                .text_size(px(13.))
                .child(
                    text(app.svg.pending.map(|p| {
                        SharedString::from(
                            p.as_ref()
                                .map_or_else(String::new, |p| p.imported.asset.name()),
                        )
                    }))
                    .truncate(),
                )
                .child(text(t("svg-import-convert-description")).text_color(app.colors.muted))
        })
        .footer(move || {
            component(move |cx| {
                ui::dialog_choices(
                    app,
                    cx,
                    ("svg-import-keep-material", move |cx| submit(app, cx, false)),
                    ("svg-import-convert", move |cx| submit(app, cx, true)),
                    false,
                )
            })
        })
}
