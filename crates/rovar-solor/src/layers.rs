use crate::{
    app::App,
    canvas::{measure, select},
    document::Canvas,
    ui::{self, alpha, button, center, empty, icon, row, segment},
};
use rovar_core::scene_index::{Index, Kind};
use rovar_core::{document::Page, editor::GroupKind, shape::ShapeKind};
use rovar_i18n::{count, message, t};
use solor::{
    Context, Div, ListScrollHandle, ScrollAlignment, SharedString, Styled, component, div, px,
    rgba, text, uniform_list,
};
use std::rc::Rc;

pub fn label(editor: &Canvas, id: usize) -> String {
    if let Some(board) = editor.board_by_id(id) {
        board.name.clone()
    } else if let Some(group) = editor.hierarchy.groups.get(&id) {
        group.name.clone()
    } else if let Some(shape) = editor.shapes.iter().find(|s| s.id == id) {
        shape.name.clone()
    } else if let Some(item) = editor.texts.iter().find(|t| t.id == id) {
        text_label(editor, id, &item.editor.content)
    } else {
        String::new()
    }
}

fn text_label(editor: &Canvas, id: usize, content: &str) -> String {
    if let Some(name) = editor.hierarchy.names.get(&id) {
        return name.clone();
    }
    let line = content.lines().next().unwrap_or("");
    if line.is_empty() {
        message("text-name", &[("id", id.to_string())])
    } else {
        line.chars().take(128).collect()
    }
}

pub fn symbol(editor: &Canvas, id: usize) -> &'static str {
    if editor.board_by_id(id).is_some() {
        "frame"
    } else if editor.hierarchy.groups.contains_key(&id) {
        "group"
    } else if let Some(s) = editor.shapes.iter().find(|s| s.id == id) {
        shape_symbol(s.kind)
    } else {
        "type"
    }
}

fn shape_symbol(kind: ShapeKind) -> &'static str {
    match kind {
        ShapeKind::Ellipse => "circle",
        ShapeKind::Star => "star",
        ShapeKind::Polygon => "triangle",
        ShapeKind::Pen | ShapeKind::Bezier => "pen-tool",
        ShapeKind::Line | ShapeKind::Arrow => "minus",
        _ => "square",
    }
}

struct Scene(Rc<Index>);

impl PartialEq for Scene {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Default, PartialEq)]
struct Layer {
    id: usize,
    depth: usize,
    parent: bool,
    folded: bool,
    selected: bool,
    hidden: bool,
    locked: bool,
    symbol: &'static str,
    label: String,
}

