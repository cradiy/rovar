use super::{clipboard, select};
use crate::{
    app::{App, Studio},
    inspector, layers, ui,
};
use anyhow::Result;
use rovar_core::{
    arrangement::LayoutAction, boolean::Operation, editor::GroupKind, text::TextBuffer,
};
use rovar_i18n::{message, t};
use solor::{
    Context, Element, IntoElement, SharedString, Signal, Styled, element,
    keyboard::{
        Key,
        Modifier::{Secondary, Shift},
    },
    layout::{
        self, LayoutContext, LayoutNode, LayoutOutput, MeasureContext, Metrics, Origin, Query, Size,
    },
    pointer::Modifiers,
    px,
};
use solor_widgets::MenuItem;
use std::{cell::Cell, rc::Rc};

#[derive(Clone, Copy)]
pub enum Edit {
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    SelectAll,
    PasteInPlace,
    Duplicate,
    Rename,
    Boolean(Operation),
    Mask,
    Group,
    Ungroup,
    AutoLayout,
    Front,
    Raise,
    Lower,
    Back,
    Align(LayoutAction),
    FlipHorizontal,
    FlipVertical,
    Delete,
}

impl Edit {
    pub(super) fn selection_shortcut(key: &Key, mods: Modifiers) -> Option<Self> {
        Some(match (key, mods.secondary()) {
            (&Key::C, true) => Self::Copy,
            (&Key::X, true) => Self::Cut,
            (&Key::V, true) if mods.shift => Self::PasteInPlace,
            (&Key::V, true) => Self::Paste,
            (&Key::D, true) => Self::Duplicate,
            (&Key::BracketLeft | &Key::Character('{'), true) if mods.shift => Self::Back,
            (&Key::BracketRight | &Key::Character('}'), true) if mods.shift => Self::Front,
            (&Key::BracketLeft, true) => Self::Lower,
            (&Key::BracketRight, true) => Self::Raise,
            (&Key::A, true) => Self::SelectAll,
            (&Key::G, true) if mods.shift => Self::Ungroup,
            (&Key::G, true) => Self::Group,
            (&Key::F2, false) => Self::Rename,
            (&Key::A, false) if mods.shift => Self::AutoLayout,
            (&Key::H, false) if mods.shift => Self::FlipHorizontal,
            (&Key::V, false) if mods.shift => Self::FlipVertical,
            _ => return None,
        })
    }

    pub fn enabled(self, studio: &Studio) -> bool {
        let Some(e) = studio.editor() else {
            return false;
        };
        match self {
            Self::SelectAll => {
                !e.boards.is_empty()
                    || !e.texts.is_empty()
                    || !e.shapes.is_empty()
                    || !e.hierarchy.groups.is_empty()
            }
            Self::Undo | Self::Redo => {
                let redo = matches!(self, Self::Redo);
                if let Some(pen) = &studio.gesture.pen {
                    pen.can_replay(redo)
                } else if redo {
                    e.history.borrow().can_redo()
                } else {
                    e.history.borrow().can_undo()
                }
            }
            Self::Paste | Self::PasteInPlace => studio.window.clipboard().is_some(),
            Self::Rename => e.single_selection().is_some(),
            Self::Boolean(_) => e.can_boolean(),
            Self::Mask => e.selected_mask().is_some() || e.can_mask(),
            Self::Front | Self::Raise | Self::Lower | Self::Back => {
                e.common_parent(&e.selection_ids()).is_some()
            }
            Self::Group => e.can_group(),
            Self::AutoLayout => e.can_auto_layout(),
            Self::Ungroup => e
                .selection_ids()
                .iter()
                .any(|id| e.hierarchy.groups.contains_key(id)),
            Self::Align(action) => e.layout_selection().supports(action),
            Self::FlipHorizontal | Self::FlipVertical => e.can_flip(),
            _ => !e.multi_selection.is_empty() || e.single_selection().is_some(),
        }
    }

