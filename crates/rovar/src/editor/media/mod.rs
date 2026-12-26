use super::*;
use crate::asset::{AssetContent, FileAsset};
use crate::i18n::t;
use crate::scene::image_fill::ImagePaint;
use crate::ui::theme::Color;
use gpui::AnimationExt as _;
use gpui_media::{MediaBackend, MediaOutputSink, MediaPlaybackRequest};
use std::{sync::Arc, time::Duration};
mod audio;
mod state;
#[derive(Clone, Copy)]
pub(super) enum ImportKind {
    Image,
    Video,
    Audio,
}

impl ImportKind {
    fn mime_types(self) -> &'static [&'static str] {
        match self {
            Self::Image => &[
                "image/png",
                "image/jpeg",
                "image/webp",
                "image/gif",
                "image/bmp",
                "image/tiff",
            ],
            Self::Video => &[
                "video/mp4",
                "video/quicktime",
                "video/x-matroska",
                "video/webm",
                "video/x-msvideo",
                "video/x-m4v",
            ],
            Self::Audio => &[
                "audio/mpeg",
                "audio/wav",
                "audio/flac",
                "audio/ogg",
                "audio/mp4",
                "audio/m4a",
                "audio/aac",
            ],
        }
    }

    fn accepts(self, path: &std::path::Path) -> bool {
        let extensions: &[&str] = match self {
            Self::Image => &["png", "jpg", "jpeg", "webp", "gif", "bmp", "tif", "tiff"],
            Self::Video => &["mp4", "mov", "mkv", "webm", "avi", "m4v"],
            Self::Audio => &["mp3", "wav", "flac", "ogg", "oga", "m4a", "aac"],
        };
        path.extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| {
                extensions
                    .iter()
                    .any(|allowed| ext.eq_ignore_ascii_case(allowed))
            })
    }

    fn error(self) -> &'static str {
        t(match self {
            Self::Image => "image-required",
            Self::Video => "video-required",
            Self::Audio => "audio-required",
        })
    }
}
#[cfg(test)]
mod tests;
mod video;
use crate::scene::presentation::MediaCommand;
pub(super) use state::State;
use video::{VideoControls, VideoPreview};

pub(super) struct VideoSnapshot {
    state: Option<video::Snapshot>,
    pending: Vec<MediaCommand>,
}

pub(super) enum MediaSnapshot {
    Video(VideoSnapshot),
    Audio(Option<audio::Snapshot>),
}

#[derive(Clone)]
pub(super) struct VideoRuntime {
    view: Entity<VideoPreview>,
    controls: Entity<VideoControls>,
    _subscription: Rc<Subscription>,
}

impl Workspace {
    pub(super) fn invalidate_media_source(&mut self, id: usize, cx: &mut Context<Self>) {
        if let Some(runtime) = self.media.audios.remove(&id) {
            runtime.update(cx, |player, cx| player.pause(cx));
        }
        if let Some(runtime) = self.media.videos.remove(&id) {
            runtime.view.update(cx, |video, cx| video.pause(cx));
        }
        self.media.audio_errors.remove(&id);
        self.media.video_loading.remove(&id);
        self.media.video_commands.remove(&id);
    }

    pub(super) fn load_visible_media(&mut self, window: &Window, cx: &mut Context<Self>) {
        let bounds = self.bounds.get();
        let size = if f32::from(bounds.size.width) > 0. {
            bounds.size
        } else {
            window.viewport_size()
        };
        let (left, right) = self.canvas_insets();
        let origin = self.view.world(point(left, 0.));
        let viewport = Rect {
            x: origin.x,
            y: origin.y,
            width: (f32::from(size.width) - left - right).max(1.) / self.view.zoom,
            height: f32::from(size.height) / self.view.zoom,
        };
        self.load_media_in(viewport, None, cx);
    }

    pub(super) fn load_playback_media(&mut self, frame: usize, cx: &mut Context<Self>) {
        if let Some(board) = self.board_by_id(frame) {
            self.load_media_in(board.rect, Some(frame), cx);
        }
    }

