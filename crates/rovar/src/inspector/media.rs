use super::{App, button, heading, icons, row, section, selected, ui};
use crate::{
    app::Studio,
    canvas::render::{origin, size},
    document::Asset,
    media::{Status, Surface},
};
use anyhow::Result;
use rovar_core::{
    geometry::{Rect, point},
    presentation::MediaCommand,
    shape::ShapeKind,
};
use rovar_i18n::t;
use solor::{Context, Div, SharedString, Signal, Styled, component, div, px, text};
use solor_widgets::{Slider, SliderRange};
use std::time::Duration;

pub(super) fn selected_asset(studio: &Studio) -> Option<(usize, Asset)> {
    let e = studio.editor()?;
    let shape = e.selected_shape()?;
    (selected(e) == Some(shape.id)).then_some((shape.id, shape.asset.clone()?))
}

fn command(app: App, cx: &mut Context<'_>, id: usize, command: MediaCommand) -> Result<()> {
    cx.focus(app.focus)?;
    cx.update_in_place(app.state, |s| {
        if let Some((current, asset)) = selected_asset(s)
            && current == id
        {
            s.playback.editor_command(id, &asset, command);
        }
    })
}

fn seek_bar(app: App, id: usize, current: Signal<Option<Status>>) -> Div {
    let stamp = |d: Duration| format!("{}:{:02}", d.as_secs() / 60, d.as_secs() % 60);
    let c = app.colors;
    let progress = current.map(|s| {
        let s = s.unwrap_or_default();
        s.duration
            .filter(|d| !d.is_zero())
            .map_or(0., |d| s.position.div_duration_f64(d).min(1.))
    });
    let slider = Slider::new(progress)
        .range(SliderRange::new(0., 1., None).expect("playback duration"))
        .disabled(current.map(|s| !s.is_some_and(|s| s.seekable && s.duration.is_some())))
        .accessible_label(t("prototype-media-seek"))
        .transition_duration(Duration::ZERO)
        .style_with(move |style, _| {
            style.height = px(16.).into();
            style.track_height = px(4.);
            style.thumb_width = px(10.);
            style.thumb_height = px(10.);
            style.thumb_radius = px(5.);
            style.track_bg = c.border.into();
            style.fill_bg = c.accent.into();
            style.thumb_bg = c.accent.into();
        })
        .w_full()
        .on_change(move |ratio, cx| {
            if let Some(duration) = cx.read(current)?.and_then(|s| s.duration) {
                cx.read(app.state)?
                    .playback
                    .seek(id, duration.mul_f64(ratio));
            }
            Ok(())
        });
    div().items_stretch().gap(px(4.)).child(slider).child(
        row()
            .justify_between()
            .text_color(c.muted)
            .text_size(px(11.))
            .child(text(current.map(move |s| {
                SharedString::from(stamp(s.unwrap_or_default().position))
            })))
            .child(text(current.map(move |s| {
                SharedString::from(
                    s.and_then(|s| s.duration)
                        .map(stamp)
                        .unwrap_or_else(|| "--:--".to_owned()),
                )
            }))),
    )
}

pub(super) fn source(app: App, cx: &mut Context<'_>, id: usize, asset: &Asset) -> Div {
    let kind = asset.kind();
    let c = app.colors;
    let heading_key = match kind {
        ShapeKind::Audio => "audio-source",
        ShapeKind::Video => "video-source",
        ShapeKind::Svg => "svg-source",
        _ => "image-source",
    };
    let name = asset.name();
    let info = if kind == ShapeKind::Audio {
        t("shape-audio").to_owned()
    } else {
        format!("{} × {} px", asset.width, asset.height)
    };
    let asset = asset.clone();
    let preview = div()
        .size(px(40.))
        .flex_shrink(0.)
        .rounded(px(6.))
        .overflow_hidden()
        .bg(solor::checkerboard(c.border, px(4.)).expect("media checkerboard"))
        .paint(move |cx| {
            let scale = 40. / asset.width.max(asset.height).max(1) as f32;
            let width = asset.width as f32 * scale;
            let height = asset.height as f32 * scale;
            let rect = Rect {
                x: (40. - width) * 0.5,
                y: (40. - height) * 0.5,
                width,
                height,
            };
            let media = Surface {
                images: cx.read(app.images)?,
                colors: c,
                playback: None,
            };
            cx.with_clip(origin(point(0., 0.)), size(40., 40.), |cx| {
                media.paint(cx, id, &asset, rect, scale)
            })
        });
    let mut line = row().gap(px(8.)).child(preview).child(
        div()
            .min_w(px(0.))
            .flex_1()
            .gap(px(3.))
            .child(text(name).truncate())
            .child(text(info).text_size(px(11.)).text_color(c.muted).truncate()),
    );
    let body = section(app).child(heading(heading_key));
    if kind == ShapeKind::Image {
        return body.child(line.child(crate::canvas::crop::button(app, cx, None)));
    }
    if !kind.is_playable() {
        return body.child(line);
    }
    let current = cx
        .derived(move |r| {
            let Some((key, status)) = r.read(app.state)?.playback.status(id) else {
                return Ok(None);
            };
            Ok(Some(r.read(status)?.get(&key).copied().unwrap_or(Status {
                loading: true,
                ..Status::default()
            })))
        })
        .expect("playback position");
    let playing = current
        .derived(cx, |s| s.is_some_and(|v| v.playing))
        .expect("playback action");
    let muted = current
        .derived(cx, |s| s.is_some_and(|v| v.muted))
        .expect("mute action");
    let loading = current
        .derived(cx, |s| s.is_some_and(|v| v.loading))
        .expect("loading track");
    let ready = current
        .derived(cx, |s| s.is_some_and(|v| !v.loading))
        .expect("ready track");
    line = line
        .child_match(loading, move |&busy| {
            Some(component(move |cx| {
                if busy {
                    return ui::center()
                        .size(px(30.))
                        .child(ui::spinner(c, t("video-loading")));
                }
                let title = playing.map(|&playing| {
                    SharedString::from(t(if playing {
                        "prototype-media-pause"
                    } else {
                        "play"
                    }))
                });
                ui::center().child(ui::hint(
                    title,
                    button(
                        cx,
                        c,
                        playing.map(|&on| if on { icons::PAUSE } else { icons::PLAY }.name()),
                        16.,
                    )
                    .on_click(move |cx| command(app, cx, id, MediaCommand::Toggle)),
                ))
            }))
        })
        .child(
            ui::center()
                .display(ready.map(|&v| ui::show(v)))
                .child(ui::hint(
                    muted.map(|&muted| {
                        SharedString::from(t(if muted {
                            "prototype-media-unmute"
                        } else {
                            "prototype-media-mute"
                        }))
                    }),
                    button(
                        cx,
                        c,
                        muted.map(|&off| {
                            if off {
                                icons::VOLUME_X
                            } else {
                                icons::VOLUME_2
                            }
                            .name()
                        }),
                        16.,
                    )
                    .on_click(move |cx| {
                        let muted = *cx.read(muted)?;
                        command(
                            app,
                            cx,
                            id,
                            if muted {
                                MediaCommand::Unmute
                            } else {
                                MediaCommand::Mute
                            },
                        )
                    }),
                )),
        );
    body.child(line)
        .child(seek_bar(app, id, current).display(ready.map(|&v| ui::show(v))))
}
