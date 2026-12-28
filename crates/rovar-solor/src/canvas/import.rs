use crate::{
    app::{App, Studio},
    document::Asset,
    media, ui,
};
use anyhow::Result;
use futures_util::future::{AbortHandle, Abortable};
use rovar_core::{
    document::AssetUse,
    geometry::{Point, Rect, point},
    history::Change,
    shape::{Shape, ShapeKind},
    tools::Tool,
};
use rovar_i18n::{message, t};
use solor::{AsyncContext, Context, Div, SharedString, Signal, Styled, component, div, px, text};
use solor_widgets::Dialog;
use std::path::PathBuf;
use uuid::Uuid;

#[derive(Clone, Copy)]
pub struct Importer {
    pub open: Signal<bool>,
    phase: Signal<Phase>,
}

#[derive(Default)]
enum Phase {
    #[default]
    Idle,
    Picking,
    Reading {
        svg: bool,
        cancel: AbortHandle,
    },
    Failed(String),
    Choice(Box<Pending>),
}

impl Importer {
    pub fn new(cx: &mut Context<'_>) -> Self {
        Self {
            open: cx.signal(false),
            phase: cx.signal(Phase::Idle),
        }
    }

    pub fn start(
        self,
        app: App,
        cx: &mut Context<'_>,
        kind: ShapeKind,
        origin: Option<Point>,
    ) -> Result<()> {
        let studio = cx.read(app.state)?;
        let Some(editor) = studio.editor() else {
            return Ok(());
        };
        if !matches!(cx.read(self.phase)?, Phase::Idle) {
            return Ok(());
        }
        let target = Target {
            tab: studio.tab().expect("editor tab").token,
            page: editor.pages.active.clone(),
        };
        let (left, right) = super::insets(app, cx)?;
        let size = studio.gesture.size.get();
        let (w, h) = (size.width.get(), size.height.get());
        let available = [w - left - right, h - 160.];
        let center = editor
            .view
            .unproject(point((w + left - right) * 0.5, h * 0.5));
        let zoom = editor.view.zoom;
        cx.update_in_place(self.phase, |p| *p = Phase::Picking)?;
        cx.spawn(move |cx| async move {
            let label = if kind == ShapeKind::Svg {
                t("svg-import")
            } else {
                super::shape_label(kind)
            };
            let file = match media::pick(label, kind).await {
                Ok(Some(file)) => file,
                result => {
                    cx.update_in_place(self.phase, |p| *p = Phase::Idle)?;
                    if let Err(error) = result {
                        cx.set(app.error, ui::error("file-dialog-error", error))?;
                    }
                    return Ok(());
                }
            };
            let svg = kind == ShapeKind::Svg
                || rovar_core::asset::kind(&PathBuf::from(file.name())) == ShapeKind::Svg;
            let (cancel, registration) = AbortHandle::new_pair();
            cx.update_in_place(self.phase, |p| *p = Phase::Reading { svg, cancel })?;
            cx.set(self.open, svg)?;
            let Ok(result) = Abortable::new(media::read(file, kind), registration).await else {
                return Ok(());
            };
            let imported = match result {
                Ok(asset) => asset,
                Err(error) => {
                    let reason = ui::error("media-import-error", error);
                    if svg {
                        return cx.update_in_place(self.phase, |p| *p = Phase::Failed(reason));
                    }
                    cx.update_in_place(self.phase, |p| *p = Phase::Idle)?;
                    return cx.set(app.error, reason);
                }
            };
            let [width, height] = rovar_core::asset::placement_size(imported.size, available, zoom);
            let at = origin.unwrap_or_else(|| center - point(width, height) * 0.5);
            let pending = Pending {
                target,
                imported,
                rect: Rect {
                    x: at.x,
                    y: at.y,
                    width,
                    height,
                },
            };
            if !pending.imported.nodes.is_empty()
                && cx.read(app.state, |s| pending.target.visible(s))?
            {
                cx.update_in_place(self.phase, |p| *p = Phase::Choice(Box::new(pending)))?;
                return cx.set(self.open, true);
            }
            cx.update_in_place(app.state, |s| pending.insert(s, false))?;
            self.reset(&cx)
        })
        .detach();
        Ok(())
    }

    fn reset(self, cx: &AsyncContext) -> Result<()> {
        cx.update_in_place(self.phase, |p| *p = Phase::Idle)?;
        cx.set(self.open, false)
    }

    fn finish(self, app: App, cx: &mut Context<'_>, convert: bool) -> Result<()> {
        match cx.update_in_place(self.phase, std::mem::take)? {
            Phase::Reading { cancel, .. } => cancel.abort(),
            Phase::Choice(item) => cx.update_in_place(app.state, |s| item.insert(s, convert))?,
            _ => {}
        }
        cx.set(self.open, false)?;
        cx.focus(app.focus)
    }
}

struct Target {
    tab: Uuid,
    page: String,
}

impl Target {
    fn visible(&self, studio: &Studio) -> bool {
        studio.tab().is_some_and(|tab| tab.token == self.tab)
            && studio.editor().is_some_and(|e| e.pages.active == self.page)
    }
}

struct Pending {
    target: Target,
    imported: media::Import,
    rect: Rect,
}

