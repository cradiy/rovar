use super::{App, Canvas, Field, Source, button, field, heading, paints, row, section, show};
use rovar_core::{
    effects::{Effect, EffectKind as Kind, MAX_EFFECTS, MAX_OFFSET, MAX_RADIUS, supports_backdrop},
    paint::{FillMode, Stroke},
    property::Property,
};
use rovar_i18n::t;
use solor::{Context, Div, SharedString, Signal, Styled, component, div, px, text};
use solor_widgets::SelectOption;
use std::collections::BTreeSet;

pub(super) fn get(e: &Canvas, index: usize) -> Option<&Effect> {
    e.shared_effects(&e.appearance_targets()).get(index)
}

pub(super) fn edit(e: &mut Canvas, index: usize, change: impl Fn(&mut Effect)) {
    e.edit_effect_stack(index, None, |effects, i| {
        if let Some(effect) = effects.get_mut(i) {
            change(effect);
        }
    });
}

#[derive(Clone, PartialEq)]
struct Selection {
    targets: BTreeSet<usize>,
    page: String,
    batch: bool,
    layer_blur: bool,
    background: bool,
}

impl Selection {
    fn read(e: &Canvas) -> Option<Self> {
        let targets = e.appearance_targets();
        if targets.is_empty() {
            return None;
        }
        let index = e.scene_index();
        let board = |id: &usize| index.boards.contains_key(id);
        let layer_blur = !targets.iter().any(board);
        let background = targets.iter().all(|id| {
            board(id)
                || index
                    .shapes
                    .get(id)
                    .is_some_and(|&i| supports_backdrop(&e.shapes[i]))
        });
        let batch = !e.multi_selection.is_empty()
            && targets.iter().any(|id| {
                index
                    .shapes
                    .get(id)
                    .is_some_and(|&i| !e.shapes[i].kind.is_asset())
            });
        Some(Self {
            targets,
            page: e.pages.active.clone(),
            batch,
            layer_blur,
            background,
        })
    }
}

pub(super) fn controls(app: App, cx: &mut Context<'_>) -> Div {
    let selected = app
        .state
        .derived(cx, |s| s.editor().and_then(Selection::read))
        .expect("effect selection");
    div()
        .items_stretch()
        .flex_shrink(0.)
        .gap(px(8.))
        .display(selected.map(|s| show(s.is_some())))
        .child_match(selected, move |s| {
            let selection = s.as_ref()?;
            let (batch, layer, backdrop) =
                (selection.batch, selection.layer_blur, selection.background);
            Some(component(move |cx| {
                div()
                    .items_stretch()
                    .gap(px(8.))
                    .when(batch, |d| d.child(batch_stroke(app, cx)))
                    .child(stack(app, cx, layer, backdrop))
            }))
        })
}

fn stack(app: App, cx: &mut Context<'_>, layer: bool, backdrop: bool) -> Div {
    let c = app.colors;
    let expanded = cx.signal(None);
    let sizes = app
        .state
        .derived(cx, |s| {
            let Some(e) = s.editor() else { return (0, 0) };
            let ids = e.appearance_targets();
            let max = ids
                .iter()
                .filter_map(|id| e.hierarchy.effects.get(id).map(Vec::len))
                .max()
                .unwrap_or_default();
            (e.shared_effects(&ids).len(), max)
        })
        .expect("effect count");
    let count = sizes.derived(cx, |s| s.0).expect("common effects");
    section(app)
        .gap(px(6.))
        .child(
            row().h(px(30.)).child(heading("effects").flex_1()).child(
                button(cx, c, "plus", 15.)
                    .text_color(c.muted)
                    .size(px(26.))
                    .display(sizes.map(|s| show(s.1 < MAX_EFFECTS)))
                    .on_click(move |cx| {
                        cx.focus(app.focus)?;
                        let index = *cx.read(count)?;
                        app.edit(cx, move |e| {
                            e.edit_effect_stack(index, None, |v, _| {
                                if v.len() < MAX_EFFECTS {
                                    v.push(Effect::default());
                                }
                            });
                        })?;
                        cx.set(expanded, Some(index))
                    }),
            ),
        )
        .child(
            text(t("effects-mixed"))
                .text_color(c.muted)
                .display(sizes.map(|s| show(s.1 > s.0))),
        )
        .keyed_children(count, move |i| {
            component(move |cx| effect_row(app, cx, i, expanded, layer, backdrop))
        })
}

