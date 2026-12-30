mod editing;
mod pages;
pub use editing::Tree;
pub(crate) use pages::edit;
pub use pages::{delete_page, destinations};

use crate::{
    app::App,
    canvas::{Edit, MenuTarget, context_menu, shape_symbol},
    document::Canvas,
    ui::{self, alpha, button, center, empty, icon, row, segment},
};
use rovar_core::scene_index::{Index, Kind};
use rovar_core::tools::Tool;
use rovar_i18n::{count, message, t};
use solor::{
    Context, Div, ListScrollHandle, ScrollAlignment, SharedString, Signal, Styled, component, div,
    layout::Origin, pointer::PointerEvent, px, rgba, style::Cursor, text, uniform_list,
};
use solor_widgets::Tooltip;
use std::rc::Rc;

const ROW: f32 = 36.;

fn moved(start: Origin, event: &PointerEvent) -> bool {
    let at = event.sample.position;
    (at.x - start.x).get().abs() + (at.y - start.y).get().abs() >= 4.
}

// Captured events stay relative to the source row even outside the list.
fn drop_row(
    event: &PointerEvent,
    index: usize,
    stride: f32,
    scroll: &ListScrollHandle,
) -> Option<(usize, bool)> {
    let local = event.local_position();
    let size = event.bounds().size;
    let view = scroll.position()?;
    let y = index as f32 * stride + local.y.get();
    let offset = y - view.offset_px as f32;
    if !(0.0..size.width.get()).contains(&local.x.get())
        || !(0.0..view.viewport_height.get()).contains(&offset)
        || y % stride >= size.height.get()
    {
        return None;
    }
    Some(((y / stride) as usize, y % stride < size.height.get() * 0.5))
}

pub fn label(editor: &Canvas, id: usize) -> String {
    if let Some(name) = editor.hierarchy.names.get(&id) {
        return name.clone();
    }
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
    if let Some(binding) = editor.hierarchy.components.get(&id) {
        if binding.master {
            "component"
        } else {
            "diamond"
        }
    } else if editor.board_by_id(id).is_some() {
        "frame"
    } else if let Some(g) = editor.hierarchy.groups.get(&id) {
        group_symbol(g)
    } else if let Some(s) = editor.shapes.iter().find(|s| s.id == id) {
        shape_symbol(s.kind)
    } else {
        "type"
    }
}

fn group_symbol(group: &rovar_core::layer::LayerGroup) -> &'static str {
    if group.boolean.is_some() {
        "combine"
    } else if group.mask.is_some() {
        "scan"
    } else {
        "group"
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
    parent_hidden: bool,
    parent_locked: bool,
    board: bool,
    mask: bool,
    symbol: &'static str,
    label: String,
}

#[derive(PartialEq)]
struct Toggle {
    active: bool,
    inherited: bool,
    label: &'static str,
}

impl Layer {
    fn toggle(&self, visibility: bool) -> Toggle {
        let (active, inherited, label) = if visibility {
            (
                self.hidden,
                self.parent_hidden,
                if self.parent_hidden {
                    "parent-hidden"
                } else if self.hidden {
                    "show-layer"
                } else {
                    "hide-layer"
                },
            )
        } else {
            (
                self.locked,
                self.parent_locked,
                if self.parent_locked {
                    "parent-locked"
                } else if self.locked {
                    "unlock-layer"
                } else {
                    "lock-layer"
                },
            )
        };
        Toggle {
            active,
            inherited,
            label,
        }
    }
}

fn control(app: App, cx: &mut Context<'_>, model: Signal<Layer>, visibility: bool) -> Tooltip {
    let c = app.colors;
    let hover = cx.signal(false);
    let state = model
        .derived(cx, move |m| m.toggle(visibility))
        .expect("layer control");
    let icon_name = state
        .derived(cx, move |s| match (visibility, s.active) {
            (true, true) => "eye-off",
            (true, false) => "eye",
            (false, true) => "lock",
            (false, false) => "lock-open",
        })
        .expect("layer state icon");
    let opacity: Signal<f32> = cx
        .derived(move |r| {
            Ok(
                if r.read(state)?.active || r.read(model)?.selected || *r.read(hover)? {
                    1.
                } else {
                    0.5
                },
            )
        })
        .expect("layer control visibility");
    ui::hint(
        state.map(|s| SharedString::from(t(s.label))),
        center()
            .size(px(22.))
            .rounded(px(7.))
            .flex_shrink(0.)
            .cursor(state.map(|s| {
                if s.inherited {
                    Cursor::Default
                } else {
                    Cursor::Pointer
                }
            }))
            .text_color(state.map(move |s| {
                if s.active && !s.inherited {
                    c.accent
                } else {
                    c.muted
                }
            }))
            .opacity(opacity)
            .bg(hover.map(move |over| if *over { alpha(c.text, 24) } else { rgba(0) }))
            .on_hover(move |over, cx| cx.set(hover, over && !cx.read(state)?.inherited))
            .child(ui::icon(icon_name, 14.))
            .on_pointer_down(|_, _| Ok(()))
            .on_click(move |cx| {
                if cx.read(state)?.inherited {
                    return Ok(());
                }
                let id = cx.read(model)?.id;
                crate::canvas::choose(app, cx, Tool::Move)?;
                app.edit(cx, |e| {
                    e.toggle_layer(id, visibility);
                    e.select_layers(e.selection_ids());
                })
            }),
    )
}

