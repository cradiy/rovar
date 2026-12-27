use super::*;
use crate::layer::LayerGroup;
use std::collections::HashMap;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroupKind {
    Group,
    Mask,
    Boolean(boolean::Operation),
}

impl<A: Clone + PartialEq, T> Editor<A, T> {
    pub fn layer_parent(&self, id: usize) -> Option<usize> {
        self.hierarchy.parents.get(&id).copied().or_else(|| {
            self.hierarchy
                .groups
                .get(&id)
                .and_then(|g| g.board)
                .or_else(|| self.object_rect(id).and_then(|(board, _)| board))
        })
    }

    pub fn ancestors(&self, id: usize) -> Vec<usize> {
        let mut result = Vec::new();
        let mut parent = self.layer_parent(id);
        while let Some(id) = parent {
            if result.contains(&id) {
                break;
            }
            result.push(id);
            parent = self.layer_parent(id);
        }
        result
    }

    pub fn layer_ids(&self) -> Vec<usize> {
        self.boards
            .iter()
            .map(|b| b.id)
            .chain(self.texts.iter().map(|t| t.id))
            .chain(self.shapes.iter().map(|s| s.id))
            .chain(self.hierarchy.groups.keys().copied())
            .collect()
    }

    pub fn hierarchy_children(&self) -> HashMap<Option<usize>, Vec<usize>> {
        let mut children = self.hierarchy_children_unordered();
        crate::scene_index::sort_children(&mut children, &self.hierarchy.order);
        children
    }

    fn hierarchy_children_unordered(&self) -> HashMap<Option<usize>, Vec<usize>> {
        self.hierarchy.children(
            self.boards
                .iter()
                .map(|b| (b.id, None))
                .chain(self.shapes.iter().map(|s| (s.id, s.board)))
                .chain(self.texts.iter().map(|t| (t.id, t.board))),
        )
    }

    pub fn ordered_children(&self, parent: Option<usize>) -> Vec<usize> {
        self.hierarchy_children()
            .remove(&parent)
            .unwrap_or_default()
    }

    pub fn paint_order(&self) -> Vec<usize> {
        self.canvas_layer_order()
            .into_iter()
            .filter(|id| {
                !self.hierarchy.groups.contains_key(id)
                    || crate::boolean::is_boolean(&self.hierarchy, *id)
                    || crate::mask::source(&self.hierarchy, *id).is_some()
                    || self.hierarchy.groups[id].layer.composited()
            })
            .collect()
    }

    pub fn canvas_layer_order(&self) -> Vec<usize> {
        self.scene_index().order.clone()
    }
    pub fn descendants(&self, roots: &BTreeSet<usize>) -> BTreeSet<usize> {
        let children = self.hierarchy_children_unordered();
        let mut visited = crate::layer::descendants(&children, roots.iter().copied());
        for id in roots {
            if !self.hierarchy.groups.contains_key(id) && self.object_info(*id).is_none() {
                visited.remove(id);
            }
        }
        visited
    }

    /// Group appearance edits reach vector leaves, without changing the selection.
    pub fn appearance_targets(&self) -> BTreeSet<usize> {
        let mut targets = self.selection_ids();
        let mut groups = Vec::new();
        targets.retain(|id| {
            if !self.layer_editable(*id) {
                return false;
            }
            if self.hierarchy.groups.contains_key(id) {
                groups.push(*id);
                false
            } else {
                !self
                    .shapes
                    .iter()
                    .any(|s| s.id == *id && s.kind.is_playable())
            }
        });
        if groups.is_empty() {
            return targets;
        }
        let mut ids = BTreeSet::new();
        {
            let children = self.hierarchy_children_unordered();
            while let Some(group) = groups.pop() {
                if !self.hierarchy.groups[&group].layer.editable()
                    || crate::boolean::is_boolean(&self.hierarchy, group)
                {
                    continue;
                }
                let mask = crate::mask::source(&self.hierarchy, group);
                for &id in children.get(&Some(group)).into_iter().flatten() {
                    if Some(id) == mask {
                        continue;
                    }
                    if self.hierarchy.groups.contains_key(&id) {
                        groups.push(id);
                    } else {
                        ids.insert(id);
                    }
                }
            }
        }
        for shape in &self.shapes {
            if ids.contains(&shape.id) && shape.layer.editable() && !shape.kind.is_asset() {
                targets.insert(shape.id);
            }
        }
        targets
    }