fn layer(app: App, cx: &mut Context<'_>, scene: solor::Signal<Option<Scene>>, index: usize) -> Div {
    let c = app.colors;
    let hover = cx.signal(false);
    let model = cx
        .derived(move |r| {
            let Some(editor) = r.read(app.state)?.editor() else {
                return Ok(Layer::default());
            };
            let Some(scene) = r.read(scene)? else {
                return Ok(Layer::default());
            };
            let Some(&item) = editor.layer_rows(&scene.0).get(index) else {
                return Ok(Layer::default());
            };
            let id = item.id;
            let (label, symbol, state) = match item.kind {
                Kind::Board => {
                    let b = &editor.boards[item.index];
                    (b.name.clone(), "frame", b.layer)
                }
                Kind::Group => {
                    let g = &editor.hierarchy.groups[&id];
                    (g.name.clone(), "group", g.layer)
                }
                Kind::Shape => {
                    let s = &editor.shapes[item.index];
                    (s.name.clone(), shape_symbol(s.kind), s.layer)
                }
                Kind::Text => {
                    let t = &editor.texts[item.index];
                    (text_label(editor, id, &t.editor.content), "type", t.layer)
                }
            };
            Ok(Layer {
                id,
                depth: item.depth,
                parent: item.has_children,
                folded: editor.layer_tree.folded.contains(&id),
                selected: editor.is_selected(id),
                hidden: state.hidden,
                locked: state.locked,
                symbol,
                label,
            })
        })
        .expect("visible layer");
    let bg = cx
        .derived(move |r| {
            Ok(if r.read(model)?.selected {
                alpha(c.accent, 29)
            } else if *r.read(hover)? {
                alpha(c.text, 10)
            } else {
                rgba(0)
            })
        })
        .expect("layer background");
    let picture = model
        .derived(cx, |m| {
            if m.symbol.is_empty() {
                "square"
            } else {
                m.symbol
            }
        })
        .expect("layer icon");
    let fold = model
        .derived(cx, |m| {
            if m.folded {
                "chevron-right"
            } else {
                "chevron-down"
            }
        })
        .expect("layer toggle");
    let mut item =
        row()
            .h(px(36.))
            .pl(model.map(|m| px(4. + m.depth as f32 * 16.)))
            .pr(px(4.))
            .rounded(px(10.))
            .bg(bg)
            .border(px(1.))
            .border_color(model.map(move |m| {
                if m.selected {
                    alpha(c.accent, 55)
                } else {
                    rgba(0)
                }
            }))
            .on_hover(move |v, cx| cx.set(hover, v))
            .child(
                center()
                    .size(px(20.))
                    .flex_shrink(0.)
                    .cursor_pointer()
                    .text_color(c.muted)
                    .opacity(model.map(|m| if m.parent { 1. } else { 0. }))
                    .child(ui::icon(fold, 12.))
                    .on_click(move |cx| {
                        let id = cx.read(model)?.id;
                        if !cx.read(model)?.parent {
                            return Ok(());
                        }
                        cx.update_in_place(app.state, |s| {
                            if let Some(e) = s.editor_mut()
                                && !e.layer_tree.folded.remove(&id)
                            {
                                e.layer_tree.folded.insert(id);
                            }
                        })
                    }),
            )
            .child(
                row()
                    .h_full()
                    .flex_1()
                    .min_w(px(0.))
                    .gap(px(8.))
                    .px(px(4.))
                    .cursor_pointer()
                    .text_color(model.map(move |m| if m.selected { c.accent } else { c.text }))
                    .child(ui::icon(picture, 16.).text_color(
                        model.map(move |m| if m.selected { c.accent } else { c.muted }),
                    ))
                    .child(
                        text(model.map(|m| SharedString::from(m.label.clone())))
                            .flex_1()
                            .min_w(px(0.))
                            .truncate(),
                    )
                    .on_pointer_down(move |event, cx| {
                        if event.is_primary_action() {
                            cx.focus(app.focus)?;
                            let id = cx.read(model)?.id;
                            cx.update_in_place(app.state, |s| {
                                if let Some(e) = s.editor_mut() {
                                    select(e, id, event.sample.modifiers.shift);
                                }
                            })?;
                        }
                        Ok(())
                    }),
            );
    for (visibility, off, on) in [(false, "lock-open", "lock"), (true, "eye", "eye-off")] {
        let enabled = model
            .derived(cx, move |m| if visibility { m.hidden } else { m.locked })
            .expect("layer state");
        let picture = enabled
            .derived(cx, move |v| if *v { on } else { off })
            .expect("layer control");
        item = item.child(
            center()
                .w(px(24.))
                .h(px(30.))
                .flex_shrink(0.)
                .cursor_pointer()
                .text_color(enabled.map(move |v| if *v { c.accent } else { c.muted }))
                .opacity(hover.map(|h| if *h { 1. } else { 0.67 }))
                .child(ui::icon(picture, 14.))
                .on_click(move |cx| {
                    let id = cx.read(model)?.id;
                    app.edit(cx, |e| {
                        e.toggle_layer(id, visibility);
                    })
                }),
        );
    }
    item
}

