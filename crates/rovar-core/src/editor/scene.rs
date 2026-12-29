use super::*;
use crate::{
    geometry::{self, Point, point},
    scene_index::{Index, Kind, Node},
};

impl<A: Clone + PartialEq, T> Editor<A, T> {
    pub fn content_bounds(&self, selection: bool) -> Option<Rect> {
        let index = self.scene_index();
        index
            .order
            .iter()
            .copied()
            .filter(|&id| !selection || self.is_selected(id))
            .filter_map(|id| self.indexed_world_bounds(id, &index))
            .reduce(geometry::union)
    }

    pub fn measurement_target(&self, world: Point) -> Option<usize> {
        let selected = self.selection_ids();
        if selected.is_empty() {
            return None;
        }
        let excluded = self.descendants(&selected);
        let index = self.scene_index();
        index.order.iter().rev().copied().find(|id| {
            !excluded.contains(id)
                && self
                    .indexed_world_rect(*id, &index)
                    .is_some_and(|r| crate::selection::hit(r, self.object_rotation(*id), world, 0.))
        })
    }

    pub fn prepare_snapping(
        &self,
        snapping: &mut crate::snapping::Snapping,
        ids: &BTreeSet<usize>,
        moving_selection: bool,
    ) {
        if !snapping.enabled {
            snapping.clear();
            return;
        }
        let index = self.scene_index();
        let original = ids
            .iter()
            .filter_map(|id| self.indexed_world_bounds(*id, &index))
            .reduce(geometry::union);
        let moving = self.descendants(ids);
        let parent = ids.first().map(|id| self.layer_parent(*id));
        let measure_spacing = moving_selection
            && parent.is_some_and(|parent| ids.iter().all(|id| self.layer_parent(*id) == parent));
        // Do not attract an individual member back to its own group bounds.
        let ancestors: BTreeSet<_> = ids
            .iter()
            .flat_map(|id| self.ancestors(*id))
            .filter(|id| self.hierarchy.groups.contains_key(id))
            .collect();
        let targets = index
            .order
            .iter()
            .copied()
            .filter(|id| !moving.contains(id) && !ancestors.contains(id))
            .filter_map(|id| {
                let rect = self.indexed_world_bounds(id, &index)?;
                Some((
                    rect,
                    measure_spacing && Some(self.layer_parent(id)) == parent,
                ))
            });
        snapping.begin(original, targets);
    }

    // Compare geometry directly: previews can change it before history is committed.
    // Pan, zoom, selection and paint changes reuse the index without rebuilding maps.
    pub fn scene_index(&self) -> Rc<Index> {
        self.scene_index.borrow_mut().resolve(
            || self.geometry_nodes(),
            &self.hierarchy.order,
            &self.hierarchy.parents,
            &self.raised,
        )
    }