impl Pending {
    fn material(&self, id: usize) -> Shape<Asset> {
        let asset = &self.imported.asset;
        let mut shape = Shape::named(
            Uuid::new_v4(),
            asset.name(),
            id,
            None,
            asset.kind(),
            self.rect,
        );
        shape.fill_enabled = false;
        shape.layer.aspect_locked = true;
        shape.asset = Some(asset.clone());
        shape
    }

    fn insert(self, studio: &mut Studio, convert: bool) {
        let Some(index) = studio.tabs.iter().position(|tab| {
            tab.token == self.target.tab && !tab.deleted && !tab.closing && !tab.close_after_export
        }) else {
            return;
        };
        let visible = self.target.visible(studio);
        if visible {
            studio.cancel_gesture();
            studio.gesture.pen = None;
        }
        let Some(e) = studio.tabs[index].editor_mut() else {
            return;
        };
        if visible {
            e.seal_text_edits();
        }
        let media::Import { asset, size, nodes } = &self.imported;
        if e.pages.active != self.target.page {
            // Keep a delayed import on the page where the picker was opened.
            let Some(i) = e.pages.index(&self.target.page) else {
                return;
            };
            let page = &mut e.pages.entries[i].page;
            let id = page.next_id;
            page.next_id += 1;
            page.assets.push(AssetUse {
                object: id,
                fill: false,
                hash: asset.hash.clone(),
            });
            let slot = page.shapes.len();
            page.shapes.push(self.material(id));
            e.history.borrow_mut().record_for(
                self.target.page,
                vec![Change::Shape {
                    id,
                    index: slot,
                    value: None,
                }],
            );
        } else if convert && visible {
            let before = e.current_checkpoint();
            let mut page = e.capture_page(|t| t);
            let (board, rect) = e.parent_for_rect(None, self.rect);
            let root = rovar_core::svg::Import {
                board,
                parent: None,
                rect,
                name: &asset.name(),
                size: *size,
                nodes,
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
            let item = self.material(0);
            if visible {
                super::interaction::commit_shape(e, item);
            } else {
                e.add_shape(item);
            }
        }
        studio.tab_changed(index);
    }
}

impl Importer {
    pub fn status(self, app: App) -> Div {
        let c = app.colors;
        ui::floating_layer().items_center().pt(px(64.)).child_match(
            self.phase
                .map(|p| matches!(p, Phase::Reading { svg: false, .. })),
            move |&active| {
                active.then(|| {
                    component(move |cx| {
                        ui::notice(c)
                            .child(ui::spinner(c, t("media-loading")))
                            .child(text(t("media-loading")))
                            .child(ui::hint(
                                t("cancel"),
                                ui::button(cx, c, "x", 13.)
                                    .size(px(24.))
                                    .on_click(move |cx| self.finish(app, cx, false)),
                            ))
                    })
                })
            },
        )
    }

    pub fn dialog(self, app: App) -> Dialog {
        let c = app.colors;
        let choice = self.phase.map(|p| matches!(p, Phase::Choice(_)));
        ui::dialog(app, self.open, 420.)
            .title(self.phase.map(|p| {
                SharedString::from(t(if matches!(p, Phase::Choice(_)) {
                    "svg-import-convert-title"
                } else {
                    "svg-import"
                }))
            }))
            .close_on_backdrop(false)
            .confirm_on_enter(true)
            .on_confirm(move |cx| {
                if matches!(cx.read(self.phase)?, Phase::Choice(_)) {
                    self.finish(app, cx, false)?;
                }
                Ok(())
            })
            .on_close(move |cx| self.finish(app, cx, false))
            .body(move || {
                div()
                    .gap(px(10.))
                    .items_stretch()
                    .text_size(px(12.))
                    .child_match(
                        self.phase.map(|p| match p {
                            Phase::Choice(item) => Some(Ok(item.imported.asset.name())),
                            Phase::Failed(error) => Some(Err(error.clone())),
                            _ => None,
                        }),
                        move |status| {
                            Some(match status {
                                Some(Ok(name)) => div()
                                    .gap(px(8.))
                                    .child(text(name.clone()).truncate())
                                    .child(
                                        text(t("svg-import-convert-description"))
                                            .text_color(c.muted),
                                    ),
                                Some(Err(reason)) => {
                                    div().child(text(reason.clone()).text_color(c.danger))
                                }
                                None => ui::row()
                                    .gap(px(9.))
                                    .child(ui::spinner(c, t("svg-import-loading")))
                                    .child(text(t("svg-import-loading")).text_color(c.muted)),
                            })
                        },
                    )
            })
            .footer(move || {
                ui::row()
                    .justify_end()
                    .child_match(choice.clone(), move |&ready| {
                        Some(component(move |cx| {
                            if ready {
                                ui::dialog_choices(
                                    app,
                                    cx,
                                    ("svg-import-keep-material", move |cx| {
                                        self.finish(app, cx, false)
                                    }),
                                    ("svg-import-convert", move |cx| self.finish(app, cx, true)),
                                    false,
                                )
                            } else {
                                let hover = cx.signal(false);
                                ui::dialog_button_text(self.phase.map(|p| {
                                    SharedString::from(t(if matches!(p, Phase::Failed(_)) {
                                        "close"
                                    } else {
                                        "cancel"
                                    }))
                                }))
                                .on_hover(move |v, cx| cx.set(hover, v))
                                .text_color(c.text)
                                .bg(hover.map(move |&v| if v { c.hover } else { c.input }))
                                .on_click(move |cx| self.finish(app, cx, false))
                            }
                        }))
                    })
            })
    }
}
