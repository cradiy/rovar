use super::{App, Canvas, button, field, heading, icon, icons, layers, row, show, ui};
use crate::assets;
use anyhow::Result;
use rovar_core::{document::ComponentSet, editor::Placement, geometry::point};
use rovar_i18n::t;
use solor::{
    Context, Div, Instant, SharedString, Signal, Styled, component, div, keyboard::Key, px, text,
    text::TextInputState,
};
use solor_widgets::SelectOption;
use std::time::Duration;

#[derive(Clone, PartialEq)]
enum Controls {
    Combine,
    Create,
    Set { master: bool, set: ComponentSet },
}

fn controls_for(e: &Canvas) -> Option<Controls> {
    if e.selected_masters().is_some() {
        return Some(Controls::Combine);
    }
    let (root, binding) = e.selected_component()?;
    if !e.layer_editable(root) {
        return None;
    }
    let Some((_, set)) = e.pages.variant_set(&binding.component) else {
        return binding.master.then_some(Controls::Create);
    };
    Some(Controls::Set {
        master: binding.master,
        set: set.clone(),
    })
}

fn add(app: App, cx: &mut Context<'_>) -> Result<()> {
    layers::edit(app, cx, |e, _| {
        let Some((root, binding)) = e.selected_component() else {
            return Ok(false);
        };
        if !binding.master || !e.layer_editable(root) {
            return Ok(false);
        }
        let Some(rect) = e.world_rect(root) else {
            return Ok(false);
        };
        let id = binding.component.clone();
        e.insert_component(
            Placement::Variant(&id),
            point(rect.x + rect.width + 40., rect.y),
        )?;
        Ok(true)
    })?;
    app.show_assets(cx, false)
}

fn rename(app: App, cx: &mut Context<'_>, renaming: Signal<Option<bool>>, set_name: bool) -> Div {
    let Some((id, name)) = cx.read(app.state).ok().and_then(|s| {
        let e = s.editor()?;
        let (_, b) = e.selected_component()?;
        let (_, set) = e.pages.variant_set(&b.component)?;
        Some((
            b.component.clone(),
            if set_name {
                &set.name
            } else {
                &set.variants[&b.component]
            },
        ))
    }) else {
        return div();
    };
    let mut input = TextInputState::new(name);
    input.select_all();
    let draft = cx.signal(input);
    ui::input_frame(app, cx)
        .px(px(8.))
        .w_full()
        .on_key_down(move |event, cx| {
            if event.key == Key::Escape {
                cx.set(renaming, None)?;
                cx.set(app.typing, false)?;
                cx.focus(app.focus)?;
                cx.prevent_default();
            }
            Ok(())
        })
        .child(
            ui::text_input(app, draft)
                .auto_focus(true)
                .on_submit(move |_, cx| cx.focus(app.focus))
                .on_blur(move |cx| {
                    cx.set(app.typing, false)?;
                    if *cx.read(renaming)? != Some(set_name) {
                        return Ok(());
                    }
                    cx.set(renaming, None)?;
                    let value = cx.read(draft)?.text().trim().to_owned();
                    cx.update_in_place(app.state, |s| {
                        if let Some(e) = s.editor_mut()
                            && e.selected_component()
                                .is_some_and(|(_, b)| b.master && b.component == id)
                            && e.rename_variant(&id, set_name, &value)
                        {
                            s.changed();
                        }
                    })
                }),
        )
}

