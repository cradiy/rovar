use super::{App, Canvas, button, field, heading, properties::selected, row, segment, show};
use crate::{document::Asset, layers};
use rovar_core::presentation::{Action, Interaction, ScrollAxis, Trigger};
use rovar_i18n::t;
use solor::{Context, Div, SharedString, Signal, Styled, component, div, px, text};
use solor_widgets::{Select, SelectOption};
use std::hash::{DefaultHasher, Hash, Hasher};

fn scroll_container(e: &Canvas) -> bool {
    selected(e)
        .is_some_and(|id| e.hierarchy.layouts.contains_key(&id) || e.board_by_id(id).is_some())
}

fn edit(e: &mut Canvas, f: impl FnOnce(&mut Interaction<Asset>)) {
    let Some(id) = selected(e).filter(|&id| e.layer_editable(id)) else {
        return;
    };
    let before = e.snapshot_hierarchy();
    let item = e.hierarchy.interactions.entry(id).or_default();
    f(item);
    if item.is_empty() {
        e.hierarchy.interactions.remove(&id);
    }
    e.history.borrow_mut().record(vec![before], None);
}

fn description(e: &Canvas, action: &Action<Asset>) -> String {
    let (name, target) = match action {
        Action::Navigate { target } => ("prototype-navigate", Some(*target)),
        Action::SetProperty { target, property } => (property.key(), Some(*target)),
        Action::OpenOverlay { target, .. } => ("prototype-open-overlay", Some(*target)),
        Action::ScrollTo { target } => ("prototype-scroll-to", Some(*target)),
        Action::ChangeVariant { .. } => ("prototype-variant-action", None),
        Action::CloseOverlay => ("prototype-close-overlay", None),
        Action::Back => ("prototype-back", None),
        Action::Media { target, .. } => ("prototype-media-control", Some(*target)),
        Action::Multiple { .. } => ("prototype-actions", None),
    };
    target.map_or_else(
        || t(name).to_owned(),
        |id| format!("{} · {}", t(name), layers::label(e, id)),
    )
}

fn add_action(app: App, cx: &mut Context<'_>, trigger: Signal<Trigger>) -> Select {
    let mut add = vec![
        SelectOption::new("back", t("prototype-back")),
        SelectOption::new("close", t("prototype-close-overlay")),
    ];
    if let Some(e) = cx.read(app.state).ok().and_then(|s| s.editor()) {
        for board in &e.boards {
            for (name, key) in [
                ("go", "prototype-navigate"),
                ("show", "prototype-open-overlay"),
            ] {
                add.push(SelectOption::new(
                    format!("{name}-{}", board.id),
                    format!("{} · {}", t(key), board.name),
                ));
            }
        }
    }
    field::select(app, None::<SharedString>, add)
        .placeholder(format!("＋  {}", t("prototype-add-action")))
        .on_change(move |value, cx| {
            let trigger = *cx.read(trigger)?;
            app.edit(cx, |e| {
                let action = match value.as_str() {
                    "back" => Action::Back,
                    "close" => Action::CloseOverlay,
                    raw => {
                        let Some((kind, target)) = raw.split_once('-') else {
                            return;
                        };
                        let Ok(target) = target.parse::<usize>() else {
                            return;
                        };
                        if e.board_by_id(target).is_none() {
                            return;
                        }
                        if kind == "go" {
                            Action::Navigate { target }
                        } else {
                            Action::OpenOverlay {
                                target,
                                settings: Default::default(),
                            }
                        }
                    }
                };
                edit(e, |item| {
                    let mut actions = item
                        .get(trigger)
                        .map(Action::into_steps)
                        .unwrap_or_default();
                    actions.push(action);
                    item.set(trigger, Action::from_steps(actions));
                });
            })
        })
}

fn actions(app: App, cx: &mut Context<'_>, frames: Signal<u64>) -> Div {
    let c = app.colors;
    let hover = cx.signal(false);
    let click = hover.derived(cx, |v| !*v).expect("click");
    let trigger = hover
        .derived(cx, |v| if *v { Trigger::Hover } else { Trigger::Click })
        .expect("trigger");
    let current =
        move |e: &Canvas, trigger| e.hierarchy.interactions.get(&selected(e)?)?.get(trigger);
    let count = cx
        .derived(move |r| {
            Ok(r.read(app.state)?
                .editor()
                .and_then(|e| current(e, *r.read(trigger).ok()?))
                .map_or(0, |a| a.steps().len()))
        })
        .expect("action count");
    div()
        .items_stretch()
        .gap(px(14.))
        .mt(px(12.))
        .pt(px(12.))
        .border_t(px(1.))
        .border_color(c.border)
        .child(
            text(app.state.map(|s| {
                SharedString::from(
                    s.editor()
                        .and_then(|e| Some(layers::label(e, selected(e)?)))
                        .unwrap_or_default(),
                )
            }))
            .font_weight(600)
            .truncate(),
        )
        .child(
            row()
                .bg(c.workspace)
                .p(px(3.))
                .rounded(px(10.))
                .child(
                    segment(cx, c, click, "", t("prototype-click"))
                        .on_click(move |cx| cx.set(hover, false)),
                )
                .child(
                    segment(cx, c, hover, "", t("prototype-hover"))
                        .on_click(move |cx| cx.set(hover, true)),
                ),
        )
        .child(
            heading("prototype-actions")
                .child(text(count.map(|n| SharedString::from(n.to_string()))).text_color(c.muted)),
        )
        .child(div().items_stretch().keyed_children(count, move |i| {
            component(move |cx| {
                let label = cx
                    .derived(move |r| {
                        let trigger = *r.read(trigger)?;
                        let value = r.read(app.state)?.editor().and_then(|e| {
                            Some(description(e, current(e, trigger)?.steps().get(i)?))
                        });
                        Ok(SharedString::from(value.unwrap_or_default()))
                    })
                    .expect("action summary");
                row()
                    .gap(px(6.))
                    .h(px(36.))
                    .border_b(px(1.))
                    .border_color(c.border)
                    .child(text(label).flex_1().truncate())
                    .child(button(cx, c, "minus", 14.).on_click(move |cx| {
                        let trigger = *cx.read(trigger)?;
                        app.edit(cx, |e| {
                            edit(e, |item| {
                                if let Some(action) = item.get(trigger) {
                                    let mut actions = action.into_steps();
                                    if i < actions.len() {
                                        actions.remove(i);
                                        item.set(trigger, Action::from_steps(actions));
                                    }
                                }
                            })
                        })
                    }))
            })
        }))
        .child_match(frames, move |_| {
            Some(component(move |cx| add_action(app, cx, trigger)))
        })
}