fn pages(app: App, cx: &mut Context<'_>) -> Div {
    let c = app.colors;
    let open = cx.signal(true);
    let disclosure = open
        .derived(cx, |v| if *v { "chevron-down" } else { "chevron-right" })
        .expect("pages disclosure");
    let entries = app
        .state
        .derived(cx, |s| s.editor().map_or(0, |e| e.pages.entries.len()))
        .expect("page count");
    div()
        .items_stretch()
        .flex_shrink(0.)
        .bg(alpha(c.text, 6))
        .rounded(px(12.))
        .p(px(8.))
        .gap(px(4.))
        .child(
            row()
                .h(px(28.))
                .text_color(c.muted)
                .child(
                    row()
                        .gap(px(8.))
                        .cursor_pointer()
                        .flex_1()
                        .child(ui::icon(disclosure, 14.))
                        .child(text(t("pages")))
                        .on_click(move |cx| cx.update(open, |v| *v = !*v)),
                )
                .child(
                    button(cx, c, "plus", 16.)
                        .text_color(c.text)
                        .on_click(move |cx| {
                            let shaper = cx.text_shaper();
                            let result = cx.update_in_place(app.state, |s| {
                                let e = s.editor_mut().unwrap();
                                let name = message(
                                    "page-default-name",
                                    &[("id", (e.pages.entries.len() + 1).to_string())],
                                );
                                let result = e.insert_page(
                                    &e.pages.active.clone(),
                                    Page::empty(name),
                                    measure(&shaper),
                                );
                                s.changed();
                                result
                            })?;
                            if let Err(error) = result {
                                cx.set(app.error, format!("{error:#}"))?;
                            }
                            cx.set(open, true)
                        }),
                ),
        )
        .child(
            div()
                .display(open.map(|v| ui::show(*v)))
                .items_stretch()
                .gap(px(2.))
                .max_h(px(170.))
                .overflow_y_scroll()
                .keyed_children(entries, move |i| {
                    component(move |cx| {
                        let active = app
                            .state
                            .derived(cx, move |s| {
                                s.editor().is_some_and(|e| {
                                    e.pages
                                        .entries
                                        .get(i)
                                        .is_some_and(|p| e.pages.active == p.page.id)
                                })
                            })
                            .expect("active page");
                        let name = app.state.map(move |s| {
                            SharedString::from(
                                s.editor()
                                    .and_then(|e| e.pages.entries.get(i))
                                    .map(|p| p.page.name.clone())
                                    .unwrap_or_default(),
                            )
                        });
                        row()
                            .h(px(32.))
                            .flex_shrink(0.)
                            .rounded(px(8.))
                            .px(px(8.))
                            .gap(px(8.))
                            .cursor_pointer()
                            .bg(active.map(move |v| if *v { alpha(c.accent, 25) } else { rgba(0) }))
                            .text_color(active.map(move |v| if *v { c.accent } else { c.text }))
                            .child(
                                div()
                                    .w(px(3.))
                                    .h(px(12.))
                                    .rounded(px(2.))
                                    .bg(active.map(move |v| if *v { c.accent } else { rgba(0) })),
                            )
                            .child(text(name).truncate())
                            .on_click(move |cx| {
                                let shaper = cx.text_shaper();
                                let result = cx.update_in_place(app.state, |s| {
                                    let Some(editor) = s.editor_mut() else {
                                        return Ok(false);
                                    };
                                    let id = editor.pages.entries[i].page.id.clone();
                                    let result = editor.switch_page(&id, measure(&shaper));
                                    s.changed();
                                    result
                                })?;
                                if let Err(error) = result {
                                    cx.set(app.error, format!("{error:#}"))?;
                                }
                                Ok(())
                            })
                    })
                }),
        )
}

