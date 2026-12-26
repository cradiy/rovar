use super::*;
use std::collections::HashMap;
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
}