    pub fn run(self, app: App, cx: &mut Context<'_>) -> Result<()> {
        if !self.enabled(cx.read(app.state)?) {
            return Ok(());
        }
        match self {
            Self::Undo | Self::Redo => app.history(cx, matches!(self, Self::Redo)),
            Self::SelectAll => app.edit(cx, |e| {
                e.select_layers(e.layer_ids().into_iter().collect());
                e.reveal_selected_layer();
            }),
            Self::Copy | Self::Cut => clipboard::copy(app, cx, matches!(self, Self::Cut)),
            Self::Paste | Self::PasteInPlace => {
                clipboard::paste(app, cx, matches!(self, Self::PasteInPlace))
            }
            Self::Duplicate => app.edit(cx, clipboard::duplicate),
            Self::Rename => app.layers.rename(app, cx),
            Self::Boolean(op) => app.edit(cx, |e| {
                if e.boolean_target().is_some() {
                    e.set_boolean_operation(op, |op| t(op.key()));
                } else {
                    e.group_selection(t(op.key()).into(), GroupKind::Boolean(op));
                }
                e.reveal_selected_layer();
            }),
            Self::Mask => app.edit(cx, |e| {
                if e.selected_mask().is_some() {
                    e.ungroup_selection();
                } else {
                    e.group_selection(t("mask-group").into(), GroupKind::Mask);
                }
                e.reveal_selected_layer();
            }),
            Self::Group => app.edit(cx, |e| {
                e.group_selection(
                    message("group-name", &[("id", e.next_id.to_string())]),
                    GroupKind::Group,
                );
                e.reveal_selected_layer();
            }),
            Self::Ungroup => app.edit(cx, |e| {
                e.ungroup_selection();
                e.reveal_selected_layer();
            }),
            Self::AutoLayout => app.edit(cx, |e| {
                e.seal_text_edits();
                let name = message("group-name", &[("id", e.next_id.to_string())]);
                e.toggle_auto_layout(name, e.current_checkpoint());
                e.reveal_selected_layer();
            }),
            Self::Front | Self::Raise | Self::Lower | Self::Back => app.edit(cx, |e| {
                e.shift_layers(
                    matches!(self, Self::Front | Self::Raise),
                    matches!(self, Self::Front | Self::Back),
                );
            }),
            Self::Align(action) => app.edit(cx, |e| inspector::arrange(e, action)),
            Self::FlipHorizontal | Self::FlipVertical => app.edit(cx, |e| {
                e.flip_selection(matches!(self, Self::FlipHorizontal));
            }),
            Self::Delete => app.edit(cx, |e| {
                e.delete_selection(TextBuffer::snapshot);
            }),
        }
    }
}

pub(super) fn context_target(studio: &mut Studio, id: Option<usize>) {
    let Some(e) = studio.editor_mut() else { return };
    let inactive = id.filter(|&id| !e.layer_editable(id));
    match id {
        Some(id) if inactive.is_none() => {
            if !e.is_selected(id) {
                select(e, id, false);
            }
        }
        _ => {
            e.select_layer(None);
        }
    }
    studio.gesture.inactive_layer = inactive;
}

fn flags(studio: &Studio, visibility: bool) -> Option<(Vec<usize>, bool)> {
    let editor = studio.editor()?;
    let ids: Vec<_> = match studio.gesture.inactive_layer {
        Some(id) => vec![id],
        None => editor.selection_ids().into_iter().collect(),
    };
    if ids.is_empty()
        || !ids
            .iter()
            .all(|&id| editor.can_toggle_layer(id, visibility))
    {
        return None;
    }
    let active = ids.iter().all(|&id| {
        editor.layer_info(id).is_some_and(|(layer, _)| {
            if visibility {
                layer.hidden
            } else {
                layer.locked
            }
        })
    });
    Some((ids, active))
}

