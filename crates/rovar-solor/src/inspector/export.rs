use super::{
    App, Canvas, Menu, alpha, button, center, field, heading, icon, layers, menu_button, row,
    section, show, ui,
};
use crate::export;
use rovar_core::{
    export::{Format, Preset, sanitize_name},
    history::Group,
};
use rovar_i18n::{message, t};
use solor::{
    Context, Div, ImageAsset, ScrollHandle, SharedString, Styled, checkerboard, component, div, px,
    style::ObjectFit, text, text::TextInputState,
};
use solor_widgets::SelectOption;
use std::{collections::BTreeSet, time::Duration};

fn preset(e: &Canvas, i: usize) -> Option<&Preset> {
    e.common_export_presets()?.get(i)
}

pub(super) fn controls(app: App, cx: &mut Context<'_>, scroll: ScrollHandle) -> Div {
    let selection = app
        .state
        .derived(cx, |s| {
            Some((s.editing_page()?, s.editor()?.selection_ids()))
        })
        .expect("export selection");
    div()
        .items_stretch()
        .flex_shrink(0.)
        .child_match(selection, move |selected| {
            let (_, ids) = selected.as_ref()?;
            let ids = ids.clone();
            let scroll = scroll.clone();
            Some(component(move |cx| panel(app, cx, &ids, scroll.clone())))
        })
}

fn panel(app: App, cx: &mut Context<'_>, ids: &BTreeSet<usize>, scroll: ScrollHandle) -> Div {
    let c = app.colors;
    let Some(e) = cx.read(app.state).ok().and_then(|s| s.editor()) else {
        return div();
    };
    let media = e
        .shapes
        .iter()
        .filter(|s| s.kind.is_playable() && ids.contains(&s.id));
    let n = media.clone().count();
    let original = n == ids.len();
    let formats = media
        .filter_map(|shape| shape.asset.as_ref()?.path.extension())
        .collect::<BTreeSet<_>>();
    let media_label = original.then(|| match formats.len() {
        1 => formats.first().unwrap().to_string_lossy().to_uppercase(),
        _ => t("export-original").to_owned(),
    });
    let single = (ids.len() == 1).then(|| *ids.first().unwrap());
    let settings = app
        .state
        .derived(cx, |s| {
            let Some(e) = s.editor() else {
                return (Some(0), false);
            };
            let rows = e.common_export_presets().map(<[_]>::len);
            let any = rows.map_or_else(
                || {
                    e.selection_ids()
                        .iter()
                        .any(|id| e.hierarchy.exports.contains_key(id))
                },
                |len| len > 0,
            );
            (rows, any)
        })
        .expect("export presets");
    let count = settings
        .derived(cx, |state| state.0.unwrap_or_default())
        .expect("preset count");
    let hover = cx.signal(false);
    let below = scroll.clone();
    section(app)
        .child(
            row()
                .h(px(26.))
                .child(heading("export-action").flex_1())
                .child(ui::hint(
                    t("export-add"),
                    button(cx, c, "plus", 15.)
                        .size(px(26.))
                        .text_color(c.muted)
                        .on_click(move |cx| {
                            cx.focus(app.focus)?;
                            app.edit(cx, |e| {
                                e.change_export_presets(None, |v| v.push(Preset::default()));
                            })?;
                            scroll.scroll_to_percent(100.)
                        }),
                )),
        )
        .child(
            text(t("export-mixed"))
                .text_color(c.muted)
                .display(settings.map(|v| show(v.0.is_none()))),
        )
        .keyed_children(count, move |i| {
            let media_label = media_label.clone();
            component(move |cx| preset_row(app, cx, i, media_label.as_deref()))
        })
        .child(
            center()
                .h(px(30.))
                .px(px(10.))
                .rounded(px(6.))
                .border(px(1.))
                .border_color(c.border)
                .display(settings.map(|v| show(v.1)))
                .bg(hover.map(move |active| if *active { c.hover } else { solor::rgba(0) }))
                .cursor_pointer()
                .on_hover(move |over, cx| cx.set(hover, over))
                .on_click(move |cx| export::start(app, cx, None))
                .child(
                    text(app.state.map(move |s| {
                        SharedString::from(if s.tab().is_some_and(|tab| tab.exporting) {
                            t("export-progress").to_owned()
                        } else if let Some(id) = single
                            && let Some(e) = s.editor()
                        {
                            message("export-named", &[("name", layers::label(e, id))])
                        } else {
                            t("export-selection").to_owned()
                        })
                    }))
                    .truncate()
                    .min_w(px(0.)),
                ),
        )
        .when(n > 0 && !original, |d| {
            d.child(
                text(t("export-video-original-note"))
                    .text_size(px(11.))
                    .text_color(c.muted)
                    .display(settings.map(|v| show(v.1))),
            )
        })
        .when(single.is_some() && !original, |d| {
            d.child_match(count.map(|v| *v > 0), move |visible| {
                let scroll = below.clone();
                visible.then(|| component(move |cx| preview_control(app, cx, scroll.clone())))
            })
        })
}