fn starting_frame(app: App, cx: &mut Context<'_>) -> Select {
    let mut frames = vec![SelectOption::new("auto", t("prototype-auto"))];
    if let Some(e) = cx.read(app.state).ok().and_then(|s| s.editor()) {
        frames.extend(
            e.boards
                .iter()
                .map(|b| SelectOption::new(b.id.to_string(), b.name.clone())),
        );
    }
    let current = app.state.map(|s| {
        Some(SharedString::from(
            s.editor()
                .and_then(|e| e.hierarchy.start)
                .map_or_else(|| "auto".into(), |id| id.to_string()),
        ))
    });
    field::select(app, current, frames).on_change(move |value, cx| {
        app.edit(cx, |e| {
            let frame = value
                .as_str()
                .parse::<usize>()
                .ok()
                .filter(|id| e.board_by_id(*id).is_some());
            if e.hierarchy.start != frame {
                let before = e.snapshot_hierarchy();
                e.hierarchy.start = frame;
                e.history.borrow_mut().record(vec![before], None);
            }
        })
    })
}

pub fn view(app: App, cx: &mut Context<'_>) -> Div {
    let c = app.colors;
    // Select owns its options. Rebuild only the two menus when their choices change.
    let frames = app
        .state
        .derived(cx, |s| {
            let mut key = DefaultHasher::new();
            if let Some(e) = s.editor() {
                for board in &e.boards {
                    (board.id, &board.name).hash(&mut key);
                }
            }
            key.finish()
        })
        .expect("prototype frame choices");
    let mut body = div()
        .items_stretch()
        .gap(px(14.))
        .mt(px(8.))
        .pt(px(14.))
        .border_t(px(1.))
        .border_color(c.border)
        .child(heading("prototype-behavior"));
    let axes = [
        ("prototype-scroll-none", ScrollAxis::None),
        ("prototype-scroll-vertical", ScrollAxis::Vertical),
        ("prototype-scroll-horizontal", ScrollAxis::Horizontal),
        ("prototype-scroll-both", ScrollAxis::Both),
    ];
    let current = app.state.map(move |s| {
        let axis = s
            .editor()
            .and_then(|e| e.hierarchy.interactions.get(&selected(e)?))
            .map_or(ScrollAxis::None, |i| i.scroll);
        axes.iter()
            .find(|(_, a)| *a == axis)
            .map(|(key, _)| SharedString::from(*key))
    });
    let axis = field::select(
        app,
        current,
        axes.map(|(key, _)| SelectOption::new(key, t(key))),
    )
    .on_change(move |value, cx| {
        if cx.read(app.state)?.editor().is_some_and(scroll_container)
            && let Some((_, axis)) = axes.into_iter().find(|(key, _)| *key == value.as_str())
        {
            app.edit(cx, |e| edit(e, |item| item.scroll = axis))?;
        }
        Ok(())
    });
    body = body.child(
        row()
            .display(
                app.state
                    .map(|s| show(s.editor().is_some_and(scroll_container))),
            )
            .gap(px(10.))
            .child(text(t("prototype-scroll")).text_color(c.muted))
            .child(div().flex_1().child(axis)),
    );
    for (fixed, key) in [(true, "prototype-fixed"), (false, "prototype-pass-through")] {
        let enabled = app
            .state
            .derived(cx, move |s| {
                s.editor()
                    .and_then(|e| e.hierarchy.interactions.get(&selected(e)?))
                    .is_some_and(|item| if fixed { item.fixed } else { item.pass_through })
            })
            .expect("prototype behavior");
        body = body.child(field::toggle(app, t(key), enabled, move |v, cx| {
            app.edit(cx, |e| {
                edit(e, |item| {
                    if fixed {
                        item.fixed = v
                    } else {
                        item.pass_through = v
                    }
                })
            })
        }));
    }
    let selected = app
        .state
        .derived(cx, |s| s.editor().and_then(selected).is_some())
        .expect("source");
    div()
        .items_stretch()
        .flex_1()
        .overflow_y_scroll()
        .gap(px(12.))
        .px(px(8.))
        .py(px(6.))
        .child(text(t("prototype-start")).text_color(c.muted))
        .child_match(frames, move |_| {
            Some(component(move |cx| starting_frame(app, cx)))
        })
        .child(
            div()
                .items_stretch()
                .gap(px(12.))
                .display(selected.map(|v| show(*v)))
                .child(actions(app, cx, frames))
                .child(body),
        )
}