fn label(kind: Kind) -> &'static str {
    match kind {
        Kind::Drop => "effect-drop-shadow",
        Kind::Inner => "effect-inner-shadow",
        Kind::Blur => "effect-layer-blur",
        Kind::Background => "effect-background-blur",
        Kind::Glow => "effect-contour-glow",
    }
}

fn effect_row(
    app: App,
    cx: &mut Context<'_>,
    i: usize,
    expanded: Signal<Option<usize>>,
    layer: bool,
    backdrop: bool,
) -> Div {
    let c = app.colors;
    let kind = app
        .state
        .derived(cx, move |s| {
            s.editor().and_then(|e| get(e, i)).map(Kind::of)
        })
        .expect("effect kind");
    let eye = app
        .state
        .derived(cx, move |s| {
            if s.editor()
                .and_then(|e| get(e, i))
                .is_some_and(Effect::enabled)
            {
                "eye"
            } else {
                "eye-off"
            }
        })
        .expect("effect visibility");
    let disclosure = expanded
        .derived(cx, move |&v| {
            if v == Some(i) {
                "chevron-down"
            } else {
                "chevron-right"
            }
        })
        .expect("disclosure");
    let options = [
        Kind::Drop,
        Kind::Inner,
        Kind::Blur,
        Kind::Background,
        Kind::Glow,
    ]
    .into_iter()
    .filter(move |k| (*k != Kind::Blur || layer) && (*k != Kind::Background || backdrop));
    let value = kind.map(|kind| kind.map(|k| SharedString::from(label(k))));
    let selector = field::plain_select(
        app,
        value,
        options
            .clone()
            .map(|k| SelectOption::new(label(k), t(label(k)))),
    )
    .on_change(move |v, cx| {
        if let Some(next) = options.clone().find(|&k| v.as_str() == label(k))
            && *cx.read(kind)? != Some(next)
        {
            app.edit(cx, |e| edit(e, i, |effect| *effect = next.convert(effect)))?;
        }
        cx.focus(app.focus)
    });
    let details = cx
        .derived(move |r| {
            Ok(if *r.read(expanded)? == Some(i) {
                *r.read(kind)?
            } else {
                None
            })
        })
        .expect("expanded effect");
    div()
        .items_stretch()
        .flex_shrink(0.)
        .child(
            row()
                .gap(px(4.))
                .child(
                    button(cx, c, disclosure, 14.)
                        .size(px(26.))
                        .text_color(c.muted)
                        .on_click(move |cx| {
                            cx.focus(app.focus)?;
                            cx.update(expanded, |v| *v = (*v != Some(i)).then_some(i))
                        }),
                )
                .child(div().flex_1().min_w(px(0.)).child(selector))
                .child(
                    button(cx, c, eye, 15.)
                        .size(px(26.))
                        .text_color(c.muted)
                        .on_click(move |cx| {
                            cx.focus(app.focus)?;
                            app.edit(cx, |e| edit(e, i, Effect::toggle))
                        }),
                )
                .child(
                    button(cx, c, "minus", 15.)
                        .size(px(26.))
                        .text_color(c.muted)
                        .on_click(move |cx| {
                            cx.focus(app.focus)?;
                            cx.update(expanded, |open| {
                                *open = open.filter(|&v| v != i).map(|v| v - usize::from(v > i))
                            })?;
                            app.edit(cx, |e| {
                                e.edit_effect_stack(i, None, |effects, k| {
                                    if k < effects.len() {
                                        effects.remove(k);
                                    }
                                });
                            })
                        }),
                ),
        )
        .child_when_some(details, move |&kind| fields(app, i, kind))
}

