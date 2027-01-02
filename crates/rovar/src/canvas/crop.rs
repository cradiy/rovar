use super::interaction::{ViewDelta, split, viewport_events};
use crate::{
    app::App,
    document::Asset,
    inspector::{self, Field},
    ui::{self, center, icon, icons, row},
};
use anyhow::Result;
use rovar_core::{
    geometry::{Point, point},
    image_fill::{Placement, crop::Crop},
    tools::Tool,
};
use rovar_i18n::t;
use solor::{
    Context, Div, Styled, div, layout::Origin, pointer::PointerId, px, style::Cursor, text,
};

pub(super) type State = Crop<Asset>;

pub(crate) fn button(app: App, cx: &mut Context<'_>, field: Option<Field>) -> Div {
    ui::button(cx, app.colors, icons::CROP, 16.)
        .text_color(app.colors.muted)
        .on_click(move |cx| {
            app.paint.dismiss(app, cx)?;
            cx.set(app.menu, None)?;
            cx.update_in_place(app.state, |s| {
                s.cancel_gesture();
                let Some((e, gesture)) = split(s) else { return };
                let crop = if let Some(action) = field.and_then(Field::action) {
                    e.action_crop(action.source, action.trigger, action.index)
                } else {
                    let Some(id) = e.selected_paint_shape().map(|s| s.id).or(e.selected) else {
                        return;
                    };
                    e.layer_crop(id, field.map_or(0, |f| f.index))
                };
                if let Some(crop) = crop {
                    e.tools.choose(Tool::Move);
                    gesture.crop = Some(Box::new(crop));
                }
            })
        })
}

pub(crate) fn finish(app: App, cx: &mut Context<'_>, commit: bool) -> Result<()> {
    cx.focus(app.focus)?;
    cx.update_in_place(app.state, |s| {
        if let Some(crop) = s.gesture.crop.take()
            && commit
            && let Some(e) = s.editor_mut()
        {
            e.commit_crop(&crop);
            s.changed();
        }
    })
}

fn update(app: App, cx: &mut Context<'_>, f: impl FnOnce(&mut State)) -> Result<()> {
    cx.update_in_place(app.state, |s| {
        if let Some(crop) = &mut s.gesture.crop {
            f(crop)
        }
    })
}

fn zoom_input(app: App, cx: &mut Context<'_>) -> Div {
    let initial = cx.signal(None::<Placement>);
    let zoom = app.state.map(|s| {
        s.gesture
            .crop
            .as_ref()
            .map_or(100., |c| (c.image.placement.zoom as f64 * 100.).round())
    });
    let input = inspector::number_input(app, "%", 100., 1600., 1.)
        .accessible_label(t("image-crop"))
        .value(zoom)
        .on_change(move |value, cx| {
            if cx.read(initial)?.is_none() {
                let start = cx
                    .read(app.state)?
                    .gesture
                    .crop
                    .as_ref()
                    .map(|c| c.image.placement);
                cx.set(initial, start)?;
            }
            let placement = *cx.read(initial)?;
            update(app, cx, |crop| {
                if let Some(start) = placement {
                    crop.image.placement = start;
                    crop.zoom(value as f32 / 100. / start.zoom, None);
                }
            })
        })
        .on_commit(move |_, cx| {
            cx.set(initial, None)?;
            cx.focus(app.focus)
        })
        .on_cancel(move |_, cx| {
            if let Some(start) = *cx.read(initial)? {
                update(app, cx, |crop| crop.image.placement = start)?;
                cx.set(initial, None)?;
            }
            cx.focus(app.focus)
        })
        .on_blur(move |cx| {
            cx.set(initial, None)?;
            cx.set(app.typing, false)
        });
    div().w(px(69.)).child(input)
}

