use super::{Hierarchy, order};
use crate::{
    components,
    document::Page,
    geometry::{Point, Rect},
    shape::Artboard,
};
use std::collections::{BTreeMap, BTreeSet};

type Mapping = BTreeMap<usize, usize>;

fn selected<T: Clone>(items: &BTreeMap<usize, T>, ids: &BTreeSet<usize>) -> BTreeMap<usize, T> {
    items
        .iter()
        .filter(|(id, _)| ids.contains(id))
        .map(|(&id, v)| (id, v.clone()))
        .collect()
}

fn remap<T>(items: BTreeMap<usize, T>, nodes: &Mapping) -> BTreeMap<usize, T> {
    items.into_iter().map(|(id, v)| (nodes[&id], v)).collect()
}

impl<A: Clone> Hierarchy<A> {
    /// Keep outgoing links until the destination page is known.
    pub fn fragment(&self, ids: &BTreeSet<usize>, boards: &[Artboard<A>]) -> Self {
        let mut result = self.subset(ids);
        result.start = None;
        result.rebase_groups(boards, ids, None);
        result
    }

    pub(crate) fn subset(&self, ids: &BTreeSet<usize>) -> Self {
        Self {
            start: self.start.filter(|id| ids.contains(id)),
            groups: selected(&self.groups, ids),
            parents: self
                .parents
                .iter()
                .filter(|(id, p)| ids.contains(id) && ids.contains(p))
                .map(|(&id, &p)| (id, p))
                .collect(),
            names: selected(&self.names, ids),
            order: self
                .order
                .iter()
                .copied()
                .filter(|id| ids.contains(id))
                .collect(),
            layouts: selected(&self.layouts, ids),
            sizing: selected(&self.sizing, ids),
            exports: selected(&self.exports, ids),
            effects: selected(&self.effects, ids),
            interactions: selected(&self.interactions, ids),
            components: selected(&self.components, ids),
        }
    }

    /// Rebuild references for a clipboard fragment or normalized component template.
    pub(crate) fn remapped(
        mut self,
        nodes: &Mapping,
        offset: Point,
        external: Option<usize>,
        keep: impl Fn(usize) -> bool,
    ) -> Self {
        for (id, g) in &mut self.groups {
            if g.board.is_none()
                && let Some(layout) = self.layouts.get_mut(id)
            {
                layout.frame.x += offset.x;
                layout.frame.y += offset.y;
            }
            g.board = g.board.and_then(|p| nodes.get(&p).copied()).or(external);
            g.mask = g.mask.and_then(|p| nodes.get(&p).copied());
        }
        Self {
            groups: remap(self.groups, nodes),
            parents: self
                .parents
                .into_iter()
                .map(|(id, p)| (nodes[&id], nodes[&p]))
                .collect(),
            names: remap(self.names, nodes),
            layouts: remap(self.layouts, nodes),
            sizing: remap(self.sizing, nodes),
            exports: remap(self.exports, nodes),
            effects: remap(self.effects, nodes),
            order: self.order.into_iter().map(|id| nodes[&id]).collect(),
            start: self.start.and_then(|id| nodes.get(&id).copied()),
            interactions: self
                .interactions
                .into_iter()
                .filter_map(|(id, action)| {
                    let action = action.remap(|target| {
                        nodes
                            .get(&target)
                            .copied()
                            .or_else(|| keep(target).then_some(target))
                    })?;
                    Some((*nodes.get(&id)?, action))
                })
                .collect(),
            components: Default::default(),
        }
    }

    pub fn append_fragment(&mut self, mut fragment: Self) {
        self.groups.append(&mut fragment.groups);
        self.parents.append(&mut fragment.parents);
        self.names.append(&mut fragment.names);
        self.layouts.append(&mut fragment.layouts);
        self.sizing.append(&mut fragment.sizing);
        self.exports.append(&mut fragment.exports);
        self.effects.append(&mut fragment.effects);
        self.interactions.append(&mut fragment.interactions);
        self.components.append(&mut fragment.components);
        self.order.append(&mut fragment.order);
    }
}

/// One allocation for mixed layer types keeps their relative order stable.
fn allocate(ids: BTreeSet<usize>, next: &mut usize) -> Option<Mapping> {
    let end = next.checked_add(ids.len())?;
    let map = ids.into_iter().zip(*next..end).collect();
    *next = end;
    Some(map)
}

pub struct Copies {
    pub nodes: Mapping,
    offset: Point,
    existing: Vec<usize>,
    same_page: bool,
}

impl Copies {
    pub fn new(
        ids: BTreeSet<usize>,
        next: &mut usize,
        offset: Point,
        existing: Vec<usize>,
        same_page: bool,
    ) -> Option<Self> {
        Some(Self {
            nodes: allocate(ids, next)?,
            offset,
            existing,
            same_page,
        })
    }