fn fields(app: App, i: usize, kind: Kind) -> Div {
    let number = move |n, label: &'static str, min: f32, max: f32| {
        row().flex_1().min_w(px(0.)).child(component(move |cx| {
            let input = field::number_input(app, label, min, max, 1.);
            let input = field::bind_number(
                app,
                field::Target::Effect(i, n),
                None,
                input,
                move |e| get(e, i)?.number(n),
                move |e, v| edit(e, i, |effect| effect.set_number(n, v)),
            );
            field::frame(app, cx).flex_1().child(input)
        }))
    };
    let panel = div().items_stretch().pt(px(8.)).gap(px(8.));
    let blur = || number(2, t("effect-blur"), 0., MAX_RADIUS);
    let panel = match kind {
        Kind::Blur | Kind::Background => return panel.child(blur()),
        Kind::Drop | Kind::Inner => panel
            .child(
                row()
                    .gap(px(6.))
                    .child(number(0, "X", -MAX_OFFSET, MAX_OFFSET))
                    .child(number(1, "Y", -MAX_OFFSET, MAX_OFFSET)),
            )
            .child(row().gap(px(6.)).child(blur()).child(number(
                3,
                t("effect-spread"),
                -MAX_RADIUS,
                MAX_RADIUS,
            ))),
        Kind::Glow => panel
            .child(
                row()
                    .gap(px(6.))
                    .child(number(2, t("glow-radius"), 0., MAX_RADIUS))
                    .child(number(1, t("glow-edge"), 0., MAX_RADIUS)),
            )
            .child(number(0, t("glow-intensity"), 0., 400.))
            .child(number(3, t("glow-threshold"), 0.1, 99.9)),
    };
    panel.child(row().child(paints::solid_values(
        app,
        Field {
            source: Source::Effect,
            ..Field::layer(false, i)
        },
    )))
}

pub(super) fn stroke(e: &Canvas) -> Option<&Stroke> {
    e.batch_stroke_targets(&e.appearance_targets()).1
}

pub(super) fn edit_stroke(e: &mut Canvas, change: impl Fn(&mut Stroke)) {
    e.edit_strokes(&e.appearance_targets(), |s| {
        change(s.stroke_layers.last_mut().unwrap_or(&mut s.stroke))
    });
}

fn batch_stroke(app: App, cx: &mut Context<'_>) -> Div {
    let c = app.colors;
    let common = app
        .state
        .derived(cx, |s| {
            s.editor()
                .and_then(stroke)
                .map(|s| s.fill_mode == FillMode::Solid)
        })
        .expect("shared stroke");
    let eye = app
        .state
        .derived(cx, |s| {
            if s.editor().and_then(stroke).is_some_and(|s| s.hidden) {
                "eye-off"
            } else {
                "eye"
            }
        })
        .expect("stroke visibility");
    let target = Field {
        source: Source::BatchStroke,
        ..Field::layer(true, 0)
    };
    section(app)
        .child(
            row()
                .h(px(30.))
                .gap(px(2.))
                .child(heading("stroke").flex_1())
                .child(
                    button(cx, c, eye, 15.)
                        .size(px(26.))
                        .text_color(c.muted)
                        .display(common.map(|v| show(v.is_some())))
                        .on_click(move |cx| {
                            cx.focus(app.focus)?;
                            app.edit(cx, |e| edit_stroke(e, |s| s.hidden = !s.hidden))
                        }),
                )
                .child(
                    button(cx, c, "minus", 15.)
                        .size(px(26.))
                        .text_color(c.muted)
                        .display(common.map(|v| show(v.is_some())))
                        .on_click(move |cx| {
                            cx.focus(app.focus)?;
                            app.edit(cx, |e| {
                                e.edit_strokes(&e.appearance_targets(), |s| {
                                    s.remove_paint(true, s.stroke_layers.len())
                                });
                            })
                        }),
                )
                .child(
                    button(cx, c, "plus", 15.)
                        .size(px(26.))
                        .text_color(c.muted)
                        .on_click(move |cx| {
                            cx.focus(app.focus)?;
                            app.edit(cx, |e| {
                                e.edit_strokes(&e.appearance_targets(), |s| {
                                    s.add_paint(true);
                                });
                            })
                        }),
                ),
        )
        .child_when_some(common, move |&solid| {
            let color = if solid {
                paints::solid_values(app, target)
            } else {
                row()
                    .flex_1()
                    .child(paints::swatch(app, target, false).w_full())
            };
            div()
                .items_stretch()
                .gap(px(8.))
                .child(row().child(color))
                .child(row().child(field::number(
                    app,
                    target.with(Property::StrokeWidth),
                    t("stroke-width-short"),
                )))
        })
}