fn toggle(app: App, visibility: bool) -> MenuItem {
    let label = app.state.map(move |s| {
        let active = flags(s, visibility).is_some_and(|(_, active)| active);
        SharedString::from(t(match (visibility, active) {
            (true, true) => "show",
            (true, false) => "hide",
            (false, true) => "unlock",
            (false, false) => "lock",
        }))
    });
    MenuItem::action(label, move |cx| {
        let Some((ids, active)) = flags(cx.read(app.state)?, visibility) else {
            return Ok(());
        };
        app.edit(cx, |e| {
            e.set_layer_flags(&ids, visibility, !active);
            e.select_layers(e.selection_ids());
        })
    })
    .icon(if visibility { "eye-off" } else { "lock" })
    .disabled(app.state.map(move |s| flags(s, visibility).is_none()))
}

// ContextMenu's trigger wraps its contents. Both viewports need the entire assigned extent.
struct MenuViewport;

impl LayoutNode for MenuViewport {
    fn measure(&mut self, _: &mut MeasureContext<'_, '_>, query: Query) -> layout::Result<Metrics> {
        Ok(Metrics {
            size: Size {
                width: query.resolve(px(0.)),
                height: px(0.),
            },
            baseline: None,
        })
    }
    fn layout(
        &mut self,
        cx: &mut LayoutContext<'_, '_>,
        assigned: Size,
    ) -> layout::Result<LayoutOutput> {
        cx.layout_child(0, assigned)?;
        cx.place_child(0, Origin::default())?;
        Ok(LayoutOutput {
            content: assigned,
            baseline: None,
        })
    }
}
impl Element for MenuViewport {}

#[derive(Clone, Copy)]
pub enum MenuTarget {
    Canvas,
    Layers(Signal<Option<usize>>),
}

fn items(app: App, count: usize, source: MenuTarget, vector: bool) -> Vec<MenuItem> {
    use Edit::*;
    let item = |id, icon: &'static str, command: Edit| {
        MenuItem::action(t(id), move |cx| command.run(app, cx))
            .disabled(app.state.map(move |s| !command.enabled(s)))
            .icon(icon)
    };
    let order = vec![
        item("bring-front", "arrow-up-from-line", Front)
            .shortcut(Key::BracketRight.with(Secondary).with(Shift)),
        item("bring-forward", "arrow-up", Raise).shortcut(Key::BracketRight.with(Secondary)),
        item("send-backward", "arrow-down", Lower).shortcut(Key::BracketLeft.with(Secondary)),
        item("send-back", "arrow-down-to-line", Back)
            .shortcut(Key::BracketLeft.with(Secondary).with(Shift)),
    ];
    let layout = LayoutAction::ALL
        .into_iter()
        .zip(inspector::ALIGNMENTS)
        .map(|(action, (label, icon))| item(label, icon, Align(action)))
        .collect();
    let flips = vec![
        item("flip-horizontal", "flip-horizontal-2", FlipHorizontal).shortcut(Key::H.with(Shift)),
        item("flip-vertical", "flip-vertical-2", FlipVertical).shortcut(Key::V.with(Shift)),
    ];
    let operations = Operation::ALL
        .into_iter()
        .map(|op| {
            MenuItem::radio(
                t(op.key()),
                app.composition
                    .map(move |state| state.operation == Some(op)),
                move |cx| Boolean(op).run(app, cx),
            )
        })
        .collect();
    let no_selection = |s: &Studio| !Copy.enabled(s);
    let mut items = Vec::new();
    if matches!(source, MenuTarget::Canvas) {
        items.push(app.picker.command());
        items.push(super::create::menu(app));
        if vector {
            items.push(super::vector::menu(app));
        }
        items.push(MenuItem::separator());
    }
    items.extend([
        item("undo", "undo-2", Undo).shortcut(Key::Z.with(Secondary)),
        item("redo", "redo-2", Redo).shortcut(Key::Z.with(Secondary).with(Shift)),
        MenuItem::separator(),
        item("cut", "scissors", Cut).shortcut(Key::X.with(Secondary)),
        item("copy", "copy", Copy).shortcut(Key::C.with(Secondary)),
        item("paste", "clipboard", Paste).shortcut(Key::V.with(Secondary)),
        item("paste-in-place", "clipboard-paste", PasteInPlace)
            .shortcut(Key::V.with(Secondary).with(Shift)),
        item("duplicate", "copy-plus", Duplicate).shortcut(Key::D.with(Secondary)),
        item("rename", "pencil", Rename).shortcut(Key::F2),
        crate::assets::menu(app),
        MenuItem::separator(),
        item("group", "group", Group).shortcut(Key::G.with(Secondary)),
        item("ungroup", "ungroup", Ungroup).shortcut(Key::G.with(Secondary).with(Shift)),
        MenuItem::action(
            app.state.map(|s| {
                SharedString::from(t(if s.editor().is_some_and(|e| e.has_auto_layout()) {
                    "layout-disable"
                } else {
                    "layout-enable"
                }))
            }),
            move |cx| AutoLayout.run(app, cx),
        )
        .icon("columns-3")
        .shortcut(Key::A.with(Shift))
        .disabled(app.state.map(|s| !AutoLayout.enabled(s))),
        MenuItem::submenu(t("boolean-operations"), operations)
            .icon("combine")
            .disabled(app.composition.map(|state| !state.boolean)),
        MenuItem::action(
            app.composition.map(|state| {
                SharedString::from(t(if state.masked {
                    "mask-release"
                } else {
                    "mask-create"
                }))
            }),
            move |cx| Mask.run(app, cx),
        )
        .icon("scan")
        .disabled(
            app.composition
                .map(|state| !state.masked && !state.can_mask),
        ),
        MenuItem::submenu(t("arrange"), order)
            .icon("layers")
            .disabled(app.state.map(|s| !Front.enabled(s))),
        MenuItem::submenu(t("align-distribute"), layout)
            .icon("align-start-vertical")
            .disabled(app.state.map(no_selection)),
        MenuItem::submenu(t("flip"), flips)
            .icon("flip-horizontal-2")
            .disabled(app.state.map(|s| !FlipHorizontal.enabled(s))),
        crate::export::menu(app),
    ]);
    if count > 1 {
        items.push(layers::destinations(app, count));
    }
    items.extend([
        MenuItem::separator(),
        toggle(app, false),
        toggle(app, true),
        item("delete", "trash-2", Delete)
            .shortcut(Key::Delete)
            .destructive(true),
    ]);
    items
}

