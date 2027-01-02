use super::{clipboard, select};
use crate::{
    app::{App, Studio},
    inspector, layers,
    ui::{self, icons},
};
use anyhow::Result;
use rovar_core::{
    arrangement::LayoutAction, boolean::Operation, editor::GroupKind, text::TextBuffer,
};
use rovar_i18n::{message, t};
use solor::{
    Context, Div, IntoElement, Styled, component, div,
    keyboard::{
        Key,
        Modifier::{Secondary, Shift},
        Shortcut,
    },
    layout::Origin,
    pointer::Modifiers,
    px,
};
use solor_widgets::MenuItem;
use std::cell::Cell;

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

fn toggle(app: App, studio: &Studio, visibility: bool) -> MenuItem {
    let active = flags(studio, visibility).is_some_and(|(_, active)| active);
    let (label, icon) = match (visibility, active) {
        (true, true) => ("show", icons::EYE),
        (true, false) => ("hide", icons::EYE_OFF),
        (false, true) => ("unlock", icons::LOCK_OPEN),
        (false, false) => ("lock", icons::LOCK),
    };
    MenuItem::action(t(label), move |cx| {
        let Some((ids, active)) = flags(cx.read(app.state)?, visibility) else {
            return Ok(());
        };
        app.edit(cx, |e| {
            e.set_layer_flags(&ids, visibility, !active);
            e.select_layers(e.selection_ids());
        })
    })
    .icon(icon)
    .disabled(app.state.map(move |s| flags(s, visibility).is_none()))
}

#[derive(Clone, Copy)]
pub enum MenuTarget {
    Canvas,
    Layers(layers::LayerMenu),
}

fn items(
    app: App,
    cx: &Context<'_>,
    source: MenuTarget,
    picker: Option<MenuItem>,
) -> (ui::ContextKind, Vec<MenuItem>) {
    use Edit::*;
    let studio = cx.read(app.state).expect("workspace");
    let Some(e) = studio.editor() else {
        return (ui::ContextKind::editor(0, 0), Vec::new());
    };
    let item = |id, icon: solor::EmbeddedSvg, command: Edit| {
        MenuItem::action(t(id), move |cx| command.run(app, cx))
            .disabled(app.state.map(move |s| !command.enabled(s)))
            .icon(icon)
    };
    let touch = app.home.mobile();
    let shortcut = |id, icon, command, key: Shortcut| {
        let item = item(id, icon, command);
        if touch { item } else { item.shortcut(key) }
    };
    let mut items = Vec::new();
    let mut separators = 0;
    let mut separator = || {
        separators += 1;
        MenuItem::separator()
    };
    let selected = Copy.enabled(studio);
    if matches!(source, MenuTarget::Canvas) {
        if let Some(command) = picker {
            items.push(command);
            items.push(separator());
        }
        items.push(super::create::menu(app));
        items.push(separator());
        if touch && !selected && studio.gesture.inactive_layer.is_none() {
            items.extend([
                item("paste", icons::CLIPBOARD, Paste),
                item("paste-in-place", icons::CLIPBOARD_PASTE, PasteInPlace),
                item("menu-select-all", icons::LAYERS, SelectAll),
            ]);
            return (ui::ContextKind::editor(items.len(), separators), items);
        }
    }
    let order = vec![
        shortcut(
            "bring-front",
            icons::ARROW_UP_FROM_LINE,
            Front,
            Key::BracketRight.with(Secondary).with(Shift),
        ),
        shortcut(
            "bring-forward",
            icons::ARROW_UP,
            Raise,
            Key::BracketRight.with(Secondary),
        ),
        shortcut(
            "send-backward",
            icons::ARROW_DOWN,
            Lower,
            Key::BracketLeft.with(Secondary),
        ),
        shortcut(
            "send-back",
            icons::ARROW_DOWN_TO_LINE,
            Back,
            Key::BracketLeft.with(Secondary).with(Shift),
        ),
    ];
    let layout = LayoutAction::ALL
        .into_iter()
        .zip(inspector::ALIGNMENTS)
        .map(|(action, (label, icon))| item(label, icon, Align(action)))
        .collect();
    let flips = vec![
        shortcut(
            "flip-horizontal",
            icons::FLIP_HORIZONTAL_2,
            FlipHorizontal,
            Key::H.with(Shift),
        ),
        shortcut(
            "flip-vertical",
            icons::FLIP_VERTICAL_2,
            FlipVertical,
            Key::V.with(Shift),
        ),
    ];
    if e.can_boolean() {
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
        items.push(MenuItem::submenu(t("boolean-operations"), operations));
    }
    if Mask.enabled(studio) {
        let label = if e.selected_mask().is_some() {
            "mask-release"
        } else {
            "mask-create"
        };
        items.push(item(label, icons::SCAN, Mask));
    }
    if !touch {
        items.extend([
            shortcut("undo", icons::UNDO_2, Undo, Key::Z.with(Secondary)),
            shortcut(
                "redo",
                icons::REDO_2,
                Redo,
                Key::Z.with(Secondary).with(Shift),
            ),
            separator(),
        ]);
    }
    items.extend([
        shortcut("cut", icons::SCISSORS, Cut, Key::X.with(Secondary)),
        shortcut("copy", icons::COPY, Copy, Key::C.with(Secondary)),
        shortcut("paste", icons::CLIPBOARD, Paste, Key::V.with(Secondary)),
        shortcut(
            "paste-in-place",
            icons::CLIPBOARD_PASTE,
            PasteInPlace,
            Key::V.with(Secondary).with(Shift),
        ),
        shortcut(
            "duplicate",
            icons::COPY_PLUS,
            Duplicate,
            Key::D.with(Secondary),
        ),
        shortcut("rename", icons::PENCIL, Rename, Key::F2.into()),
        MenuItem::action(t("component-save-local"), move |cx| {
            crate::assets::save_selection(app, cx)
        })
        .icon(icons::COMPONENT)
        .disabled(app.assets.can_save.map(|enabled| !enabled)),
        separator(),
    ]);
    crate::assets::component_actions(app, e, studio.gesture.inactive_layer, &mut items);
    if e.can_auto_layout() {
        let label = if e.has_auto_layout() {
            "layout-disable"
        } else {
            "layout-enable"
        };
        items.push(shortcut(
            label,
            icons::COLUMNS_3,
            AutoLayout,
            Key::A.with(Shift),
        ));
    }
    items.extend([
        shortcut("group", icons::GROUP, Group, Key::G.with(Secondary)),
        shortcut(
            "ungroup",
            icons::UNGROUP,
            Ungroup,
            Key::G.with(Secondary).with(Shift),
        ),
        MenuItem::submenu(t("arrange"), order),
        MenuItem::submenu(t("align-distribute"), layout),
        MenuItem::submenu(t("flip"), flips),
        crate::export::menu(app, e),
    ]);
    if e.vector_edit.is_some() {
        items.push(super::vector::menu(app));
    }
    if studio.gesture.inactive_layer.is_some() || selected {
        items.extend([
            separator(),
            toggle(app, studio, false),
            toggle(app, studio, true),
            shortcut("delete", icons::TRASH_2, Delete, Key::Delete.into()).destructive(true),
        ]);
    }
    if selected && e.pages.entries.len() > 1 {
        items.push(layers::destinations(app, e));
    }
    (ui::ContextKind::editor(items.len(), separators), items)
}

