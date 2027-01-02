use super::{App, Field, field};
use crate::{
    document::Asset,
    media,
    ui::{alpha, center, icon, icons, row, segment},
};
use anyhow::Result;
use rovar_core::{
    geometry::Rect,
    image_fill::{ImageFill, ImageFit},
    paint::FillMode,
};
use rovar_i18n::t;
use solor::{Context, Div, PaintContext, Signal, Styled, checkerboard, div, px, text};

pub(in crate::inspector) fn preview(
    app: App,
    field: Field,
    cx: &mut PaintContext<'_>,
) -> Result<()> {
    let Some(paint) = cx.read(app.state)?.editor().and_then(|e| field.paint(e)) else {
        return Ok(());
    };
    if paint.mode == FillMode::Image
        && let Some(fill) = paint.image
    {
        let rect = Rect {
            x: 0.,
            y: 0.,
            width: cx.size.width.get(),
            height: cx.size.height.get(),
        };
        cx.read(app.images)?
            .paint_fill(cx, fill, rect, paint.opacity)?;
    }
    Ok(())
}

fn import(app: App, field: Field, loading: Signal<bool>, cx: &mut Context<'_>) -> Result<()> {
    let studio = cx.read(app.state)?;
    let (Some(page), Some(editor)) = (studio.editing_page(), studio.editor()) else {
        return Ok(());
    };
    let owners = editor.selected_uids();
    let revision = editor.history.borrow().revision();
    cx.set(loading, true)?;
    cx.spawn(move |cx| async move {
        let result = media::choose_image(t("image-background-choose")).await;
        cx.set(loading, false)?;
        match result {
            Ok(Some(asset)) => cx.update_in_place(app.state, move |s| {
                if s.editing_page().as_ref() != Some(&page) {
                    return;
                }
                let Some(e) = s.editor_mut() else { return };
                if e.history.borrow().revision() != revision
                    || e.selected_uids() != owners
                    || !field.paint(e).is_some_and(|p| p.mode == FillMode::Image)
                {
                    return;
                }
                let replace = |fill: &mut ImageFill<Asset>| {
                    fill.asset = Some(asset.clone());
                    fill.placement = Default::default();
                };
                field.edit(
                    e,
                    |s| replace(&mut s.image_fill),
                    |b| replace(&mut b.image_fill),
                );
                s.changed();
            })?,
            Ok(None) => {}
            Err(error) => cx.set(app.error, crate::ui::error("image-background-error", error))?,
        }
        Ok(())
    });
    Ok(())
}

pub(super) fn view(app: App, cx: &mut Context<'_>, field: Field) -> Div {
    let c = app.colors;
    let loading = cx.signal(false);
    let caption = cx
        .derived(move |r| {
            let has_image = r
                .read(app.state)?
                .editor()
                .and_then(|e| field.paint(e))
                .and_then(|p| p.image)
                .is_some_and(|i| i.asset.is_some());
            Ok(solor::SharedString::from(t(if *r.read(loading)? {
                "loading"
            } else if has_image {
                "image-replace"
            } else {
                "image-choose"
            })))
        })
        .expect("image import label");
    let mut modes = row().gap(px(6.));
    for (fit, label) in [(ImageFit::Cover, "fill"), (ImageFit::Contain, "image-fit")] {
        let active = app
            .state
            .derived(cx, move |s| {
                s.editor()
                    .and_then(|e| field.paint(e))
                    .and_then(|p| p.image)
                    .is_some_and(|i| i.fit == fit)
            })
            .expect("image fit");
        modes = modes.child(segment(cx, c, active, None, t(label)).on_click(move |cx| {
            app.edit(cx, |e| {
                field.edit(e, |s| s.image_fill.fit = fit, |b| b.image_fill.fit = fit)
            })
        }));
    }
    let crop = crate::canvas::crop::button(app, cx, Some(field)).display(app.state.map(move |s| {
        crate::ui::show(
            s.editor()
                .and_then(|e| field.paint(e))
                .and_then(|p| p.image)
                .is_some_and(|image| image.asset.is_some()),
        )
    }));
    div()
        .items_stretch()
        .gap(px(12.))
        .child(modes)
        .child(
            div()
                .h(px(168.))
                .rounded(px(6.))
                .overflow_hidden()
                .bg(checkerboard(alpha(c.text, 42), px(8.)).expect("checkerboard"))
                .child(
                    div()
                        .w_full()
                        .h_full()
                        .paint(move |cx| preview(app, field, cx)),
                ),
        )
        .child(
            row()
                .gap(px(6.))
                .child(
                    center()
                        .flex_1()
                        .gap(px(6.))
                        .h(px(32.))
                        .rounded(px(6.))
                        .bg(c.selected)
                        .cursor_pointer()
                        .disabled(loading)
                        .child(icon(icons::IMAGE, 16.))
                        .child(text(caption))
                        .on_click(move |cx| import(app, field, loading, cx)),
                )
                .child(crop),
        )
        .child(row().child(field::number(app, field.alpha(), t("opacity"))))
}