    /// Expand groups, but not boards: moving a board already moves its contents.
    pub fn operation_ids(&self) -> BTreeSet<usize> {
        let all = self.descendants(&self.selection_ids());
        all.iter()
            .copied()
            .filter(|id| {
                (!self.hierarchy.groups.contains_key(id) || self.hierarchy.layouts.contains_key(id))
                    && !self.ancestors(*id).iter().any(|p| {
                        all.contains(p)
                            && (self.boards.iter().any(|b| b.id == *p)
                                || self.hierarchy.layouts.contains_key(p))
                    })
            })
            .collect()
    }

    pub fn group_bounds(&self, id: usize) -> Option<Rect> {
        if let Some(source) = crate::mask::source(&self.hierarchy, id)
            && let Some(bounds) = self.mask_outline(source).bounds()
        {
            return Some(bounds);
        }
        if crate::boolean::is_boolean(&self.hierarchy, id)
            && let Some(g) = self.boolean_geometry(id).filter(|g| !g.contours.is_empty())
        {
            let mut rect = g.shape.rect;
            let origin = self.board_origin(g.shape.board);
            rect.x += origin.x;
            rect.y += origin.y;
            return Some(rect);
        }
        if let Some(layout) = self.hierarchy.layouts.get(&id) {
            let mut rect = layout.frame;
            let origin = self.board_origin(self.hierarchy.groups.get(&id)?.board);
            rect.x += origin.x;
            rect.y += origin.y;
            return Some(rect);
        }
        self.scene_index().groups.get(&id).copied()
    }

    pub fn group_target(&self, id: usize) -> usize {
        self.ancestors(id)
            .into_iter()
            .rfind(|p| self.hierarchy.groups.contains_key(p))
            .unwrap_or(id)
    }

    pub fn snapshot_hierarchy(&self) -> Change<A> {
        Change::Hierarchy {
            value: self.hierarchy.clone(),
            selection: self.selection_ids(),
        }
    }

    pub fn common_parent(&self, ids: &BTreeSet<usize>) -> Option<Option<usize>> {
        self.hierarchy
            .common_parent(ids, |id| self.object_rect(id).and_then(|(board, _)| board))
    }

    pub fn can_group(&self) -> bool {
        let ids = self.selection_ids();
        ids.len() > 1 && self.common_parent(&ids).is_some()
    }

    pub fn set_sibling_order(&mut self, ids: &[usize]) {
        self.hierarchy.order =
            crate::layer::order::replace_siblings(self.layer_ids(), &self.hierarchy.order, ids);
        self.prune_masks();
    }

    pub fn prune_hierarchy(&mut self) -> BTreeSet<usize> {
        let children = self.hierarchy_children_unordered();
        self.hierarchy.prune_empty_groups(children);
        let ids: BTreeSet<_> = self.layer_ids().into_iter().collect();
        self.hierarchy.retain_layers(&ids);
        self.prune_masks();
        self.boolean_cache.borrow_mut().retain(&self.hierarchy);
        ids
    }

