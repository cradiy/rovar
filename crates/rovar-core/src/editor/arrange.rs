use super::*;
use crate::{
    arrangement::{Arrangement, SpacingPlan},
    geometry::Point,
};

impl<A: Clone + PartialEq, T> Editor<A, T> {
    pub fn layout_selection(&self) -> Arrangement {
        let ids = self.selection_ids();
        let board = if ids.len() == 1 {
            ids.first().and_then(|id| self.alignment_board(*id))
        } else {
            None
        };
        let items = ids
            .into_iter()
            .filter_map(|id| self.world_bounds(id).map(|r| (id, r)))
            .collect();
        Arrangement::new(items, board)
    }

    fn alignment_board(&self, id: usize) -> Option<Rect> {
        let board = self
            .hierarchy
            .groups
            .get(&id)
            .and_then(|g| g.board)
            .or_else(|| self.object_rect(id).and_then(|(p, _)| p))?;
        self.boards.iter().find(|b| b.id == board).map(|b| b.rect)
    }

    // A frame or layout group already moves its contents. Translate it only once.
    pub fn translate_root(&mut self, id: usize, delta: Point) {
        if delta == Point::default() {
            return;
        }
        if let Some((parent, mut rect)) = self.object_rect(id) {
            rect.x += delta.x;
            rect.y += delta.y;
            self.set_object_rect(id, parent, rect);
            return;
        }
        let all = self.descendants(&BTreeSet::from([id]));
        for &child in &all {
            if let Some((parent, mut rect)) = self.object_rect(child)
                && parent.is_none_or(|p| !all.contains(&p))
                && !self
                    .ancestors(child)
                    .iter()
                    .any(|p| all.contains(p) && self.hierarchy.layouts.contains_key(p))
            {
                rect.x += delta.x;
                rect.y += delta.y;
                self.set_object_rect(child, parent, rect);
            }
        }
    }

    pub fn spacing_plan(&self) -> Option<SpacingPlan> {
        let ids = &self.multi_selection;
        if ids.len() < 2 {
            return None;
        }
        let parent = self.layer_parent(*ids.first()?);
        if ids.iter().any(|id| {
            !self.layer_editable(*id)
                || self.layer_parent(*id) != parent
                || self.is_layout_flow_item(*id)
        }) {
            return None;
        }
        let rects = ids
            .iter()
            .map(|&id| self.world_bounds(id).map(|r| (id, r)))
            .collect::<Option<Vec<_>>>()?;
        SpacingPlan::new(rects)
    }

    pub fn apply_spacing(&mut self, plan: &SpacingPlan, gap: f32) {
        for (id, target) in plan.positions(gap) {
            if let Some(current) = self.world_bounds(id) {
                self.translate_root(id, plan.delta(current, target));
            }
        }
    }
}
