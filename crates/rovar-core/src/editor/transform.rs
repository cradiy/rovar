use super::*;
use crate::geometry::{Point, point};
impl<A: Clone + PartialEq, T> Editor<A, T> {
    pub fn set_object_rect(&mut self, id: usize, parent: Option<usize>, rect: Rect) {
        self.set_object_geometry(id, parent, rect);
        self.refresh_constraints(id);
    }

    pub fn set_object_geometry(&mut self, id: usize, parent: Option<usize>, rect: Rect) {
        if self.hierarchy.groups.contains_key(&id)
            && let Some(layout) = self.hierarchy.layouts.get(&id)
        {
            let delta = point(rect.x - layout.frame.x, rect.y - layout.frame.y);
            let ids = self.descendants(&BTreeSet::from([id]));
            let moving: Vec<_> = ids
                .iter()
                .copied()
                .filter(|child| {
                    *child != id
                        && !self
                            .ancestors(*child)
                            .iter()
                            .any(|p| ids.contains(p) && self.boards.iter().any(|b| b.id == *p))
                })
                .collect();
            for child in moving {
                if let Some(frame) = self
                    .hierarchy
                    .layouts
                    .get_mut(&child)
                    .filter(|_| self.hierarchy.groups.contains_key(&child))
                {
                    frame.frame.x += delta.x;
                    frame.frame.y += delta.y;
                } else if let Some((board, mut child_rect)) = self.object_rect(child) {
                    child_rect.x += delta.x;
                    child_rect.y += delta.y;
                    self.set_object_geometry(child, board, child_rect);
                }
            }
            self.hierarchy.layouts.get_mut(&id).unwrap().frame = rect;
            return;
        }
        if let Some(b) = self.boards.iter_mut().find(|b| b.id == id) {
            b.rect = rect;
        } else if let Some(s) = self.shapes.iter_mut().find(|s| s.id == id) {
            s.board = parent;
            s.rect = rect;
        } else if let Some(t) = self.texts.iter_mut().find(|t| t.id == id) {
            t.board = parent;
            t.rect = rect;
        }
    }

    pub fn before_geometry(&self) -> Vec<Change<A>> {
        let mut ids = self.operation_ids();
        for id in self.selection_ids().into_iter().filter(|id| {
            self.hierarchy.layouts.contains_key(id) && self.hierarchy.groups.contains_key(id)
        }) {
            ids.extend(
                self.descendants(&BTreeSet::from([id]))
                    .into_iter()
                    .filter(|child| {
                        !self.ancestors(*child).iter().any(|p| {
                            self.boards.iter().any(|b| b.id == *p)
                                && self.ancestors(*p).contains(&id)
                        })
                    }),
            );
        }
        self.geometry_changes(ids)
    }

    pub fn geometry_changes(&self, ids: BTreeSet<usize>) -> Vec<Change<A>> {
        ids.into_iter()
            .filter_map(|id| {
                if let Some((index, b)) = self.boards.iter().enumerate().find(|(_, b)| b.id == id) {
                    Some(Change::Board {
                        id,
                        index,
                        value: Some(b.clone()),
                    })
                } else if let Some((index, s)) =
                    self.shapes.iter().enumerate().find(|(_, s)| s.id == id)
                {
                    Some(Change::Shape {
                        id,
                        index,
                        value: Some(Box::new(s.clone())),
                    })
                } else {
                    self.texts
                        .iter()
                        .find(|t| t.id == id)
                        .map(|t| Change::TextRect {
                            id,
                            board: t.board,
                            value: t.rect,
                        })
                }
            })
            .chain(
                (!self.hierarchy.groups.is_empty()
                    || !self.hierarchy.layouts.is_empty()
                    || !self.hierarchy.sizing.is_empty())
                .then(|| self.snapshot_hierarchy()),
            )
            .collect()
    }

    pub fn board_at(&self, p: Point) -> Option<usize> {
        self.paint_order().into_iter().rev().find(|id| {
            self.boards.iter().find(|b| b.id == *id).is_some_and(|b| {
                self.layer_editable(*id)
                    && p.x >= b.rect.x
                    && p.x <= b.rect.x + b.rect.width
                    && p.y >= b.rect.y
                    && p.y <= b.rect.y + b.rect.height
            })
        })
    }

    // Resolve ownership at the end of a drag using the object's center. Convert
    // local coordinates through world space so attaching/detaching never jumps.
    pub fn parent_for_rect(&self, board: Option<usize>, rect: Rect) -> (Option<usize>, Rect) {
        crate::layer::reparent::drop_rect(
            board,
            rect,
            |id| self.board_origin(id),
            |p| self.board_at(p),
        )
    }