    pub fn group_selection(&mut self, name: String, kind: GroupKind) -> Option<usize> {
        let ids = self.selection_ids();
        if ids.len() < 2 {
            return None;
        }
        let parent = self.common_parent(&ids)?;
        let board = self.hierarchy.container_board(&self.boards, parent).ok()?;
        if !ids.iter().all(|id| self.layer_editable(*id)) {
            return None;
        }
        let (operation, mask) = match kind {
            GroupKind::Group => (None, None),
            GroupKind::Mask if self.can_mask() => (None, Some(self.mask_candidate()?)),
            GroupKind::Boolean(op) if self.can_boolean() => (Some(op), None),
            _ => return None,
        };
        let before = self.snapshot_hierarchy();
        let id = self.next_id;
        self.next_id += 1;
        let order = self.ordered_children(parent);
        let order = self.hierarchy.group(
            id,
            LayerGroup {
                boolean: operation,
                mask,
                uid: uuid::Uuid::new_v4(),
                name,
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
        self.select_layer(Some(id));
        self.history.borrow_mut().record(vec![before], None);
        Some(id)
    }

    pub fn ungroup_selection(&mut self) -> Vec<usize> {
        let groups: Vec<_> = self
            .selection_ids()
            .into_iter()
            .filter(|id| self.hierarchy.groups.contains_key(id))
            .collect();
        if groups.is_empty() {
            return groups;
        }
        let before = self.snapshot_hierarchy();
        let mut selected = self.selection_ids();
        for &id in &groups {
            let parent = self.layer_parent(id);
            let children = self.ordered_children(Some(id));
            let order = self.ordered_children(parent);
            let order = self.hierarchy.ungroup(id, &children, order);
            for child in &children {
                self.refresh_constraints(*child);
            }
            self.set_sibling_order(&order);
            selected.remove(&id);
            selected.extend(children);
        }
        self.boolean_cache.borrow_mut().retain(&self.hierarchy);
        self.select_layers(selected);
        self.history.borrow_mut().record(vec![before], None);
        groups
    }

    pub fn rename_layer(&mut self, id: usize, name: &str) -> bool {
        let name = name.trim();
        if name.is_empty() || !self.layer_editable(id) {
            return false;
        }
        let change = if self.hierarchy.names.contains_key(&id) {
            if self.hierarchy.names[&id] == name {
                return false;
            }
            let before = self.snapshot_hierarchy();
            self.hierarchy.names.insert(id, name.to_owned());
            before
        } else if let Some((index, board)) =
            self.boards.iter_mut().enumerate().find(|(_, b)| b.id == id)
        {
            if board.name == name {
                return false;
            }
            let before = board.clone();
            name.clone_into(&mut board.name);
            Change::Board {
                id,
                index,
                value: Some(before),
            }
        } else if let Some(changed) = self.edit_shape_at(id, |shape| {
            let changed = shape.name != name;
            name.clone_into(&mut shape.name);
            changed
        }) {
            return changed;
        } else {
            let before = self.snapshot_hierarchy();
            let current = if let Some(group) = self.hierarchy.groups.get_mut(&id) {
                &mut group.name
            } else {
                self.hierarchy.names.entry(id).or_default()
            };
            if current == name {
                return false;
            }
            name.clone_into(current);
            before
        };
        self.history.borrow_mut().record(vec![change], None);
        true
    }

    pub fn move_layers_to(&mut self, ids: &[usize], target: usize, above: bool) -> bool {
        let parent = self.layer_parent(target);
        if ids.iter().any(|&id| self.layer_parent(id) != parent) {
            return false;
        }
        let order = crate::layer::order::move_to(self.ordered_children(parent), ids, target, above);
        self.apply_layer_order(order)
    }

    pub fn shift_layers(&mut self, forward: bool, edge: bool) -> bool {
        let selected = self.selection_ids();
        let Some(parent) = self.common_parent(&selected) else {
            return false;
        };
        let order =
            crate::layer::order::shift(self.ordered_children(parent), &selected, forward, edge);
        self.apply_layer_order(order)
    }

    fn apply_layer_order(&mut self, order: Option<Vec<usize>>) -> bool {
        let Some(ids) = order else { return false };
        let before = self.snapshot_hierarchy();
        self.set_sibling_order(&ids);
        self.history.borrow_mut().record(vec![before], None);
        true
    }

    /// Keep custom group names while switching boolean operations.
    pub fn set_boolean_operation(
        &mut self,
        operation: boolean::Operation,
        label: impl Fn(boolean::Operation) -> &'static str,
    ) -> bool {
        let Some(id) = self.boolean_target().filter(|_| self.can_boolean()) else {
            return false;
        };
        if self.hierarchy.groups[&id].boolean == Some(operation) {
            return false;
        }
        let before = self.snapshot_hierarchy();
        let group = self.hierarchy.groups.get_mut(&id).unwrap();
        if boolean::Operation::ALL
            .iter()
            .any(|op| group.name == label(*op))
        {
            group.name = label(operation).to_owned();
        }
        group.boolean = Some(operation);
        self.history.borrow_mut().record(vec![before], None);
        true
    }
}