fn layer(
    app: App,
    cx: &mut Context<'_>,
    scene: Signal<Option<Scene>>,
    index: usize,
    hovered: Signal<Option<usize>>,
    scroll: ListScrollHandle,
) -> Div {
    let c = app.colors;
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
                    (g.name.clone(), group_symbol(g), g.layer)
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
            let inherited = editor.effective_layer(Default::default(), editor.layer_parent(id));
            Ok(Layer {
                id,
                depth: item.depth,
                parent: item.has_children,
                folded: editor.layer_tree.folded.contains(&id),
                selected: editor.is_selected(id),
                hidden: state.hidden || inherited.hidden,
                locked: state.locked || inherited.locked,
                parent_hidden: inherited.hidden,
                parent_locked: inherited.locked,
                board: matches!(item.kind, Kind::Board),
                mask: editor
                    .hierarchy
                    .parents
                    .get(&id)
                    .and_then(|p| editor.hierarchy.groups.get(p))
                    .is_some_and(|g| g.mask == Some(id)),
                symbol: editor
                    .hierarchy
                    .components
                    .get(&id)
                    .map_or(symbol, |binding| {
                        if binding.master {
                            "component"
                        } else {
                            "diamond"
                        }
                    }),
                label: editor.hierarchy.names.get(&id).cloned().unwrap_or(label),
            })
        })
        .expect("visible layer");
    let bg = cx
        .derived(move |r| {
            Ok(if r.read(model)?.selected {
                alpha(c.accent, 29)
            } else if *r.read(hovered)? == Some(index) {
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
    let item =
        row()
            .h(px(ROW))
            .pl(model.map(|m| px(6. + m.depth as f32 * 16.)))
            .pr(px(6.))
            .gap(px(7.))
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
            .on_hover(move |over, cx| {
                if over || *cx.read(hovered)? == Some(index) {
                    cx.set(hovered, over.then_some(index))?;
                }
                Ok(())
            })
            .child(
                center()
                    .size(px(16.))
                    .flex_shrink(0.)
                    .cursor_pointer()
                    .text_color(c.muted)
                    .opacity(model.map(|m| if m.parent { 1. } else { 0. }))
                    .child(ui::icon(fold, 13.))
                    .on_pointer_down(|_, _| Ok(()))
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
                    .gap(px(7.))
                    .cursor(model.map(|m| {
                        if m.hidden || m.locked {
                            Cursor::Default
                        } else {
                            Cursor::Pointer
                        }
                    }))
                    .font_weight(model.map(|m| if m.board { 500 } else { 400 }))
                    .text_color(model.map(move |m| {
                        if m.locked {
                            c.muted
                        } else if m.selected {
                            c.accent
                        } else {
                            c.text
                        }
                    }))
                    .child(ui::icon(picture, 16.).text_color(
                        model.map(move |m| if m.selected { c.accent } else { c.muted }),
                    ))
                    .child(app.layers.label(app, cx, model))
                    .child(
                        center()
                            .display(model.map(|m| ui::show(m.mask)))
                            .bg(alpha(c.accent, 30))
                            .text_color(c.accent)
                            .text_size(px(10.))
                            .flex_shrink(0.)
                            .min_w(px(40.))
                            .px(px(5.))
                            .h(px(18.))
                            .rounded(px(4.))
                            .child(text(t("mask-title")).truncate()),
                    ),
            )
            .child(
                row()
                    .gap(px(2.))
                    .flex_shrink(0.)
                    .child(control(app, cx, model, false))
                    .child(control(app, cx, model, true)),
            );
    app.layers.row(app, cx, item, model, index, scroll)
}

fn list(app: App, cx: &mut Context<'_>, cache: Rc<ui::panels::Cache>) -> Div {
    let c = app.colors;
    let hovered = cx.signal(None);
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
    let (scroll, position) = ListScrollHandle::with_position_signal(cx);
    scroll
        .scroll_to_offset_px(cache.layer_offset.get())
        .expect("layer offset");
    cx.subscribe(position, move |position| {
        if let Some(position) = position {
            cache.layer_offset.set(position.offset_px);
        }
    })
    .expect("layer scroll position");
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
        .gap(px(4.))
        .px(px(4.))
        .rounded(px(10.))
        .bg(alpha(c.text, 6));
    for (name, label, command) in [
        ("group", "group-hint", Edit::Group),
        ("ungroup", "ungroup-hint", Edit::Ungroup),
        ("arrow-up", "raise-hint", Edit::Raise),
        ("arrow-down", "lower-hint", Edit::Lower),
        ("pencil", "rename-hint", Edit::Rename),
    ] {
        actions = actions.child(ui::hint(
            t(label),
            button(cx, c, name, 15.)
                .size(px(28.))
                .rounded(px(8.))
                .opacity(
                    app.state
                        .map(move |s| if command.enabled(s) { 1. } else { 0.3 }),
                )
                .on_click(move |cx| command.run(app, cx)),
        ));
    }
    let handle = scroll.clone();
    let list = uniform_list(rows, px(ROW), move |r| {
        let scroll = handle.clone();
        component(move |cx| layer(app, cx, scene, r, hovered, scroll))
    })
    .scroll_handle(&scroll)
    .w_full()
    .h_full();
    div()
        .items_stretch()
        .flex_1()
        .min_h(px(0.))
        .gap(px(6.))
        .child(pages::panel(app, cx))
        .child(actions)
        .child(
            row()
                .px(px(8.))
                .h(px(26.))
                .text_size(px(11.))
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
                .child(ui::hint(
                    app.state.map(|s| {
                        solor::SharedString::from(t(
                            if s.editor().is_some_and(|e| !e.layer_tree.folded.is_empty()) {
                                "expand-all-layers"
                            } else {
                                "collapse-all-layers"
                            },
                        ))
                    }),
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
                )),
        )
        .child(empty(c, "layers", t("layers-empty")).display(rows.map(|n| ui::show(*n == 0))))
        .child(
            context_menu(app, cx, list, MenuTarget::Layers(hovered))
                .display(rows.map(|n| ui::show(*n > 0)))
                .flex_1()
                .min_h(px(0.))
                .mt(px(8.)),
        )
}

fn content(app: App, cx: &mut Context<'_>) -> Div {
    let Some(tab) = cx.read(app.state).expect("workspace").tab() else {
        return div();
    };
    let cache = tab.panel_cache.clone();
    let assets = app.panels.assets;
    div()
        .items_stretch()
        .flex_1()
        .min_h(px(0.))
        .child(crate::assets::view(app, cx, cache.clone()).display(assets.map(|v| ui::show(*v))))
        .child(list(app, cx, cache).display(assets.map(|v| ui::show(!*v))))
}

pub fn sidebar(app: App, cx: &mut Context<'_>) -> Div {
    use rovar_core::panels::Side;

    let c = app.colors;
    let assets = app.panels.assets;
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
                        .bg(alpha(c.workspace, 128))
                        .rounded(px(12.))
                        .child(
                            segment(cx, c, layers, "layers", t("layers"))
                                .when(app.home.mobile(), |b| b.h(px(40.)))
                                .on_click(move |cx| app.show_assets(cx, false)),
                        )
                        .child(
                            segment(cx, c, assets, "box", t("assets"))
                                .when(app.home.mobile(), |b| b.h(px(40.)))
                                .on_click(move |cx| app.show_assets(cx, true)),
                        ),
                )
                .child(ui::hint(
                    t("collapse-sidebar"),
                    button(cx, c, "chevrons-left", 16.)
                        .when(app.home.mobile(), |b| b.size(px(42.)))
                        .text_color(c.muted)
                        .on_click(move |cx| app.toggle_panel(Side::Left, cx)),
                ));
            ui::panels::sidebar(app, cx, Side::Left)
                .gap(px(10.))
                .child(header)
                .child_when_some(app.state.map(|s| s.tab().map(|tab| tab.token)), move |_| {
                    component(move |cx| content(app, cx))
                })
        })
        .child(ui::panels::expand(app, cx, Side::Left))
        .child(pages::drag_preview(app, cx))
}