fn toolbar(app: App, cx: &mut Context<'_>) -> Div {
    let c = app.colors;
    let size = px(if app.home.mobile() { 44. } else { 30. });
    let adjust = |cx: &mut Context<'_>, glyph: solor::EmbeddedSvg, factor: f32| {
        ui::button(cx, c, glyph, 14.)
            .size(size)
            .on_click(move |cx| {
                cx.focus(app.focus)?;
                update(app, cx, |crop| crop.zoom(factor, None))
            })
    };
    let group = row()
        .bg(c.workspace)
        .rounded(px(8.))
        .child(adjust(cx, icons::MINUS, 1. / 1.1))
        .child(zoom_input(app, cx))
        .child(adjust(cx, icons::PLUS, 1.1));
    let reset = ui::button(cx, c, icons::ROTATE_CCW, 15.)
        .size(size)
        .on_click(move |cx| {
            cx.focus(app.focus)?;
            update(app, cx, |crop| crop.image.placement = Placement::default())
        });
    let mut bar = row()
        .rounded(px(14.))
        .gap(px(8.))
        .p(px(6.))
        .bg(c.panel)
        .border(px(1.))
        .border_color(c.border)
        .text_color(c.muted)
        .child(ui::hint(
            t("image-crop-hint"),
            center()
                .size(px(30.))
                .rounded(px(8.))
                .bg(c.selected)
                .child(icon(icons::CROP, 16.).text_color(c.accent)),
        ))
        .child(group)
        .child(ui::hint(t("image-crop-reset"), reset))
        .child(div().w(px(1.)).h(px(16.)).bg(c.border));
    for (label, commit) in [("cancel", false), ("done", true)] {
        let hover = cx.signal(false);
        bar = bar.child(
            center()
                .h(size)
                .px(px(10.))
                .rounded(px(8.))
                .gap(px(5.))
                .cursor_pointer()
                .on_hover(move |v, cx| cx.set(hover, v))
                .bg(hover.map(move |over| {
                    if commit {
                        c.accent
                    } else if *over {
                        c.hover
                    } else {
                        solor::rgba(0)
                    }
                }))
                .when(commit, |el| {
                    el.text_color(c.on_accent).child(icon(icons::CHECK, 14.))
                })
                .child(text(t(label)))
                .on_click(move |cx| finish(app, cx, commit)),
        );
    }
    center()
        .absolute()
        .bottom(px(28.))
        .inset_x(px(0.))
        .pointer_events(solor::style::PointerEvents::None)
        .child(bar)
}

#[derive(Clone, Copy, PartialEq)]
struct Pan {
    pointer: PointerId,
    start: Point,
    placement: Placement,
}

pub(crate) fn overlay(app: App, cx: &mut Context<'_>) -> Div {
    let pan = cx.signal(None::<Pan>);
    let world = move |cx: &Context<'_>, pos: Origin| -> Result<Point> {
        let screen = point(pos.x.get(), pos.y.get());
        Ok(cx
            .read(app.state)?
            .editor()
            .map_or(screen, |e| e.view.unproject(screen)))
    };
    let surface = div()
        .absolute()
        .inset(px(0.))
        .cursor(pan.map(|p| {
            if p.is_some() {
                Cursor::Grabbing
            } else {
                Cursor::Grab
            }
        }))
        .on_pointer_down(move |event, cx| {
            if !event.is_primary_action() {
                return Ok(());
            }
            cx.focus(app.focus)?;
            let start = world(cx, event.content_position())?;
            let Some(crop) = cx.read(app.state)?.gesture.crop.as_ref() else {
                return Ok(());
            };
            if crop.contains(start) {
                let placement = crop.image.placement;
                cx.capture_pointer();
                cx.set(
                    pan,
                    Some(Pan {
                        pointer: event.pointer_id(),
                        start,
                        placement,
                    }),
                )?;
            }
            Ok(())
        })
        .on_pointer_move(move |event, cx| {
            if let Some(drag) = *cx.read(pan)?
                && drag.pointer == event.pointer_id()
            {
                let delta = world(cx, event.content_position())? - drag.start;
                update(app, cx, |crop| crop.pan(drag.placement, delta))?;
            }
            Ok(())
        })
        .on_pointer_up(move |event, cx| {
            if cx
                .read(pan)?
                .is_some_and(|drag| drag.pointer == event.pointer_id())
            {
                cx.set(pan, None)?;
            }
            Ok(())
        })
        .on_pointer_cancel(move |pointer, cx| {
            if let Some(drag) = *cx.read(pan)?
                && drag.pointer == pointer
            {
                update(app, cx, |crop| crop.image.placement = drag.placement)?;
                cx.set(pan, None)?;
            }
            Ok(())
        });
    let surface = viewport_events(surface, move |pointer, delta, cx| {
        let (factor, shift) = match delta {
            ViewDelta::Scroll(delta) => ((delta.y * 0.004).exp(), Point::default()),
            ViewDelta::Pinch { scale, pan } => (scale, pan),
        };
        if cx.read(pan)?.is_none() && (factor != 1. || shift != Point::default()) {
            let anchor = world(cx, pointer.content_position())?;
            let shift = shift / cx.read(app.state)?.editor().map_or(1., |e| e.view.zoom);
            update(app, cx, |crop| {
                crop.zoom(factor, Some(anchor - shift));
                if shift != Point::default() {
                    crop.pan(crop.image.placement, shift);
                }
            })?;
        }
        Ok(())
    });
    div()
        .absolute()
        .inset(px(0.))
        .child(surface)
        .child(toolbar(app, cx))
}