    pub fn place(
        &self,
        board: &mut Option<usize>,
        rect: &mut Rect,
        drop: impl FnOnce(Rect) -> (Option<usize>, Rect),
    ) {
        if let Some(parent) = board {
            *parent = self.nodes[parent];
        } else {
            rect.x += self.offset.x;
            rect.y += self.offset.y;
            (*board, *rect) = drop(*rect);
        }
    }

    pub fn insert<A: Clone>(
        &mut self,
        destination: &mut Hierarchy<A>,
        mut fragment: Hierarchy<A>,
        next: &mut usize,
        duplicate: bool,
    ) {
        let mut copied: Vec<_> = self.nodes.keys().copied().collect();
        order::sort_siblings(std::iter::once(&mut self.existing), &destination.order);
        order::sort_siblings(std::iter::once(&mut copied), &fragment.order);
        let bindings = std::mem::take(&mut fragment.components);
        let mut fragment = fragment.remapped(&self.nodes, self.offset, None, |id| {
            self.same_page && self.existing.contains(&id)
        });
        for group in fragment.groups.values_mut() {
            group.uid = uuid::Uuid::new_v4();
        }
        for (root, mut link) in bindings {
            for id in link.nodes.values_mut() {
                *id = self.nodes.get(id).copied().unwrap_or_else(|| {
                    let reserved = *next;
                    *next += 1;
                    reserved
                });
            }
            if duplicate {
                link.master = false;
            }
            fragment.components.insert(self.nodes[&root], link);
        }
        destination.order = std::mem::take(&mut self.existing);
        fragment.order = copied.into_iter().map(|id| self.nodes[&id]).collect();
        destination.append_fragment(fragment);
    }
}

impl<A: Clone> Page<A> {
    pub fn append_fragment(&mut self, mut fragment: Self) {
        self.next_id = self.next_id.max(fragment.next_id);
        self.boards.append(&mut fragment.boards);
        self.shapes.append(&mut fragment.shapes);
        self.texts.append(&mut fragment.texts);
        self.assets.append(&mut fragment.assets);
        self.hierarchy.append_fragment(fragment.hierarchy);
    }

    pub fn remove_layers(&mut self, removed: &BTreeSet<usize>) {
        self.boards.retain(|n| !removed.contains(&n.id));
        self.shapes.retain(|n| !removed.contains(&n.id));
        self.texts.retain(|n| !removed.contains(&n.id));
        self.assets.retain(|n| !removed.contains(&n.object));
        self.hierarchy.groups.retain(|id, _| !removed.contains(id));
        let remaining = components::ids(self);
        self.hierarchy.retain_layers(&remaining);
    }
}

impl<A: Clone + PartialEq> Page<A> {
    pub fn duplicate_fragment(&self, id: usize, offset: Point) -> anyhow::Result<(Self, usize)> {
        let ids = components::subtree(self, id);
        let bounds = components::bounds(self, id)
            .ok_or_else(|| anyhow::anyhow!("Missing subtree bounds"))?;
        let mut template = components::extract(self, id)?;
        if let Some(sizing) = self.hierarchy.sizing.get(&id) {
            template.hierarchy.sizing.insert(id, *sizing);
        }
        let bindings: Vec<_> = self
            .hierarchy
            .components
            .iter()
            .filter(|(root, _)| ids.contains(root))
            .map(|(root, b)| (*root, b.clone()))
            .collect();
        let mut allocated = ids.clone();
        for (_, binding) in &bindings {
            allocated.extend(binding.nodes.values());
        }
        let mut next = self.next_id;
        let nodes =
            allocate(allocated, &mut next).ok_or_else(|| anyhow::anyhow!("Node limit reached"))?;
        let mut fragment = components::place(
            &template,
            &nodes,
            [bounds.x + offset.x, bounds.y + offset.y],
            None,
        );
        fragment.renew_node_ids();
        // extract/place intentionally discard external links for library templates.
        // A same-page copy keeps those links and remaps only internal destinations.
        fragment.hierarchy.interactions = self
            .hierarchy
            .interactions
            .iter()
            .filter(|(id, _)| ids.contains(id))
            .filter_map(|(id, action)| {
                Some((
                    nodes[id],
                    action.remap(|target| Some(nodes.get(&target).copied().unwrap_or(target)))?,
                ))
            })
            .collect();
        for (root, mut binding) in bindings {
            binding.master = false;
            for id in binding.nodes.values_mut() {
                *id = nodes[id];
            }
            fragment.hierarchy.components.insert(nodes[&root], binding);
        }
        let root = nodes[&id];

        Ok((fragment, root))
    }
}

/// Remove in one pass, retaining original indices in descending order for undo.
pub fn take_layers<T>(
    items: &mut Vec<T>,
    mut remove: impl FnMut(&T) -> bool,
) -> impl Iterator<Item = (usize, T)> {
    let index = std::cell::Cell::new(0);
    let mut removed = Vec::new();
    for item in items.extract_if(.., |item| {
        index.set(index.get() + 1);
        remove(item)
    }) {
        removed.push((index.get() - 1, item));
    }
    removed.into_iter().rev()
}