fn preset_row(app: App, cx: &mut Context<'_>, i: usize, media: Option<&str>) -> Div {
    let c = app.colors;
    let mut line = row().gap(px(6.)).h(px(30.));
    if let Some(label) = media {
        line = line.child(
            row()
                .h_full()
                .flex_1()
                .rounded(px(6.))
                .bg(c.input)
                .px(px(10.))
                .child(text(label.to_owned())),
        );
    } else {
        let format = app
            .state
            .derived(cx, move |s| Some(preset(s.editor()?, i)?.format))
            .expect("export format");
        let scale = app.state.map(move |s| {
            Some(SharedString::from(
                preset(s.editor()?, i)?.scale.to_string(),
            ))
        });
        let scale = field::select(
            app,
            scale,
            [1, 2, 3, 4].map(|n| SelectOption::new(n.to_string(), format!("{n}×"))),
        )
        .style_with_cx(|s, _, _| {
            s.height = px(30.);
            Ok(())
        })
        .on_change(move |key, cx| {
            let scale = key.parse::<u32>()?;
            app.edit(cx, |e| {
                e.change_export_presets(None, |v| {
                    if let Some(p) = v.get_mut(i) {
                        p.scale = scale;
                    }
                });
            })
        });
        let formats = [Format::Png, Format::Svg];
        let select = field::select(
            app,
            format.map(|f| f.map(|v| SharedString::from(v.label()))),
            formats.map(|f| SelectOption::new(f.label(), f.label())),
        )
        .style_with_cx(|s, _, _| {
            s.height = px(30.);
            Ok(())
        })
        .on_change(move |key, cx| {
            let Some(f) = formats.into_iter().find(|f| f.label() == key.as_str()) else {
                return Ok(());
            };
            app.edit(cx, |e| {
                e.change_export_presets(None, |v| {
                    if let Some(p) = v.get_mut(i) {
                        p.format = f;
                    }
                });
            })
        });
        line = line
            .child(
                div()
                    .w(px(66.))
                    .flex_shrink(0.)
                    .display(format.map(|f| show(*f == Some(Format::Png))))
                    .child(scale),
            )
            .child(div().flex_1().min_w(px(0.)).child(select));
    }
    let hover = cx.signal(false);
    line.child(menu_button(
        app,
        Menu::Export(i),
        center()
            .size(px(24.))
            .rounded(px(6.))
            .flex_shrink(0.)
            .on_hover(move |v, cx| cx.set(hover, v))
            .bg(hover.map(move |v| if *v { c.hover } else { solor::rgba(0) }))
            .child(text("⋯").text_color(c.muted).text_size(px(16.))),
    ))
    .child(ui::hint(
        t("export-remove"),
        button(cx, c, "minus", 15.)
            .size(px(24.))
            .text_color(c.muted)
            .on_click(move |cx| {
                cx.focus(app.focus)?;
                app.edit(cx, |e| {
                    e.change_export_presets(None, |v| {
                        if i < v.len() {
                            v.remove(i);
                        }
                    });
                })
            }),
    ))
}