pub fn menu<E: IntoElement + 'static>(
    app: App,
    target: impl Fn() -> E + 'static,
    source: MenuTarget,
) -> impl IntoElement + Styled {
    let model = app.state.map(move |s| {
        s.editor().map_or((0, false), |e| {
            (
                e.pages.entries.len(),
                matches!(source, MenuTarget::Canvas) && e.vector_edit.is_some(),
            )
        })
    });
    element(MenuViewport).child_match(model, move |&(count, vector)| {
        let opening = Rc::new(Cell::new(false));
        let root = opening.clone();
        let menu = ui::styled_menu(app, target(), items(app, count, source, vector))
            .max_height(px(500.))
            .on_open_change(move |open, cx| {
                opening.set(open);
                if open {
                    if let MenuTarget::Layers(hovered) = source {
                        cx.focus(app.focus)?;
                        let row = *cx.read(hovered)?;
                        cx.update_in_place(app.state, |s| {
                            let id = s.editor().and_then(|e| {
                                e.layer_rows(&e.scene_index()).get(row?).map(|row| row.id)
                            });
                            context_target(s, id);
                        })?;
                    }
                    clipboard::refresh(app, cx)?;
                } else if matches!(source, MenuTarget::Canvas) {
                    app.picker.finish(cx)?;
                }
                Ok(())
            })
            .disabled(app.state.map(|s| !s.gesture.idle()));
        Some(solor::component(move |cx| match source {
            MenuTarget::Layers(_) => ui::bind_menu(menu, cx.signal(false)),
            // Solor runs the decorator for submenus too. Only the root owns the layer list.
            MenuTarget::Canvas => menu.open(app.picker.context).decorate(move |panel, _| {
                let panel = if root.replace(false) {
                    app.picker.attach(app, panel)
                } else {
                    panel
                };
                ui::context_panel(panel, app.picker.context)
            }),
        }))
    })
}
