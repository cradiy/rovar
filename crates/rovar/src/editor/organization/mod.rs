use super::*;
use crate::scene::layer::{LayerGroup, LayerState};
use std::collections::BTreeSet;
mod controls;

#[derive(Default)]
pub(super) struct LayerDrag {
    pub ids: Vec<usize>,
    pub target: Option<(usize, bool)>, // true means above in the layer list
    pub moved: bool,
}

impl Workspace {
    // Place the group's hit area below its children, at the group's own layer depth.
    pub(super) fn group_element(
        &self,
        id: usize,
        rect: Rect,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        if !self.layer_editable(id) {
            return None;
        }
        let position = self.view.screen(point(rect.x, rect.y));
        Some(
            div()
                .id(("canvas-group", id))
                .debug_selector(move || format!("canvas-group-{id}"))
                .absolute()
                .left(px(position.x))
                .top(px(position.y))
                .w(px(rect.width * self.view.zoom))
                .h(px(rect.height * self.view.zoom))
                .cursor(gpui::CursorStyle::OpenHand)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                        if this.space_down {
                            this.begin(
                                GestureKind::Pan {
                                    original: this.view.pan,
                                },
                                event.position,
                                event.button,
                                window,
                                cx,
                            );
                            return;
                        }
                        if this.selection_pointer(id, event, window, cx) {
                            return;
                        }
                        this.set_selection(BTreeSet::from([id]), cx);
                        this.batch_before = this.before_geometry();
                        this.begin(
                            GestureKind::SelectionMove,
                            event.position,
                            event.button,
                            window,
                            cx,
                        );
                    }),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                        this.open_context_menu(Some(id), false, event.position, window, cx);
                        cx.stop_propagation();
                    }),
                )
                .into_any_element(),
        )
    }

    pub(super) fn group_selection(&mut self, cx: &mut Context<Self>) {
        self.group_selection_with(None, cx);
    }

    pub(super) fn group_selection_with(
        &mut self,
        operation: Option<crate::scene::boolean::Operation>,
        cx: &mut Context<Self>,
    ) {
        let ids = self.selection_ids();
        if ids.len() < 2 {
            return;
        }
        let Some(parent) = self.common_parent(&ids) else {
            return;
        };
        let Ok(board) = self.hierarchy.container_board(&self.boards, parent) else {
            return;
        };
        if !ids.iter().all(|id| self.layer_editable(*id)) {
            return;
        }
        self.seal_text_edits(cx);
        let before = self.snapshot_hierarchy();
        let id = self.next_id;
        self.next_id += 1;
        let order = self.ordered_children(parent);
        let order = self.hierarchy.group(
            id,
            LayerGroup {
                boolean: operation,
                mask: None,
                uid: uuid::Uuid::new_v4(),
                name: operation.map_or_else(
                    || crate::i18n::message("group-name", &[("id", id.to_string())]),
                    |op| crate::i18n::t(op.key()).to_owned(),
                ),
                board,
                layer: LayerState::default(),
            },
            parent,
            &ids,
            order,
        );
        for child in ids {
            self.refresh_constraints(child);
        }
        self.set_sibling_order(&order);
        self.set_selection(BTreeSet::from([id]), cx);
        self.history.borrow_mut().record(vec![before], None);
        cx.notify();
    }

    pub(super) fn ungroup_selection(&mut self, cx: &mut Context<Self>) {
        let groups: Vec<_> = self
            .selection_ids()
            .into_iter()
            .filter(|id| self.hierarchy.groups.contains_key(id))
            .collect();
        if groups.is_empty() {
            return;
        }
        self.seal_text_edits(cx);
        let before = self.snapshot_hierarchy();
        let mut selected = self.selection_ids();
        for id in groups {
            let parent = self.layer_parent(id);
            let children = self.ordered_children(Some(id));
            let order = self.ordered_children(parent);
            let order = self.hierarchy.ungroup(id, &children, order);
            for child in &children {
                self.refresh_constraints(*child);
            }
            self.shape_paths.borrow_mut().remove(&id);
            self.set_sibling_order(&order);
            selected.remove(&id);
            selected.extend(children);
        }
        self.boolean_cache.borrow_mut().retain(&self.hierarchy);
        self.set_selection(selected, cx);
        self.history.borrow_mut().record(vec![before], None);
        cx.notify();
    }

    pub(super) fn shift_layers(&mut self, forward: bool, edge: bool, cx: &mut Context<Self>) {
        let selected = self.selection_ids();
        let Some(parent) = self.common_parent(&selected) else {
            return;
        };
        let Some(ids) = rovar_core::layer::order::shift(
            self.ordered_children(parent),
            &selected,
            forward,
            edge,
        ) else {
            return;
        };
        let before = self.snapshot_hierarchy();
        self.seal_text_edits(cx);
        self.set_sibling_order(&ids);
        self.history.borrow_mut().record(vec![before], None);
        cx.notify();
    }

    pub(super) fn layer_name(&self, id: usize, cx: &gpui::App) -> String {
        if let Some(name) = self.hierarchy.names.get(&id) {
            return name.clone();
        }
        if let Some(g) = self.hierarchy.groups.get(&id) {
            return g.name.clone();
        }
        if let Some(b) = self.boards.iter().find(|b| b.id == id) {
            return b.name.clone();
        }
        if let Some(s) = self.shapes.iter().find(|s| s.id == id) {
            return s.name.clone();
        }
        self.texts
            .iter()
            .find(|t| t.id == id)
            .map(|t| {
                t.editor
                    .read(cx)
                    .content
                    .chars()
                    .take(64)
                    .map(|c| if c.is_whitespace() { ' ' } else { c })
                    .collect::<String>()
            })
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| crate::i18n::message("text-name", &[("id", id.to_string())]))
    }

    pub(super) fn prune_hierarchy(&mut self) {
        let ids = self.model.prune_hierarchy();
        self.shape_paths
            .borrow_mut()
            .retain(|id, _| ids.contains(id));
    }
}

impl Workspace {
    pub(super) fn reparent_group(&mut self, id: usize) {
        if self.hierarchy.parents.contains_key(&id) {
            return;
        }
        let descendants = self.descendants(&BTreeSet::from([id]));
        // Frames inside a group keep their independent coordinate systems.
        if descendants
            .iter()
            .any(|id| self.boards.iter().any(|b| b.id == *id))
        {
            return;
        }
        let Some(rect) = self.group_bounds(id) else {
            return;
        };
        let board = self.board_at(point(rect.x + rect.width / 2., rect.y + rect.height / 2.));
        let board = board.filter(|board| self.component_parent_allowed(id, Some(*board)));
        let origin = self.parent_origin(board);
        let positions: Vec<_> = descendants
            .iter()
            .filter(|id| !self.hierarchy.groups.contains_key(id))
            .filter_map(|id| self.world_rect(*id).map(|r| (*id, r)))
            .collect();
        for (id, mut rect) in positions {
            rect.x -= origin.x;
            rect.y -= origin.y;
            self.set_object_geometry(id, board, rect);
        }
        self.model
            .hierarchy
            .rebase_groups(&self.model.boards, &descendants, board);
    }
}

#[cfg(test)]
mod tests;