pub(crate) fn options(app: App, cx: &mut Context<'_>, i: usize) -> Div {
    let s = cx.read(app.state).expect("editor");
    let Some(e) = s.editor() else { return div() };
    let Some(p) = preset(e, i) else { return div() };
    let group = Group::ExportSuffix(e.selection_ids().into_iter().collect(), i);
    let draft = cx.signal(TextInputState::new(p.suffix.clone()));
    let input = ui::text_input(app, draft)
        .auto_focus(true)
        .on_change(move |_, cx| {
            let value = sanitize_name(cx.read(draft)?.text());
            app.edit(cx, |e| {
                e.change_export_presets(Some(group.clone()), |v| {
                    if let Some(p) = v.get_mut(i) {
                        p.suffix.clone_from(&value)
                    }
                });
            })
        })
        .on_submit(move |_, cx| {
            cx.focus(app.focus)?;
            cx.set(app.menu, None)
        })
        .on_blur(move |cx| {
            if let Some(e) = cx.read(app.state)?.editor() {
                e.history.borrow_mut().break_group();
            }
            cx.set(app.typing, false)
        });
    ui::popup(app.colors)
        .p(px(14.))
        .gap(px(12.))
        .w(px(260.))
        .child(heading("export-options"))
        .child(
            row()
                .gap(px(12.))
                .child(text(t("export-suffix")).text_color(app.colors.muted))
                .child(ui::input_frame(app, cx).flex_1().px(px(8.)).child(input)),
        )
}

fn preview_control(app: App, cx: &mut Context<'_>, scroll: ScrollHandle) -> Div {
    let open = cx.signal(false);
    div()
        .items_stretch()
        .gap(px(8.))
        .child(
            row()
                .h(px(24.))
                .gap(px(6.))
                .cursor_pointer()
                .child(
                    icon(
                        open.map(|v| if *v { "chevron-down" } else { "chevron-right" }),
                        12.,
                    )
                    .text_color(app.colors.muted),
                )
                .child(text(t("export-preview")))
                .on_click(move |cx| {
                    let next = !*cx.read(open)?;
                    cx.set(open, next)?;
                    if next {
                        scroll.scroll_to_percent(100.)?;
                    }
                    Ok(())
                }),
        )
        .child_when(open, move || {
            component(move |cx| {
                let revision = app
                    .state
                    .derived(cx, |s| Some(s.editor()?.history.borrow().revision()))
                    .expect("preview revision");
                div().items_stretch().child_match(revision, move |_| {
                    Some(component(move |cx| preview(app, cx)))
                })
            })
        })
}

fn preview(app: App, cx: &mut Context<'_>) -> Div {
    let c = app.colors;
    let image = cx.signal(None::<ImageAsset>);
    let pending = cx.signal(true);
    let shaper = cx.text_shaper();
    cx.spawn(move |cx| async move {
        solor_io::sleep(Duration::from_millis(150)).await?;
        let jobs = cx.read(app.state, |s| export::jobs(s, &shaper, Some(Format::Png)))?;
        let result =
            crate::storage::work(move || ImageAsset::from_bytes(&jobs?[0].preview()?)).await?;
        match result {
            Ok(bitmap) => cx.update_in_place(image, |old| *old = Some(bitmap))?,
            Err(error) => log::warn!("Could not render export preview: {error:#}"),
        }
        cx.set(pending, false)
    });
    center()
        .h(px(140.))
        .bg(checkerboard(alpha(c.text, 16), px(6.)).expect("checkerboard"))
        .paint(move |cx| {
            if let Some(bitmap) = cx.read(image)? {
                cx.paint_image(Default::default(), cx.size, bitmap, ObjectFit::Contain)?;
            }
            Ok(())
        })
        .child(
            text(pending.map(|p| {
                SharedString::from(t(if *p {
                    "export-preview-loading"
                } else {
                    "export-preview-failed"
                }))
            }))
            .display(image.map(|v| show(v.is_none())))
            .text_color(c.muted),
        )
}