    fn geometry_nodes(&self) -> impl Iterator<Item = Node> + '_ {
        self.boards
            .iter()
            .map(|b| (Kind::Board, b.id, None, Some(b.rect), b.layer, 0.))
            .chain(self.shapes.iter().map(|s| {
                (
                    Kind::Shape,
                    s.id,
                    s.board,
                    Some(s.rect),
                    s.layer,
                    crate::path::GeometryKey::outset(s, 1.),
                )
            }))
            .chain(
                self.texts
                    .iter()
                    .map(|t| (Kind::Text, t.id, t.board, Some(t.rect), t.layer, 0.)),
            )
            .chain(self.hierarchy.groups.iter().map(|(id, g)| {
                (
                    Kind::Group,
                    *id,
                    g.board,
                    self.hierarchy.layouts.get(id).map(|layout| layout.frame),
                    g.layer,
                    0.,
                )
            }))
            .map(|(kind, id, board, rect, layer, outset)| Node {
                kind,
                id,
                board,
                rect,
                rotation: layer.rotation,
                hidden: layer.hidden,
                outset: outset
                    + self
                        .hierarchy
                        .effects
                        .get(&id)
                        .map_or(0., |effects| crate::effects::padding(effects)),
                unbounded: kind == Kind::Group
                    && (self.hierarchy.layouts.contains_key(&id)
                        || self
                            .hierarchy
                            .groups
                            .get(&id)
                            .is_some_and(|g| g.boolean.is_some())),
            })
    }
    pub fn board_origin(&self, board: Option<usize>) -> Point {
        board
            .and_then(|id| self.board_by_id(id))
            .map_or(point(0., 0.), |b| point(b.rect.x, b.rect.y))
    }

    pub fn object_rotation(&self, id: usize) -> f32 {
        self.layer_info(id).map_or(0., |(s, _)| s.rotation)
    }
    pub fn world_bounds(&self, id: usize) -> Option<Rect> {
        self.world_rect(id)
            .map(|r| geometry::bounds(r, self.object_rotation(id)))
    }

    pub fn indexed_world_bounds(&self, id: usize, index: &scene_index::Index) -> Option<Rect> {
        self.indexed_world_rect(id, index)
            .map(|r| geometry::bounds(r, self.object_rotation(id)))
    }

    pub fn indexed_world_rect(&self, id: usize, index: &scene_index::Index) -> Option<Rect> {
        if self.hierarchy.groups.contains_key(&id)
            && !self.hierarchy.layouts.contains_key(&id)
            && crate::mask::source(&self.hierarchy, id).is_none()
            && !crate::boolean::is_boolean(&self.hierarchy, id)
        {
            return index.groups.get(&id).copied();
        }
        self.world_rect(id)
    }

    pub fn object_rect(&self, id: usize) -> Option<(Option<usize>, Rect)> {
        if let Some(group) = self.hierarchy.groups.get(&id)
            && let Some(layout) = self.hierarchy.layouts.get(&id)
        {
            return Some((group.board, layout.frame));
        }
        self.object_info(id).map(|(board, rect, _)| (board, rect))
    }

    pub fn world_rect(&self, id: usize) -> Option<Rect> {
        if self.hierarchy.groups.contains_key(&id) {
            return self.group_bounds(id);
        }
        self.object_rect(id).map(|(parent, mut rect)| {
            let origin = self.board_origin(parent);
            rect.x += origin.x;
            rect.y += origin.y;
            rect
        })
    }

    pub fn mask_outline(&self, source: usize) -> Rc<mask::Outline> {
        self.mask_cache.borrow_mut().get(
            &self.hierarchy,
            &self.shapes,
            &self.boards,
            &mut self.boolean_cache.borrow_mut(),
            source,
        )
    }

    pub fn mask_hit(&self, id: usize, world: Point) -> bool {
        let included = self.layer_ids().into_iter().collect();
        self.mask_hit_in(id, world, &included)
    }

    fn mask_hit_in(&self, id: usize, world: Point, included: &BTreeSet<usize>) -> bool {
        let mut groups = mask::ancestors(&self.hierarchy, id, included);
        if mask::source(&self.hierarchy, id).is_some() {
            groups.push(id);
        }
        groups.into_iter().all(|id| {
            let source = mask::source(&self.hierarchy, id).unwrap();
            self.mask_outline(source).contains(world)
        })
    }
    pub fn layers_at(&self, world: Point) -> Vec<usize> {
        let index = self.scene_index();
        let included = std::cell::OnceCell::new();
        index
            .order
            .iter()
            .copied()
            .rev()
            .filter(|id| {
                self.indexed_world_rect(*id, &index).is_some_and(|rect| {
                    crate::selection::hit(
                        rect,
                        self.object_rotation(*id),
                        world,
                        6. / self.view.zoom,
                    )
                })
            })
            .filter(|id| {
                self.mask_hit_in(
                    *id,
                    world,
                    included.get_or_init(|| self.layer_ids().into_iter().collect()),
                )
            })
            .collect()
    }

    pub fn effect_padding(&self, id: usize) -> f32 {
        self.hierarchy.effects.get(&id).map_or(0., |effects| {
            crate::effects::padding(effects) * self.view.zoom
        })
    }

    pub fn prune_masks(&mut self) {
        for (id, group) in &mut self.hierarchy.groups {
            if group
                .mask
                .is_some_and(|source| self.hierarchy.parents.get(&source) != Some(id))
            {
                group.mask = None;
            }
        }
    }
    pub fn selected_mask(&self) -> Option<usize> {
        let ids = self.selection_ids();
        (ids.len() == 1)
            .then(|| *ids.first().unwrap())
            .filter(|id| mask::source(&self.hierarchy, *id).is_some())
    }

    pub fn can_mask(&self) -> bool {
        let ids = self.selection_ids();
        self.can_group()
            && ids
                .iter()
                .all(|id| self.layer_editable(*id) && !self.boards.iter().any(|b| b.id == *id))
            && self.mask_candidate().is_some()
    }

    pub fn mask_candidate(&self) -> Option<usize> {
        let ids = self.selection_ids();
        let parent = self.common_parent(&ids)?;
        let id = self
            .ordered_children(parent)
            .into_iter()
            .find(|id| ids.contains(id))?;
        (boolean::is_boolean(&self.hierarchy, id)
            || self
                .shapes
                .iter()
                .any(|s| s.id == id && boolean::supported(s)))
        .then_some(id)
    }

    pub fn boolean_geometry(&self, id: usize) -> Option<boolean::Geometry<A>> {
        self.boolean_cache
            .borrow_mut()
            .get(&self.hierarchy, &self.shapes, id)
    }

    pub fn boolean_target(&self) -> Option<usize> {
        let ids = self.selection_ids();
        (ids.len() == 1)
            .then(|| *ids.first().unwrap())
            .filter(|id| self.hierarchy.groups.contains_key(id))
    }

    pub fn selected_boolean(&self) -> Option<usize> {
        self.boolean_target()
            .filter(|id| boolean::is_boolean(&self.hierarchy, *id))
    }

    pub fn boolean_property_bounds(&self, id: usize) -> Option<Rect> {
        let g = self.boolean_geometry(id)?;
        let mut rect = g.shape.rect;
        let origin = self.board_origin(g.shape.board);
        rect.x += origin.x;
        rect.y += origin.y;
        if g.contours.is_empty() {
            rect.width = 0.;
            rect.height = 0.;
        }
        Some(rect)
    }

    pub fn boolean_result_empty(&self) -> bool {
        self.selected_boolean().is_some_and(|id| {
            self.boolean_geometry(id)
                .is_none_or(|g| g.contours.is_empty())
        })
    }

    pub fn can_boolean(&self) -> bool {
        let mut ids = self.selection_ids();
        if let Some(id) = self.boolean_target() {
            if !self.layer_editable(id)
                || self.hierarchy.layouts.contains_key(&id)
                || self.hierarchy.groups[&id].mask.is_some()
            {
                return false;
            }
            if boolean::is_boolean(&self.hierarchy, id) {
                return true;
            }
            ids = self.ordered_children(Some(id)).into_iter().collect();
        }
        ids.len() >= 2
            && self.common_parent(&ids).is_some()
            && ids.iter().all(|id| {
                self.layer_editable(*id)
                    && (boolean::is_boolean(&self.hierarchy, *id)
                        || self
                            .shapes
                            .iter()
                            .find(|s| s.id == *id)
                            .is_some_and(boolean::supported))
            })
    }
}