    fn load_media_in(&mut self, viewport: Rect, frame: Option<usize>, cx: &mut Context<Self>) {
        if self.media.decoding.len() >= 2 {
            return;
        }
        let visible = |id| {
            if let Some(frame) = frame {
                let Some(node) = self
                    .presentation
                    .scroll
                    .nodes
                    .get(&id)
                    .filter(|node| id == frame || node.ancestors.contains(&frame))
                else {
                    return false;
                };
                return node.intersects(viewport, self.effect_padding(id));
            }
            self.layer_info(id)
                .is_some_and(|(own, parent)| !self.effective_layer(own, parent).hidden)
                && self.world_rect(id).is_some_and(|rect| {
                    crate::scene::rotation::intersects(rect, self.object_rotation(id), viewport)
                })
        };
        let candidates: Vec<_> = self
            .boards
            .iter()
            .filter_map(|b| b.image_fill.asset.as_ref().map(|asset| (b.id, asset)))
            .chain(self.shapes.iter().flat_map(|s| {
                [s.asset.as_ref(), s.image_fill.asset.as_ref()]
                    .into_iter()
                    .flatten()
                    .map(move |asset| (s.id, asset))
            }))
            .chain(self.boards.iter().flat_map(|b| {
                b.fill_layers
                    .iter()
                    .filter(|f| f.enabled && f.fill_mode == FillMode::Image)
                    .filter_map(move |f| f.image_fill.asset.as_ref().map(|a| (b.id, a)))
            }))
            .chain(self.shapes.iter().flat_map(|s| {
                s.fill_layers
                    .iter()
                    .filter(|f| f.enabled && f.fill_mode == FillMode::Image)
                    .filter_map(move |f| f.image_fill.asset.as_ref().map(|a| (s.id, a)))
            }))
            .chain(
                self.action_paint()
                    .and_then(|p| p.image.asset.as_ref())
                    .map(|asset| (usize::MAX, asset)),
            )
            .filter(|(_, asset)| asset.is_pending() && !self.media.decoding.contains(&asset.hash))
            .filter(|(id, _)| *id == usize::MAX || visible(*id))
            .map(|(_, asset)| asset.clone())
            .collect();
        for asset in candidates {
            if self.media.decoding.len() >= 2 {
                break;
            }
            if !self.media.decoding.insert(asset.hash.clone()) {
                continue;
            }
            let hash = asset.hash.clone();
            let page = self.pages.active.clone();
            cx.spawn(async move |this, cx| {
                let result =
                    crate::asset::ensure_decoded_async(asset, cx.background_executor()).await;
                let _ = this.update(cx, |this, cx| {
                    this.media.decoding.remove(&hash);
                    if let Err(error) = result
                        && this.pages.active == page
                    {
                        this.media.error = Some(crate::i18n::message(
                            "media-import-error",
                            &[("error", format!("{error:#}"))],
                        ));
                    }
                    this.scene.update(cx, |_, cx| cx.notify());
                    cx.notify();
                });
            })
            .detach();
        }
    }

    pub(crate) fn pause_media(&mut self, cx: &mut Context<Self>) {
        for runtime in self.media.audios.values() {
            runtime.update(cx, |player, cx| player.pause(cx));
        }
        self.media.video_commands.clear();
        for runtime in self.media.videos.values() {
            runtime.view.update(cx, |video, cx| video.pause(cx));
        }
    }
    pub(super) fn import_media(
        &mut self,
        kind: ImportKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.import_media_at(kind, None, window, cx);
    }