fn view(app: App, cx: &mut Context<'_>, controls: Controls) -> Div {
    let c = app.colors;
    let header = heading("component-variants").justify_between();
    let panel = div()
        .items_stretch()
        .gap(px(6.))
        .flex_shrink(0.)
        .mx(px(-8.))
        .px(px(14.))
        .pt(px(8.))
        .pb(px(12.))
        .border_b(px(1.))
        .border_color(c.border);
    let Controls::Set { master, set } = controls else {
        let combine = controls == Controls::Combine;
        return panel.child(header).child(
            row()
                .px(px(6.))
                .gap(px(6.))
                .h(px(28.))
                .cursor_pointer()
                .text_color(c.accent)
                .child(icon(
                    if combine {
                        icons::COMPONENT
                    } else {
                        icons::PLUS
                    },
                    14.,
                ))
                .child(text(t(if combine {
                    "variant-combine"
                } else {
                    "variant-create"
                })))
                .on_click(move |cx| {
                    if combine {
                        layers::edit(app, cx, |e, _| Ok(e.combine_variants()))
                    } else {
                        add(app, cx)
                    }
                }),
        );
    };
    let renaming = cx.signal(None::<bool>);
    let last = cx.signal(None::<Instant>);
    let mut options = set.variants.into_iter().collect::<Vec<_>>();
    options.sort_by(|(_, a), (_, b)| a.cmp(b));
    // Select restores focus to its trigger after on_change. Keep that trigger mounted
    // while moving between the variants in a set.
    let current = app.state.map(|s| {
        let (_, binding) = s.editor()?.selected_component()?;
        Some(SharedString::from(binding.component.clone()))
    });
    let select = field::select(
        app,
        current,
        options
            .iter()
            .map(|(key, name)| SelectOption::new(key.clone(), name.clone())),
    )
    .style_with_cx(|style, _, _| {
        style.height = px(28.);
        Ok(())
    })
    .on_change(move |value, cx| {
        let target = value.as_str();
        let Some(e) = cx.read(app.state)?.editor() else {
            return Ok(());
        };
        let Some((root, binding)) = e.selected_component() else {
            return Ok(());
        };
        if !e.layer_editable(root)
            || binding.master != master
            || target == binding.component
            || e.pages
                .variant_set(&binding.component)
                .is_none_or(|(_, set)| !set.variants.contains_key(target))
        {
            return Ok(());
        }
        if master {
            return assets::edit_main(app, cx, target);
        }
        layers::edit(app, cx, |e, _| {
            e.switch_variant(root, target)?;
            Ok(true)
        })
    });
    panel
        .child(header.when(master, |h| {
            h.child(
                button(cx, c, icons::PLUS, 14.)
                    .size(px(24.))
                    .on_click(move |cx| add(app, cx)),
            )
        }))
        .child(
            row()
                .gap(px(8.))
                .h(px(24.))
                .display(renaming.map(|v| show(*v != Some(true))))
                .child(icon(icons::COMPONENT, 15.).text_color(c.accent))
                .child(text(set.name).truncate().flex_1())
                .child(text(options.len().to_string()).text_color(c.muted))
                .when(master, |d| {
                    d.cursor_text().on_click(move |cx| {
                        let now = Instant::now();
                        if cx
                            .read(last)?
                            .is_some_and(|at| now.duration_since(at) < Duration::from_millis(400))
                        {
                            cx.set(last, None)?;
                            cx.set(renaming, Some(true))
                        } else {
                            cx.set(last, Some(now))
                        }
                    })
                }),
        )
        .child_match(renaming, move |v| {
            (*v == Some(true)).then(|| component(move |cx| rename(app, cx, renaming, true)))
        })
        .child(
            row()
                .gap(px(6.))
                .display(renaming.map(|v| show(*v != Some(false))))
                .child(div().flex_1().min_w(px(0.)).child(select))
                .when(master, |d| {
                    d.child(
                        button(cx, c, icons::PENCIL, 14.)
                            .size(px(24.))
                            .on_click(move |cx| cx.set(renaming, Some(false))),
                    )
                }),
        )
        .child_match(renaming, move |v| {
            (*v == Some(false)).then(|| component(move |cx| rename(app, cx, renaming, false)))
        })
}

pub fn controls(app: App, cx: &mut Context<'_>) -> Div {
    let selection = app
        .state
        .derived(cx, |s| s.editor().and_then(controls_for))
        .expect("component variants");
    div()
        .items_stretch()
        .flex_shrink(0.)
        .display(selection.map(|s| show(s.is_some())))
        .child_match(selection, move |s| {
            let controls = s.clone()?;
            Some(component(move |cx| view(app, cx, controls.clone())))
        })
}
