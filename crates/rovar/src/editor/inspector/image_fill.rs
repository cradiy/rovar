use super::*;
use crate::i18n::t;
use crate::scene::image_fill::ImagePaint;
use crate::scene::image_fill::{ImageFill, ImageFit};
use crate::ui::theme::Color;

impl Workspace {
    pub(in crate::editor) fn current_image_fill(&self) -> Option<&ImageFill> {
        self.current_image_paint().map(|(image, _)| image)
    }

    pub(super) fn current_image_paint(&self) -> Option<(&ImageFill, f32)> {
        if let Some(paint) = self.action_paint() {
            return Some((&paint.image, 1.));
        }
        if self.selected_text.is_some()
            || (self.selected_shape.is_some() && self.inspector.stroke_editing)
        {
            return None;
        }
        self.selected_shape()
            .map(|s| {
                self.paint_layer_index(false).checked_sub(1).map_or(
                    (&s.image_fill, s.fill_opacity),
                    |i| {
                        let fill = &s.fill_layers[i];
                        (&fill.image_fill, fill.opacity)
                    },
                )
            })
            .or_else(|| {
                self.selected_board().map(|b| {
                    self.paint_layer_index(false).checked_sub(1).map_or(
                        (&b.image_fill, b.fill_opacity),
                        |i| {
                            let fill = &b.fill_layers[i];
                            (&fill.image_fill, fill.opacity)
                        },
                    )
                })
            })
    }

