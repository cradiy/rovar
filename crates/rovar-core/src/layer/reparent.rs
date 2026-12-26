use super::{Hierarchy, LayerState};
use crate::{
    components,
    document::Page,
    geometry::{Point, Rect, center, point},
    shape::Artboard,
};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReparentError {
    MissingLayer,
    Locked,
    Cycle,
    InstanceBoundary,
    NestedComponent,
    InvalidParent,
    NestedBoard,
    InvalidSibling,
}

fn origin<A>(boards: &[Artboard<A>], board: Option<usize>) -> Point {
    board
        .and_then(|id| boards.iter().find(|b| b.id == id))
        .map_or_else(Point::default, |b| point(b.rect.x, b.rect.y))
}

/// Resolve a drop by the object's center without changing its world position.
pub fn drop_rect(
    board: Option<usize>,
    mut rect: Rect,
    origin: impl Fn(Option<usize>) -> Point,
    board_at: impl FnOnce(Point) -> Option<usize>,
) -> (Option<usize>, Rect) {
    let from = origin(board);
    rect.x += from.x;
    rect.y += from.y;
    let parent = board_at(center(rect));
    let to = origin(parent);
    rect.x -= to.x;
    rect.y -= to.y;
    (parent, rect)
}

impl<A> Hierarchy<A> {
    pub fn container_board(
        &self,
        boards: &[Artboard<A>],
        parent: Option<usize>,
    ) -> Result<Option<usize>, ReparentError> {
        match parent {
            None => Ok(None),
            Some(id) if boards.iter().any(|b| b.id == id) => Ok(Some(id)),
            Some(id) => self
                .groups
                .get(&id)
                .map(|g| g.board)
                .ok_or(ReparentError::InvalidParent),
        }
    }

    /// Descendants of a board moving with the subtree keep their local coordinates.
    pub fn rebase_groups(
        &mut self,
        boards: &[Artboard<A>],
        ids: &BTreeSet<usize>,
        board: Option<usize>,
    ) {
        let destination = origin(boards, board);
        for id in ids {
            let Some(group) = self.groups.get_mut(id) else {
                continue;
            };
            if group.board.is_some_and(|p| ids.contains(&p)) {
                continue;
            }
            if let Some(layout) = self.layouts.get_mut(id) {
                let delta = origin(boards, group.board) - destination;
                layout.frame.x += delta.x;
                layout.frame.y += delta.y;
            }
            group.board = board;
        }
    }
}

impl<A: Clone> Page<A> {
    pub fn layer_state(&self, id: usize) -> Option<LayerState> {
        self.boards
            .iter()
            .find(|n| n.id == id)
            .map(|n| n.layer)
            .or_else(|| self.shapes.iter().find(|n| n.id == id).map(|n| n.layer))
            .or_else(|| self.texts.iter().find(|n| n.id == id).map(|n| n.layer))
            .or_else(|| self.hierarchy.groups.get(&id).map(|n| n.layer))
    }

    pub fn is_layer_locked(&self, id: usize) -> bool {
        let mut current = Some(id);
        while let Some(id) = current {
            if self.layer_state(id).is_some_and(|l| l.locked) {
                return true;
            }
            current = self.parent(id);
        }
        false
    }

    /// Validate the whole move before changing geometry, membership or paint order.
    pub fn reparent(
        &mut self,
        id: usize,
        parent: Option<usize>,
        before: Option<usize>,
    ) -> Result<(), ReparentError> {
        use ReparentError::*;
        if self.layer_state(id).is_none() {
            return Err(MissingLayer);
        }
        let ids = components::subtree(self, id);
        let locked_child = |id: usize, layer: LayerState| layer.locked && ids.contains(&id);
        if self.is_layer_locked(id)
            || self.boards.iter().any(|b| locked_child(b.id, b.layer))
            || self.shapes.iter().any(|s| locked_child(s.id, s.layer))
            || self.texts.iter().any(|t| locked_child(t.id, t.layer))
            || self
                .hierarchy
                .groups
                .iter()
                .any(|(&id, g)| locked_child(id, g.layer))
        {
            return Err(Locked);
        }
        if parent.is_some_and(|p| ids.contains(&p)) {
            return Err(Cycle);
        }
        let owner = |mut ancestor: Option<usize>| {
            while let Some(id) = ancestor {
                if self.hierarchy.components.contains_key(&id) {
                    return Some(id);
                }
                ancestor = self.parent(id);
            }
            None
        };
        let old_owner = owner(self.parent(id));
        let new_owner = owner(parent);
        if old_owner != new_owner
            && old_owner.is_some_and(|id| !self.hierarchy.components[&id].master)
        {
            return Err(InstanceBoundary);
        }
        if new_owner.is_some()
            && ids
                .iter()
                .any(|id| self.hierarchy.components.contains_key(id))
        {
            return Err(NestedComponent);
        }
        if parent.is_some_and(|p| self.is_layer_locked(p)) {
            return Err(Locked);
        }
        let external = self.hierarchy.container_board(&self.boards, parent)?;
        if external.is_some() && self.boards.iter().any(|b| ids.contains(&b.id)) {
            return Err(NestedBoard);
        }
        if let Some(before) = before {
            if self.layer_state(before).is_none()
                || ids.contains(&before)
                || self.parent(before) != parent
            {
                return Err(InvalidSibling);
            }
            if self.is_layer_locked(before) {
                return Err(Locked);
            }
        }

        let destination = origin(&self.boards, external);
        let objects = self
            .shapes
            .iter_mut()
            .map(|s| (s.id, &mut s.board, &mut s.rect))
            .chain(
                self.texts
                    .iter_mut()
                    .map(|t| (t.id, &mut t.board, &mut t.rect)),
            );
        for (child, board, rect) in objects {
            if ids.contains(&child) && board.is_none_or(|p| !ids.contains(&p)) {
                let delta = origin(&self.boards, *board) - destination;
                rect.x += delta.x;
                rect.y += delta.y;
                *board = external;
            }
        }
        self.hierarchy.rebase_groups(&self.boards, &ids, external);
        self.hierarchy.parents.remove(&id);
        if let Some(parent) = parent.filter(|p| self.hierarchy.groups.contains_key(p)) {
            self.hierarchy.parents.insert(id, parent);
        }
        super::order::relocate(&mut self.hierarchy.order, &ids, before);
        Ok(())
    }
}