    pub(super) fn import_media_at(
        &mut self,
        kind: ImportKind,
        origin: Option<Point<f32>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.finish_bezier(cx);
        self.exit_vector_edit(cx);
        self.tools.drawing = None;
        self.tools.hand = false;
        self.seal_text_edits(cx);
        let request = self.media.import_request;
        let page = self.pages.active.clone();
        let view = self.view;
        let size = self.bounds.get().size.map(f32::from);
        let insets = self.canvas_insets();
        let dialog = crate::platform::prompt_for_files(cx, false, kind.mime_types());
        cx.spawn_in(window, async move |this, cx| {
            let path = match dialog.await {
                Ok(Ok(Some(paths))) => paths.into_iter().next(),
                Ok(Ok(None)) => None,
                error => {
                    let _ = this.update(cx, |this, cx| {
                        if this.media.import_request == request {
                            this.media.error = Some(crate::i18n::message(
                                "file-dialog-error",
                                &[("error", format!("{error:?}"))],
                            ));
                            cx.notify();
                        }
                    });
                    None
                }
            };
            let Some(path) = path else {
                return;
            };
            let Ok(current) = this.update(cx, |this, cx| {
                if this.media.import_request != request {
                    return false;
                }
                this.media.importing = true;
                this.media.error = None;
                cx.notify();
                true
            }) else {
                return;
            };
            if !current {
                return;
            }
            let loaded = if crate::svg::is_svg(&path) {
                Err(anyhow::anyhow!(t("svg-use-import")))
            } else if !kind.accepts(&path) {
                Err(anyhow::anyhow!(kind.error()))
            } else {
                crate::asset::load_async(path, cx.background_executor()).await
            };
            let _ = this.update_in(cx, |this, window, cx| {
                if this.media.import_request != request {
                    return;
                }
                this.media.importing = false;
                match loaded {
                    Ok(asset) => {
                        if this.pages.active == page {
                            this.add_media(asset, origin, window, cx);
                        } else if let Some(state) =
                            this.pages.entries.iter_mut().find(|p| p.page.id == page)
                        {
                            let (left, right) = insets;
                            let scale = (0.8 * (size.width - left - right).max(1.)
                                / view.zoom
                                / asset.width as f32)
                                .min(
                                    0.8 * (size.height - 160.).max(1.)
                                        / view.zoom
                                        / asset.height as f32,
                                )
                                .min(320. / view.zoom / asset.width.max(asset.height) as f32)
                                .min(1.);
                            let width = asset.width as f32 * scale;
                            let height = asset.height as f32 * scale;
                            let center = view
                                .world(point((left + size.width - right) / 2., size.height / 2.));
                            let id = state.page.next_id;
                            state.page.next_id += 1;
                            let mut shape = Shape::new(
                                id,
                                None,
                                asset.kind(),
                                Rect {
                                    x: origin.map_or(center.x - width / 2., |p| p.x),
                                    y: origin.map_or(center.y - height / 2., |p| p.y),
                                    width,
                                    height,
                                },
                            );
                            shape.name = asset.name();
                            shape.fill_enabled = false;
                            shape.layer.aspect_locked = true;
                            state.page.assets.push(crate::document::AssetUse {
                                object: id,
                                fill: false,
                                hash: asset.hash.clone(),
                            });
                            shape.asset = Some(asset);
                            let index = state.page.shapes.len();
                            state.page.shapes.push(shape);
                            this.history.borrow_mut().record_for(
                                page.clone(),
                                vec![Change::Shape {
                                    id,
                                    index,
                                    value: None,
                                }],
                            );
                        }
                    }
                    Err(error) => {
                        this.media.error = Some(crate::i18n::message(
                            "media-import-error",
                            &[("error", format!("{error:#}"))],
                        ))
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn add_media(
        &mut self,
        asset: Arc<FileAsset>,
        origin: Option<Point<f32>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.cancel_gesture(window, cx);
        self.tools.drawing = None;
        let size = self.bounds.get().size.map(f32::from);
        let (left, right) = self.canvas_insets();
        // Start at a compact component size, regardless of the window size or zoom.
        // A smaller viewport can reduce it further; small sources are never enlarged.
        let scale =
            (0.8 * (size.width - left - right).max(1.) / self.view.zoom / asset.width as f32)
                .min(0.8 * (size.height - 160.).max(1.) / self.view.zoom / asset.height as f32)
                .min(320. / self.view.zoom / asset.width.max(asset.height) as f32)
                .min(1.);
        let width = asset.width as f32 * scale;
        let height = asset.height as f32 * scale;
        let center = self
            .view
            .world(point((left + size.width - right) / 2., size.height / 2.));
        let rect = Rect {
            x: origin.map_or(center.x - width / 2., |p| p.x),
            y: origin.map_or(center.y - height / 2., |p| p.y),
            width,
            height,
        };
        let (board, rect) = self.parent_for_rect(None, rect);
        let id = self.next_id;
        self.next_id += 1;
        let mut shape = Shape::new(id, board, asset.kind(), rect);
        shape.name = asset.name();
        shape.fill_enabled = false;
        shape.layer.aspect_locked = true;
        shape.asset = Some(asset);
        self.shapes.push(shape);
        self.history.borrow_mut().record(
            vec![Change::Shape {
                id,
                index: self.shapes.len() - 1,
                value: None,
            }],
            None,
        );
        self.select_shape(id, cx);
        self.focus.focus(window, cx);
    }

    pub(super) fn media_surface(&self, shape: &Shape, outset: f32) -> Div {
        let mut content = div().absolute().inset(px(outset)).overflow_hidden();
        if shape.kind == ShapeKind::Audio {
            if let Some(AssetContent::Audio(Some(cover))) =
                shape.asset.as_ref().and_then(|asset| asset.content())
            {
                return content.rounded(px(8.)).child(
                    cover
                        .element()
                        .size_full()
                        .object_fit(gpui::ObjectFit::Cover),
                );
            }
            return content
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(8.))
                .bg(Color::Selected.color())
                .child(
                    icon(
                        GpuiIcons::LucideMusic,
                        (24. * self.view.zoom)
                            .min(shape.rect.width.min(shape.rect.height) * self.view.zoom),
                    )
                    .text_color(ACCENT.color()),
                );
        }
        let [tl, tr, br, bl] = shape.displayed_radii().map(|r| px(r * self.view.zoom));
        if let Some(asset) = &shape.asset {
            content = match asset.content() {
                Some(AssetContent::Image(_)) => content.child(
                    self.cropped_media(shape)
                        .element_with_radii(gpui::Corners {
                            top_left: tl,
                            top_right: tr,
                            bottom_right: br,
                            bottom_left: bl,
                        })
                        .size_full(),
                ),
                Some(AssetContent::Video(frame)) => content
                    .bg(Color::Workspace.color())
                    .child(gpui::surface(frame.clone()).absolute().size_full()),
                _ => content.bg(Color::Accent.color().opacity(0.0706)),
            };
            if let Some(runtime) = self.media.videos.get(&shape.id) {
                content = content.child(runtime.view.clone());
            }
        }
        content
    }

    pub(super) fn media_properties(&self, cx: &mut Context<Self>) -> Div {
        let shape = self.selected_shape().unwrap();
        let id = shape.id;
        let Some(asset) = &shape.asset else {
            return div();
        };
        let asset = asset.clone();
        let video = shape.kind == ShapeKind::Video;
        let audio = shape.kind == ShapeKind::Audio;
        let loading = self.media.video_loading.contains(&id);
        let name = asset.name();
        inspector::inspector_section(t(if audio {
            "audio-source"
        } else if video {
            "video-source"
        } else {
            "image-source"
        }))
        .child(
            div()
                .debug_selector(move || {
                    if video {
                        "video-source-row"
                    } else {
                        "image-source-row"
                    }
                    .into()
                })
                .flex()
                .items_center()
                .gap(px(10.))
                .child(
                    div()
                        .size(px(40.))
                        .flex_shrink_0()
                        .rounded(px(6.))
                        .overflow_hidden()
                        .bg(gpui::checkerboard(Color::Border.color(), 4.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(match asset.content() {
                            Some(AssetContent::Image(image) | AssetContent::Audio(Some(image))) => {
                                image
                                    .element()
                                    .size_full()
                                    .object_fit(gpui::ObjectFit::Contain)
                                    .into_any_element()
                            }
                            Some(AssetContent::Video(frame)) => gpui::surface(frame.clone())
                                .size_full()
                                .object_fit(gpui::ObjectFit::Contain)
                                .into_any_element(),
                            _ => icon(
                                if audio {
                                    GpuiIcons::LucideMusic
                                } else if video {
                                    GpuiIcons::LucideFilm
                                } else {
                                    GpuiIcons::LucideImage
                                },
                                18.,
                            )
                            .text_color(MUTED.color())
                            .into_any_element(),
                        }),
                )
                .child(
                    div()
                        .id("media-source-info")
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(3.))
                        .child(div().truncate().text_size(px(12.)).child(name.clone()))
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(MUTED.color())
                                .child(if audio {
                                    t("shape-audio").to_owned()
                                } else {
                                    format!("{} × {} px", asset.width, asset.height)
                                }),
                        )
                        .tooltip(move |_, cx| cx.new(|_| toolbar::ToolTip(name.clone())).into()),
                )
                .when(!video && !audio, |el| {
                    el.child(self.image_crop_button(id, cx))
                })
                .when(
                    (video && !self.media.videos.contains_key(&id))
                        || (audio && !self.media.audios.contains_key(&id)),
                    |el| {
                        el.child(
                            div()
                                .id("video-start")
                                .debug_selector(|| "video-start".into())
                                .size(px(28.))
                                .flex_shrink_0()
                                .rounded(px(6.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(
                                    icon(
                                        if loading {
                                            GpuiIcons::LucideLoader
                                        } else {
                                            GpuiIcons::LucidePlay
                                        },
                                        16.,
                                    )
                                    .text_color(if loading {
                                        ACCENT.color()
                                    } else {
                                        MUTED.color()
                                    }),
                                )
                                .tooltip(move |_, cx| {
                                    cx.new(|_| {
                                        toolbar::ToolTip(
                                            t(if loading { "video-loading" } else { "play" })
                                                .into(),
                                        )
                                    })
                                    .into()
                                })
                                .when(!loading, |el| {
                                    el.cursor_pointer()
                                        .hover(|el| el.bg(BORDER.color()))
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            if audio {
                                                this.control_audio(id, MediaCommand::Toggle, cx);
                                            } else {
                                                this.play_video(id, window, cx);
                                            }
                                        }))
                                }),
                        )
                    },
                ),
        )
        .when(audio, |el| {
            el.when_some(self.media.audios.get(&id), |el, runtime| {
                el.child(runtime.clone())
            })
        })
        .when(video, |el| {
            el.when_some(self.media.videos.get(&id), |el, runtime| {
                el.child(runtime.controls.clone())
            })
        })
    }

    pub(super) fn media_status(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let failed = self.media.error.is_some();
        let indicator = if failed {
            icon(GpuiIcons::LucideCircleAlert, 15.)
                .text_color(Color::Danger.color())
                .into_any_element()
        } else {
            icon(GpuiIcons::LucideLoader, 15.)
                .text_color(ACCENT.color())
                .with_animation(
                    ("media-loading-spinner", self.media.import_request as usize),
                    gpui::Animation::new(Duration::from_millis(900)).repeat(),
                    |icon, phase| {
                        icon.with_transformation(gpui::Transformation::rotate(gpui::radians(
                            phase * std::f32::consts::TAU,
                        )))
                    },
                )
                .into_any_element()
        };
        let status = layers::glass_surface()
            .id("media-status")
            .occlude()
            .max_w(px(360.))
            .px(px(12.))
            .py(px(8.))
            .rounded(px(8.))
            .border_1()
            .border_color(Color::Accent.color().opacity(0.1569))
            .shadow_md()
            .text_size(px(12.))
            .text_color(TEXT.color())
            .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(
                        div()
                            .size(px(16.))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(indicator),
                    )
                    .child(
                        div().flex_1().min_w_0().child(
                            self.media
                                .error
                                .clone()
                                .unwrap_or_else(|| t("media-loading").into()),
                        ),
                    )
                    .child(
                        div()
                            .id("dismiss-media-status")
                            .size(px(24.))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(5.))
                            .cursor_pointer()
                            .hover(|s| s.bg(Color::Text.color().opacity(0.0471)))
                            .child(icon(GpuiIcons::LucideX, 13.).text_color(MUTED.color()))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.media.error = None;
                                if this.media.importing {
                                    this.media.cancel_import();
                                }
                                cx.notify();
                            })),
                    ),
            );
        let (left, right) = if self.presentation.playback.is_some() {
            (0., 0.)
        } else {
            self.canvas_insets()
        };
        div()
            .absolute()
            .top(px(64.))
            .left(px(left))
            .right(px(right))
            .flex()
            .justify_center()
            .child(status)
    }

