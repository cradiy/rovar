use super::*;
use crate::{
    presentation::{Action, Interaction, Trigger},
    shape::ShapeKind,
};
use std::collections::BTreeSet;

pub(super) struct HitOrder {
    index: std::rc::Weak<Index>,
    root: usize,
    layers: Vec<usize>,
    included: BTreeSet<usize>,
}

/// Screen-space gesture with document-space scroll targets captured on press.
pub struct Press<A> {
    start: Point,
    last: Point,
    action: Option<(usize, Action<A>)>,
    containers: Vec<usize>,
    bar: Option<Bar>,
    moved: bool,
}

impl<A: Clone + PartialEq> Press<A> {
    pub fn new(
        position: Point,
        action: Option<(usize, Action<A>)>,
        containers: Vec<usize>,
        bar: Option<Bar>,
    ) -> Self {
        Self {
            start: position,
            last: position,
            action,
            containers,
            bar,
            moved: false,
        }
    }

    pub fn cancel_click(&mut self) {
        self.moved = true;
    }

    pub fn moved(&self, position: Point) -> bool {
        let distance = position - self.start;
        self.moved || distance.x.abs().max(distance.y.abs()) >= 4.
    }

    pub fn drag<T>(
        &mut self,
        editor: &Editor<A, T>,
        scroll: &mut State,
        position: Point,
        zoom: f32,
    ) -> bool {
        let delta = (position - self.last) / zoom;
        self.last = position;
        if !self.moved(position) {
            return false;
        }
        self.moved = true;
        if let Some(bar) = self.bar {
            let delta = if bar.vertical {
                point(0., delta.y * bar.scale)
            } else {
                point(delta.x * bar.scale, 0.)
            };
            scroll.scroll_by(editor, &[bar.container], delta)
        } else {
            scroll.scroll_by(editor, &self.containers, delta * -1.)
        }
    }

    pub fn click(
        self,
        position: Point,
        hit: impl FnOnce() -> Option<(usize, Action<A>)>,
    ) -> Option<(usize, Action<A>)> {
        if self.moved(position) || self.bar.is_some() {
            return None;
        }
        self.action.filter(|action| hit().as_ref() == Some(action))
    }
}

impl<A: Clone + PartialEq, T> Editor<A, T> {
    pub fn playback_target(&self, scroll: &State, root: usize, world: Point) -> Option<usize> {
        if !self.world_rect(root)?.contains(world) {
            return None;
        }
        let index = self.scene_index();
        let cached = scroll
            .index
            .as_ref()
            .is_some_and(|old| Rc::ptr_eq(old, &index));
        let mut hit_order = scroll.hit_order.borrow_mut();
        if hit_order
            .as_ref()
            .is_none_or(|order| order.root != root || order.index.as_ptr() != Rc::as_ptr(&index))
        {
            let layers: Vec<_> = index
                .order
                .iter()
                .copied()
                .filter(|id| *id == root || self.ancestors(*id).contains(&root))
                .collect();
            *hit_order = Some(Rc::new(HitOrder {
                index: Rc::downgrade(&index),
                root,
                included: layers.iter().copied().collect(),
                layers,
            }));
        }
        let order = hit_order.as_ref().unwrap();
        let included = &order.included;
        order.layers.iter().rev().copied().find(|id| {
            let node = cached.then(|| scroll.nodes.get(id)).flatten();
            if self
                .hierarchy
                .interactions
                .get(id)
                .is_some_and(|i| i.pass_through)
                || index
                    .shapes
                    .get(id)
                    .is_some_and(|i| self.shapes[*i].kind == ShapeKind::Audio)
                || crate::boolean::consumed(&self.hierarchy, *id, included)
                || crate::mask::is_source(&self.hierarchy, *id, included)
            {
                return false;
            }
            if self.hierarchy.groups.contains_key(id)
                && !self.hierarchy.layouts.contains_key(id)
                && !crate::boolean::is_boolean(&self.hierarchy, *id)
                && self
                    .hierarchy
                    .interactions
                    .get(id)
                    .is_none_or(|i| i.is_empty())
            {
                return false;
            }
            if scroll
                .nodes
                .get(id)
                .and_then(|n| n.clip)
                .is_some_and(|clip| !clip.contains(world))
            {
                return false;
            }
            let Some(rect) = node
                .filter(|_| {
                    self.hierarchy.groups.get(id).is_none_or(|group| {
                        group.mask.is_none()
                            && group.boolean.is_none()
                            && !self.hierarchy.layouts.contains_key(id)
                    })
                })
                .map(|n| n.rect)
                .or_else(|| self.world_rect(*id))
            else {
                return false;
            };
            let local = world + scroll.offset(*id);
            let p = geometry::around(
                local,
                geometry::center(rect),
                -node.map_or_else(|| self.object_rotation(*id), |n| n.rotation),
            );
            if !rect.contains(p) {
                return false;
            }
            let mut masks = crate::mask::ancestors(&self.hierarchy, *id, included);
            if crate::mask::source(&self.hierarchy, *id).is_some() {
                masks.push(*id);
            }
            if !masks.into_iter().all(|group| {
                let source = crate::mask::source(&self.hierarchy, group).unwrap();
                self.mask_outline(source)
                    .contains(world + scroll.offset(source))
            }) {
                return false;
            }
            if crate::boolean::is_boolean(&self.hierarchy, *id)
                || index
                    .shapes
                    .get(id)
                    .is_some_and(|i| crate::boolean::supported(&self.shapes[*i]))
            {
                crate::mask::outline(
                    &self.hierarchy,
                    &self.shapes,
                    &self.boards,
                    &mut self.boolean_cache.borrow_mut(),
                    *id,
                )
                .contains(local)
            } else {
                true
            }
        })
    }

    pub fn playback_interactions(
        &self,
        hit: usize,
    ) -> impl Iterator<Item = (usize, &Interaction<A>)> {
        std::iter::once(hit)
            .chain(self.ancestors(hit))
            .filter_map(|id| {
                let interaction = self.hierarchy.interactions.get(&id)?;
                (!interaction.pass_through).then_some((id, interaction))
            })
    }

    pub fn playback_action_at(
        &self,
        hit: Option<usize>,
        trigger: Trigger,
    ) -> Option<(usize, Action<A>)> {
        self.playback_interactions(hit?)
            .find_map(|(id, interaction)| interaction.get(trigger).map(|action| (id, action)))
    }
}