    fn import_image_fill(&mut self, cx: &mut Context<Self>) {
        if self.action_paint().is_some() {
            self.import_action_image_fill(cx);
            return;
        }
        let Some(id) = self.selected_shape.or(self.selected) else {
            return;
        };
        let layer_index = self.paint_layer_index(false);
        let original = self.current_image_fill().cloned();
        self.media.image_request += 1;
        self.media.image_loading = None;
        cx.notify();
        let request = self.media.image_request;
        let page = self.pages.active.clone();
        let dialog = crate::platform::prompt_for_files(
            cx,
            false,
            &[
                "image/png",
                "image/jpeg",
                "image/webp",
                "image/gif",
                "image/bmp",
                "image/tiff",
                "image/svg+xml",
            ],
        );
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = dialog.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let Ok(true) = this.update(cx, |this, cx| {
                if this.media.image_request != request {
                    return false;
                }
                if this.pages.active == page {
                    this.media.image_loading = Some(id);
                }
                cx.notify();
                true
            }) else {
                return;
            };
            let asset = crate::asset::FileAsset::load_async(path, cx.background_executor())
                .await
                .and_then(|asset| {
                    anyhow::ensure!(!asset.kind().is_playable(), "{}", t("image-required"));
                    Ok(asset)
                });
            let _ = this.update(cx, |this, cx| {
                if this.media.image_request != request {
                    return;
                }
                this.media.image_loading = None;
                if layer_index > 0 {
                    if this.pages.active == page
                        && this.selected_shape.or(this.selected) == Some(id)
                        && this.paint_layer_index(false) == layer_index
                        && this.current_image_fill() == original.as_ref()
                        && this.layer_editable(id)
                    {
                        match asset {
                            Ok(asset) => {
                                this.history.borrow_mut().break_group();
                                if this.selected_shape.is_some() {
                                    this.edit_shape_paint(|s| s.image_fill.asset = Some(asset));
                                } else {
                                    this.edit_board_paint(None, |b| {
                                        b.image_fill.asset = Some(asset)
                                    });
                                }
                                this.sync_fields(cx);
                            }
                            Err(error) => {
                                this.media.error = Some(crate::i18n::message(
                                    "image-background-error",
                                    &[("error", format!("{error:#}"))],
                                ))
                            }
                        }
                    }
                    cx.notify();
                    return;
                }
                if this.pages.active != page {
                    if let Ok(asset) = asset
                        && let Some(state) =
                            this.pages.entries.iter_mut().find(|p| p.page.id == page)
                    {
                        let change = if let Some(index) = state.page.shapes.iter().position(|s| {
                            s.id == id && s.fill_mode == FillMode::Image && !s.layer.locked
                        }) {
                            let before = state.page.shapes[index].clone();
                            state.page.shapes[index].image_fill.asset = Some(asset.clone());
                            Some(Change::Shape {
                                id,
                                index,
                                value: Some(Box::new(before)),
                            })
                        } else if let Some(index) = state.page.boards.iter().position(|b| {
                            b.id == id && b.fill_mode == FillMode::Image && !b.layer.locked
                        }) {
                            let before = state.page.boards[index].clone();
                            state.page.boards[index].image_fill.asset = Some(asset.clone());
                            Some(Change::Board {
                                id,
                                index,
                                value: Some(before),
                            })
                        } else {
                            None
                        };
                        if let Some(change) = change {
                            state
                                .page
                                .assets
                                .retain(|use_| use_.object != id || !use_.fill);
                            state.page.assets.push(crate::document::AssetUse {
                                object: id,
                                fill: true,
                                hash: asset.hash.clone(),
                            });
                            this.history
                                .borrow_mut()
                                .record_for(page.clone(), vec![change]);
                        }
                    }
                    cx.notify();
                    return;
                }
                if !this.layer_editable(id) {
                    cx.notify();
                    return;
                }
                match asset {
                    Ok(asset) => {
                        if let Some(index) = this
                            .shapes
                            .iter()
                            .position(|s| s.id == id && s.fill_mode == FillMode::Image)
                        {
                            let before = this.shapes[index].clone();
                            this.shapes[index].image_fill.asset = Some(asset);
                            this.history.borrow_mut().record(
                                vec![Change::Shape {
                                    id,
                                    index,
                                    value: Some(Box::new(before)),
                                }],
                                None,
                            );
                        } else if let Some(index) = this
                            .boards
                            .iter()
                            .position(|b| b.id == id && b.fill_mode == FillMode::Image)
                        {
                            let before = this.boards[index].clone();
                            this.boards[index].image_fill.asset = Some(asset);
                            this.history.borrow_mut().record(
                                vec![Change::Board {
                                    id,
                                    index,
                                    value: Some(before),
                                }],
                                None,
                            );
                        }
                        this.sync_fields(cx);
                    }
                    Err(error) => {
                        this.media.error = Some(crate::i18n::message(
                            "image-background-error",
                            &[("error", format!("{error:#}"))],
                        ))
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn image_fill_controls(&self, cx: &mut Context<Self>) -> Div {
        let Some((fill, opacity)) = self.current_image_paint() else {
            return div();
        };
        let loading = self.action_paint().is_none()
            && self
                .media
                .image_loading
                .is_some_and(|id| Some(id) == self.selected_shape.or(self.selected));
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(
                div().flex().gap(px(6.)).children(
                    [
                        (ImageFit::Cover, "image-fill-cover", t("fill")),
                        (ImageFit::Contain, "image-fill-contain", t("image-fit")),
                    ]
                    .into_iter()
                    .map(|(fit, id, label)| {
                        div()
                            .id(id)
                            .debug_selector(move || id.into())
                            .flex_1()
                            .h(px(30.))
                            .rounded(px(6.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .bg(if fill.fit == fit {
                                Color::Selected.color()
                            } else {
                                Color::Input.color()
                            })
                            .child(label)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.history.borrow_mut().break_group();
                                if this.action_paint().is_some() {
                                    this.edit_action_paint(|b| b.image_fill.fit = fit, cx);
                                } else if this.selected_shape.is_some() {
                                    this.edit_shape_paint(|s| s.image_fill.fit = fit);
                                } else {
                                    this.edit_board_paint(None, |b| b.image_fill.fit = fit);
                                }
                                cx.notify();
                            }))
                    }),
                ),
            )
            .child(
                div()
                    .relative()
                    .h(px(190.))
                    .rounded(px(8.))
                    .overflow_hidden()
                    .bg(Color::Handle.color())
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .bg(gpui::checkerboard(Color::Checker.color(), 8.)),
                    )
                    .child(
                        fill.element()
                            .absolute()
                            .inset_0()
                            .opacity(fill.opacity * opacity),
                    ),
            )
            .child(
                div()
                    .id("image-fill-import")
                    .debug_selector(|| "image-fill-import".into())
                    .h(px(32.))
                    .rounded(px(6.))
                    .bg(Color::Selected.color())
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(px(6.))
                    .cursor_pointer()
                    .child(icon(GpuiIcons::LucideImage, 16.))
                    .child(if loading {
                        t("loading")
                    } else if fill.asset.is_some() {
                        t("image-replace")
                    } else {
                        t("image-choose")
                    })
                    .on_click(cx.listener(|this, _, _, cx| this.import_image_fill(cx))),
            )
            .child(self.paint_input_field(6, t("opacity"), cx))
            .when(fill.asset.is_some(), |el| {
                el.child(
                    self.image_crop_button(
                        self.action_property_target()
                            .or(self.selected_shape)
                            .or(self.selected)
                            .unwrap(),
                        cx,
                    ),
                )
            })
    }
}
