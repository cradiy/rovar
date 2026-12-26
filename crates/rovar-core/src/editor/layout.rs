use super::*;
use crate::{
    auto_layout::{Mode, Sizing},
    geometry::point,
};
impl<A: Clone + PartialEq, T> Editor<A, T> {
    pub fn fix_layout_size(&mut self, id: usize, before: Rect, after: Rect) -> Option<Change<A>> {
        let sizing = self.hierarchy.sizing.get(&id)?;
        let width = before.width != after.width && sizing.width != Mode::Fixed;
        let height = before.height != after.height && sizing.height != Mode::Fixed;
        let constraints = before != after && sizing.constraints.is_some();
        if !width && !height && !constraints {
            return None;
        }
        let change = self.snapshot_hierarchy();
        let sizing = self.hierarchy.sizing.get_mut(&id).unwrap();
        if width {
            sizing.width = Mode::Fixed;
        }
        if height {
            sizing.height = Mode::Fixed;
        }
        self.refresh_constraints(id);
        Some(change)
    }
    pub fn is_layout_flow_item(&self, id: usize) -> bool {
        self.is_auto_layout_child(id) && !self.hierarchy.sizing.get(&id).is_some_and(|s| s.absolute)
    }
    pub fn is_auto_layout_child(&self, id: usize) -> bool {
        self.layer_parent(id)
            .is_some_and(|p| self.hierarchy.layouts.contains_key(&p))
    }
    pub fn reorder_layout_item(&mut self, id: usize) -> Option<Change<A>> {
        if !self.is_layout_flow_item(id) {
            return None;
        }
        let parent = self.layer_parent(id).unwrap();
        let order = self.hierarchy.layouts[&parent].reorder(
            id,
            self.ordered_children(Some(parent)),
            &self.hierarchy.sizing,
            |item| self.world_rect(item),
        )?;
        let before = self.snapshot_hierarchy();
        self.set_sibling_order(&order);
        Some(before)
    }
    pub fn finish_layout_item_move(&mut self, id: usize) -> Option<Change<A>> {
        if !self.is_auto_layout_child(id) {
            return None;
        }
        let parent = self.layer_parent(id)?;
        let bounds = self.world_rect(parent)?;
        let rect = self.world_rect(id)?;
        let center = point(rect.x + rect.width / 2., rect.y + rect.height / 2.);
        if center.x >= bounds.x
            && center.x <= bounds.x + bounds.width
            && center.y >= bounds.y
            && center.y <= bounds.y + bounds.height
        {
            return self.reorder_layout_item(id);
        }
        let before = self.snapshot_hierarchy();
        self.hierarchy.parents.remove(&id);
        if self.hierarchy.groups.contains_key(&id) {
            self.reparent_group(id);
        } else if !self.boards.iter().any(|b| b.id == id) {
            let board = self.board_at(center);
            let origin = self.board_origin(board);
            self.set_object_rect(
                id,
                board,
                Rect {
                    x: rect.x - origin.x,
                    y: rect.y - origin.y,
                    ..rect
                },
            );
        }
        // Preserve the dropped size. Inside another auto-layout board this
        // becomes a free-positioned child instead of snapping into its flow.
        let absolute = self
            .layer_parent(id)
            .is_some_and(|p| self.hierarchy.layouts.contains_key(&p));
        let sizing = self.hierarchy.sizing.entry(id).or_default();
        if sizing.width == Mode::Fill {
            sizing.width = Mode::Fixed;
        }
        if sizing.height == Mode::Fill {
            sizing.height = Mode::Fixed;
        }
        sizing.absolute = absolute;
        if *sizing == Sizing::default() {
            self.hierarchy.sizing.remove(&id);
        }
        if self.selected_text == Some(id) || self.selected_shape == Some(id) {
            self.selected = self.object_rect(id).and_then(|(board, _)| board);
        }
        Some(before)
    }
    pub fn layout_target(&self) -> Option<usize> {
        let ids = self.selection_ids();
        (ids.len() == 1).then(|| *ids.first().unwrap())
    }

    pub fn constraint_geometry(&self, id: usize) -> Option<(Rect, [f32; 2])> {
        let parent = self.layer_parent(id)?;
        if self.is_layout_flow_item(id)
            || !(self.boards.iter().any(|b| b.id == parent)
                || self.hierarchy.layouts.contains_key(&parent))
        {
            return None;
        }
        let bounds = self.world_rect(parent)?;
        let mut rect = self.world_rect(id)?;
        rect.x -= bounds.x;
        rect.y -= bounds.y;
        Some((rect, [bounds.width.max(1.), bounds.height.max(1.)]))
    }

    pub fn refresh_constraints(&mut self, id: usize) {
        let geometry = self.constraint_geometry(id);
        if let Some(sizing) = self.hierarchy.sizing.get_mut(&id)
            && let Some(constraints) = &mut sizing.constraints
        {
            if let Some((rect, parent_size)) = geometry {
                constraints.rect = rect;
                constraints.parent_size = parent_size;
            } else {
                sizing.constraints = None;
            }
        }
    }
}

impl<A, T> Editor<A, T> {
    /// Layout preserves text order and identity. Keep the live input bindings.
    pub fn apply_layout(&mut self, page: Page<A>) {
        self.boards = page.boards;
        self.shapes = page.shapes;
        self.hierarchy = page.hierarchy;
        debug_assert_eq!(self.texts.len(), page.texts.len());
        for (live, text) in self.texts.iter_mut().zip(page.texts) {
            debug_assert_eq!(live.id, text.id);
            live.rect = text.rect;
        }
    }
}