    pub fn component_parent_allowed(&self, id: usize, parent: Option<usize>) -> bool {
        if !self
            .descendants(&BTreeSet::from([id]))
            .iter()
            .any(|id| self.hierarchy.components.contains_key(id))
        {
            return true;
        }
        parent.is_none_or(|p| {
            !self.hierarchy.components.contains_key(&p)
                && !self
                    .ancestors(p)
                    .iter()
                    .any(|p| self.hierarchy.components.contains_key(p))
        })
    }
    pub fn avoid_component_nesting(&mut self, root: usize) {
        if !self.component_parent_allowed(root, self.layer_parent(root)) {
            self.hierarchy.parents.remove(&root);
            self.restore_copy_parent(root, None);
        }
    }

    pub fn restore_copy_parent(&mut self, id: usize, parent: Option<usize>) {
        let Ok(board) = self.hierarchy.container_board(&self.boards, parent) else {
            return;
        };
        let ids = self.descendants(&BTreeSet::from([id]));
        let positions: Vec<_> = ids
            .iter()
            .filter_map(|id| {
                self.object_rect(*id)
                    .filter(|(p, _)| p.is_none_or(|p| !ids.contains(&p)))
                    .and_then(|_| self.world_rect(*id).map(|r| (*id, r)))
            })
            .collect();
        let origin = self.board_origin(board);
        for (id, mut rect) in positions {
            if self.boards.iter().any(|b| b.id == id) {
                continue;
            }
            rect.x -= origin.x;
            rect.y -= origin.y;
            self.set_object_rect(id, board, rect);
        }
        for child in &ids {
            if let Some(group) = self.hierarchy.groups.get_mut(child)
                && group.board.is_none_or(|p| !ids.contains(&p))
            {
                group.board = board;
            }
        }
        if let Some(parent) = parent.filter(|p| self.hierarchy.groups.contains_key(p)) {
            self.hierarchy.parents.insert(id, parent);
        }
    }

    pub fn reparent_group(&mut self, id: usize) {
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
        let origin = self.board_origin(board);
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
        self.hierarchy
            .rebase_groups(&self.boards, &descendants, board);
    }
    pub fn move_selection(&mut self, before: &[Change<A>], delta: Point) {
        let moved = self.descendants(&self.selection_ids());
        if let Some(Change::Hierarchy { value, .. }) = before
            .iter()
            .find(|c| matches!(c, Change::Hierarchy { .. }))
        {
            for (id, layout) in &value.layouts {
                if moved.contains(id)
                    && value
                        .groups
                        .get(id)
                        .is_some_and(|g| g.board.is_none_or(|b| !moved.contains(&b)))
                {
                    let frame = &mut self.hierarchy.layouts.get_mut(id).unwrap().frame;
                    frame.x = layout.frame.x + delta.x;
                    frame.y = layout.frame.y + delta.y;
                }
            }
        }
        for change in before {
            let (id, parent, mut rect) = match change {
                Change::Board {
                    id, value: Some(b), ..
                } => (*id, None, b.rect),
                Change::Shape {
                    id, value: Some(s), ..
                } => (*id, s.board, s.rect),
                Change::TextRect { id, board, value } => (*id, *board, *value),
                _ => continue,
            };
            rect.x = (rect.x + delta.x).clamp(-1_000_000., 1_000_000.);
            rect.y = (rect.y + delta.y).clamp(-1_000_000., 1_000_000.);
            self.set_object_rect(id, parent, rect);
        }
    }

    pub fn finish_selection_move(&mut self, before: Vec<Change<A>>) {
        for id in self.selection_ids() {
            if self.is_auto_layout_child(id) {
                self.finish_layout_item_move(id);
                continue;
            }
            if self.hierarchy.groups.contains_key(&id) {
                self.reparent_group(id);
                continue;
            }
            if self.hierarchy.parents.contains_key(&id) {
                continue;
            }
            if self.boards.iter().any(|b| b.id == id) {
                continue;
            }
            if let Some((parent, rect)) = self.object_rect(id) {
                let (parent, rect) = self.parent_for_rect(parent, rect);
                self.set_object_rect(id, parent, rect);
                self.avoid_component_nesting(id);
            }
        }
        for id in self.selection_ids() {
            self.refresh_constraints(id);
        }
        self.history.borrow_mut().record(before, None);
        if self.multi_selection.is_empty() {
            if let Some(text) = self.selected_text() {
                self.selected = text.board;
            } else if let Some(shape) = self.selected_shape() {
                self.selected = shape.board;
            }
        }
    }
}