    pub(super) fn play_video(&mut self, id: usize, window: &mut Window, cx: &mut Context<Self>) {
        if !self.layer_editable(id) {
            return;
        }
        for (&other, runtime) in &self.media.videos {
            if other != id {
                runtime.view.update(cx, |view, cx| view.pause(cx));
            }
        }
        self.media.video_commands.retain(|other, _| *other == id);
        self.control_video(id, MediaCommand::Toggle, window, cx);
    }

    pub(super) fn media_snapshot(&self, id: usize, cx: &gpui::App) -> MediaSnapshot {
        if self
            .shapes
            .iter()
            .any(|s| s.id == id && s.kind == ShapeKind::Audio)
        {
            return MediaSnapshot::Audio(
                self.media
                    .audios
                    .get(&id)
                    .map(|runtime| runtime.read(cx).snapshot(cx)),
            );
        }
        MediaSnapshot::Video(VideoSnapshot {
            state: self
                .media
                .videos
                .get(&id)
                .map(|runtime| runtime.view.read(cx).snapshot()),
            pending: self
                .media
                .video_commands
                .get(&id)
                .cloned()
                .unwrap_or_default(),
        })
    }

    pub(super) fn restore_media(
        &mut self,
        id: usize,
        snapshot: MediaSnapshot,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let snapshot = match snapshot {
            MediaSnapshot::Video(snapshot) => snapshot,
            MediaSnapshot::Audio(snapshot) => {
                if let Some(snapshot) = snapshot {
                    if let Some(runtime) = self.media.audios.get(&id) {
                        runtime.update(cx, |player, cx| player.restore(snapshot, cx));
                    }
                } else if let Some(runtime) = self.media.audios.remove(&id) {
                    runtime.update(cx, |player, cx| player.pause(cx));
                    self.media.audio_errors.remove(&id);
                }
                cx.notify();
                return;
            }
        };
        self.media.video_commands.remove(&id);
        if let Some(snapshot) = snapshot.state {
            if let Some(runtime) = self.media.videos.get(&id) {
                runtime
                    .view
                    .update(cx, |view, cx| view.restore(snapshot, cx));
            }
        } else if let Some(runtime) = self.media.videos.remove(&id) {
            runtime.view.update(cx, |view, cx| view.pause(cx));
        }
        for command in snapshot.pending {
            self.control_video(id, command, window, cx);
        }
        cx.notify();
    }