fn list(app: App, cx: &mut Context<'_>) -> Div {
    let c = app.colors;
    let scene = app
        .state
        .derived(cx, |s| s.editor().map(|e| Scene(e.scene_index())))
        .expect("scene index");
    let rows = cx
        .derived(move |r| {
            Ok(match (r.read(app.state)?.editor(), r.read(scene)?) {
                (Some(editor), Some(scene)) => editor.layer_rows(&scene.0).len(),
                _ => 0,
            })
        })
        .expect("layer count");
    let scroll = ListScrollHandle::new();
    let reveal = scroll.clone();
    cx.subscribe(app.state, move |s| {
        if let Some(e) = s.editor()
            && let Some(position) = e
                .layer_tree
                .take_reveal_position(&e.layer_rows(&e.scene_index()))
        {
            reveal.scroll_to(position, ScrollAlignment::Nearest);
        }
    })
    .expect("selection reveal");
    let mut actions = row()
        .h(px(36.))
        .flex_shrink(0.)
        .mx(px(4.))
        .gap(px(3.))
        .p(px(3.))
        .rounded(px(10.))
        .bg(alpha(c.text, 6));
    for name in ["group", "ungroup", "arrow-up", "arrow-down", "pencil"] {
        actions = actions.child(
            button(cx, c, name, 14.)
                .opacity(app.state.map(move |s| {
                    let enabled = s.editor().is_some_and(|e| match name {
                        "group" => e.can_group(),
                        "ungroup" => e
                            .selection_ids()
                            .iter()
                            .any(|id| e.hierarchy.groups.contains_key(id)),
                        _ => !e.selection_ids().is_empty(),
                    });
                    if enabled { 1. } else { 0.32 }
                }))
                .on_click(move |cx| {
                    if name == "pencil" {
                        return cx.focus(app.rename);
                    }
                    app.edit(cx, |e| match name {
                        "group" => {
                            e.group_selection(
                                message("group-name", &[("id", e.next_id.to_string())]),
                                GroupKind::Group,
                            );
                        }
                        "ungroup" => {
                            e.ungroup_selection();
                        }
                        _ => {
                            e.shift_layers(name == "arrow-up", false);
                        }
                    })
                }),
        );
    }
    div()
        .items_stretch()
        .flex_1()
        .min_h(px(0.))
        .gap(px(6.))
        .child(pages(app, cx))
        .child(actions)
        .child(
            row()
                .px(px(8.))
                .h(px(26.))
                .flex_shrink(0.)
                .gap(px(6.))
                .child(icon("frame", 14.))
                .child(
                    text(app.state.map(|s| {
                        SharedString::from(count(
                            "frames-count",
                            s.editor().map_or(0, |e| e.boards.len()),
                        ))
                    }))
                    .text_color(c.muted)
                    .flex_1(),
                )
                .child(
                    button(cx, c, "list-collapse", 16.)
                        .text_color(c.muted)
                        .on_click(move |cx| {
                            cx.update_in_place(app.state, |s| {
                                if let Some(e) = s.editor_mut() {
                                    if e.layer_tree.folded.is_empty() {
                                        e.layer_tree.folded = e
                                            .layer_rows(&e.scene_index())
                                            .iter()
                                            .filter(|r| r.has_children)
                                            .map(|r| r.id)
                                            .collect();
                                    } else {
                                        e.layer_tree.folded.clear();
                                    }
                                }
                            })
                        }),
                ),
        )
        .child(empty(c, "layers", t("layers-empty")).display(rows.map(|n| ui::show(*n == 0))))
        .child(
            uniform_list(rows, px(36.), move |r| {
                component(move |cx| layer(app, cx, scene, r))
            })
            .scroll_handle(&scroll)
            .display(rows.map(|n| ui::show(*n > 0)))
            .flex_1()
            .min_h(px(0.))
            .mt(px(6.)),
        )
}

pub fn sidebar(app: App, cx: &mut Context<'_>) -> Div {
    let c = app.colors;
    let open = cx.signal(true);
    let assets = cx.signal(false);
    let layers = assets.derived(cx, |v| !*v).expect("layer tab");
    ui::floating_layer()
        .child({
            let header = row()
                .gap(px(6.))
                .px(px(4.))
                .h(px(42.))
                .flex_shrink(0.)
                .child(
                    row()
                        .flex_1()
                        .p(px(3.))
                        .gap(px(2.))
                        .bg(alpha(c.workspace, 118))
                        .rounded(px(12.))
                        .child(
                            segment(cx, c, layers, "layers", t("layers"))
                                .on_click(move |cx| cx.set(assets, false)),
                        )
                        .child(
                            segment(cx, c, assets, "box", t("assets"))
                                .on_click(move |cx| cx.set(assets, true)),
                        ),
                )
                .child(
                    button(cx, c, "chevrons-left", 16.)
                        .text_color(c.muted)
                        .on_click(move |cx| cx.set(open, false)),
                );
            ui::sidebar(app, 280.)
                .display(open.map(|v| ui::show(*v)))
                .left(px(14.))
                .gap(px(10.))
                .child(header)
                .child(empty(c, "box", t("assets-empty")).display(assets.map(|v| ui::show(*v))))
                .child(list(app, cx).display(layers.map(|v| ui::show(*v))))
        })
        .child(
            button(cx, c, "chevrons-right", 16.)
                .absolute()
                .display(open.map(|v| ui::show(!*v)))
                .top(px(14.))
                .left(px(14.))
                .size(px(38.))
                .rounded(px(16.))
                .bg(c.panel)
                .on_click(move |cx| cx.set(open, true)),
        )
}