pub fn menu(app: App, cx: &mut Context<'_>, target: impl IntoElement, source: MenuTarget) -> Div {
    let (open, point) = match source {
        MenuTarget::Canvas => (app.picker.context, app.picker.position),
        MenuTarget::Layers(_) => (cx.signal(false), cx.signal(Origin::default())),
    };
    let open_layers = move |cx: &mut Context<'_>, id, at| {
        cx.update_in_place(app.state, |s| context_target(s, id))?;
        clipboard::refresh(app, cx)?;
        cx.set(point, at)?;
        cx.set(open, true)
    };
    let mut root = div().relative().items_stretch().child(target);
    if app.home.mobile()
        && let MenuTarget::Layers(menu) = source
    {
        // Touch points are view-local, while the menu is anchored inside the list.
        let origin = std::rc::Rc::new(Cell::new(Origin::default()));
        let bounds = origin.clone();
        root = root
            .paint(move |cx| {
                bounds.set(cx.view_bounds().origin);
                Ok(())
            })
            .on_frame_when(menu.held.map(Option::is_some), move |_, cx| {
                let Some((id, at)) = cx.update_in_place(menu.held, Option::take)? else {
                    return Ok(());
                };
                if !cx.read(app.state)?.gesture.idle() {
                    return Ok(());
                }
                let start = origin.get();
                let local = Origin {
                    x: at.x - start.x,
                    y: at.y - start.y,
                };
                app.after_input(cx, move |cx| open_layers(cx, Some(id), local))
            });
    }
    root.on_context_menu(move |&event, cx| {
        if !cx.read(app.state)?.gesture.idle() {
            return Ok(());
        }
        app.after_input(cx, move |cx| match source {
            MenuTarget::Canvas => super::interaction::open_menu(app, Some(&event), cx),
            MenuTarget::Layers(menu) => {
                let row = *cx.read(menu.hovered)?;
                let id = cx
                    .read(app.state)?
                    .editor()
                    .and_then(|e| e.layer_rows(&e.scene_index()).get(row?).map(|row| row.id));
                open_layers(cx, id, event.local_position())
            }
        })
    })
    .child_when(open, move || {
        component(move |cx| {
            let mut pos = *cx.read(point).expect("menu position");
            let (picker, trigger) = match source {
                MenuTarget::Canvas => app.picker.command(cx),
                MenuTarget::Layers(_) => None,
            }
            .unzip();
            let (kind, entries) = items(app, cx, source, picker);
            let root = Cell::new(trigger);
            let mut menu = kind.at_pointer(app, entries, open);
            if app.home.mobile() && matches!(source, MenuTarget::Canvas) {
                // Keep the scrollable menu and its submenus above the system gesture bar.
                let size = cx.read(app.state).expect("workspace").gesture.size.get();
                let height = size.height.get();
                let limit = (height - 24.).clamp(64., 464.);
                if pos.y.get() > height / 2. {
                    pos.y = pos.y.max(px(limit + 12.));
                    menu = menu.placement(solor::OverlayPlacement::Above);
                } else {
                    pos.y = pos.y.min(px((height - limit - 12.).max(0.)));
                }
                menu = menu.max_height(px(limit));
            }
            let menu = menu
                .on_open_change(move |visible, cx| {
                    if !visible && matches!(source, MenuTarget::Canvas) {
                        app.picker.finish(cx)?;
                    }
                    Ok(())
                })
                .decorate(move |panel, _| {
                    // Only the root menu owns the layer picker.
                    let panel = if let Some(trigger) = root.take() {
                        trigger.attach(app, panel, kind)
                    } else {
                        panel
                    };
                    kind.panel(panel, open)
                });
            div().absolute().left(pos.x + px(4.)).top(pos.y).child(menu)
        })
    })
}