    pub(super) fn control_video(
        &mut self,
        id: usize,
        command: MediaCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !command.valid()
            || !self
                .shapes
                .iter()
                .any(|s| s.id == id && s.kind == ShapeKind::Video)
        {
            return;
        }
        if let Some(runtime) = self.media.videos.get(&id) {
            runtime.view.update(cx, |view, cx| view.apply(command, cx));
            return;
        }
        self.media
            .video_commands
            .entry(id)
            .or_default()
            .push(command);
        if !self.media.video_loading.insert(id) {
            return;
        }
        let Some(asset) = self
            .shapes
            .iter()
            .find(|s| s.id == id && s.kind == ShapeKind::Video)
            .and_then(|s| s.asset.clone())
        else {
            self.media.video_loading.remove(&id);
            self.media.video_commands.remove(&id);
            return;
        };
        let expected = asset.clone();
        let page = self.pages.active.clone();
        let page_generation = self.pages.generation;
        cx.spawn_in(window, async move |this, cx| {
            let opened = cx
                .background_executor()
                .spawn(async move {
                    let (sink, output) = MediaOutputSink::channel();
                    let playback = gpui_media_backend::SystemBackend.open_playback(
                        MediaPlaybackRequest {
                            source: asset.source.media_source()?,
                            mode: gpui_media::MediaPlaybackMode::AudioVideo,
                            output_capabilities: None,
                        },
                        sink,
                    )?;
                    // Portable frames also work inside the editor's rotated offscreen surfaces.
                    #[cfg(not(target_family = "wasm"))]
                    let playback = {
                        let mut playback = playback;
                        playback.set_frame_transport_preference(
                            gpui_media::FrameTransportPreference::CpuOnly,
                        )?;
                        playback
                    };
                    Ok::<_, anyhow::Error>((playback, output))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.pages.active != page || this.pages.generation != page_generation {
                    return;
                }
                if !this.shapes.iter().any(|shape| shape.id == id) {
                    this.media.video_loading.remove(&id);
                    this.media.video_commands.remove(&id);
                    return;
                }
                // A source replacement may already have queued a new load for this ID.
                if !this.shapes.iter().any(|shape| {
                    shape.id == id
                        && shape
                            .asset
                            .as_ref()
                            .is_some_and(|asset| Arc::ptr_eq(asset, &expected))
                }) {
                    return;
                }
                this.media.video_loading.remove(&id);
                let commands = this.media.video_commands.remove(&id).unwrap_or_default();
                if commands.is_empty()
                    || !this.shapes.iter().any(|s| {
                        s.id == id
                            && s.kind == ShapeKind::Video
                            && !this.effective_layer(s.layer, s.board).hidden
                            && s.asset.as_ref().is_some_and(|a| Arc::ptr_eq(a, &expected))
                    })
                {
                    return;
                }
                match opened {
                    Ok((playback, output)) => {
                        let view = cx.new(|cx| VideoPreview::new(playback, output, cx));
                        let controls = cx.new(|cx| VideoControls::new(view.clone(), cx));
                        let mut reported_error = None;
                        let subscription = Rc::new(cx.subscribe(
                            &view,
                            move |this, view, _: &video::PlaybackChanged, cx| {
                                let error = view.read(cx).error().map(str::to_owned);
                                if reported_error == error {
                                    return;
                                }
                                reported_error.clone_from(&error);
                                if let Some(error) = error {
                                    this.media.error = Some(crate::i18n::message(
                                        "media-play-error",
                                        &[("error", error)],
                                    ));
                                    cx.notify();
                                }
                            },
                        ));
                        for command in commands {
                            view.update(cx, |v, cx| v.apply(command, cx));
                        }
                        this.media.videos.insert(
                            id,
                            VideoRuntime {
                                view,
                                controls,
                                _subscription: subscription,
                            },
                        );
                    }
                    Err(error) => {
                        this.media.error = Some(crate::i18n::message(
                            "media-play-error",
                            &[("error", error.to_string())],
                        ))
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn sync_media_visibility(&mut self, cx: &mut Context<Self>) {
        self.media.audios.retain(|id, _| {
            self.model
                .shapes
                .iter()
                .any(|s| s.id == *id && s.kind == ShapeKind::Audio)
        });
        self.media
            .audio_errors
            .retain(|id, _| self.media.audios.contains_key(id));
        for (id, runtime) in &self.media.audios {
            if self
                .layer_info(*id)
                .is_none_or(|(own, parent)| self.effective_layer(own, parent).hidden)
            {
                runtime.update(cx, |player, cx| player.pause(cx));
            }
        }
        self.media.videos.retain(|id, _| {
            self.model
                .shapes
                .iter()
                .any(|s| s.id == *id && s.kind == ShapeKind::Video)
        });
        for (id, runtime) in &self.media.videos {
            if self
                .layer_info(*id)
                .is_none_or(|(own, parent)| self.effective_layer(own, parent).hidden)
            {
                runtime.view.update(cx, |view, cx| view.pause(cx));
            }
        }
    }
}
