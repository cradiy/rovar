use crate::geometry::Rect;
use std::{collections::HashMap, rc::Rc};
mod spatial;
mod tree;
pub use tree::{sort_children, visible_layers};

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Board,
    Shape,
    Text,
    Group,
}

#[derive(Clone, PartialEq)]
pub struct Node {
    pub kind: Kind,
    pub id: usize,
    pub board: Option<usize>,
    pub rect: Option<Rect>,
    pub rotation: f32,
    pub hidden: bool,
    pub outset: f32,
    pub unbounded: bool,
}

pub struct Index {
    pub boards: HashMap<usize, usize>,
    pub shapes: HashMap<usize, usize>,
    pub texts: HashMap<usize, usize>,
    pub groups: HashMap<usize, Rect>,
    pub order: Vec<usize>,
    pub included: std::collections::BTreeSet<usize>,
    positions: HashMap<usize, usize>,
    spatial: spatial::SpatialIndex,
    unbounded: Vec<usize>,
}

impl Index {
    pub fn visible_order(
        &self,
        mut viewport: Rect,
        zoom: f32,
        retained: impl Iterator<Item = usize>,
    ) -> Vec<usize> {
        if viewport.width <= 0. || viewport.height <= 0. {
            return self.order.clone();
        }
        // Cover screen-space handles, rotated margins and the 100px frame title
        // hit area. Exact visibility is still checked when building each element.
        let margin = 144. / zoom;
        viewport.x -= margin;
        viewport.y -= margin;
        viewport.width += margin * 2.;
        viewport.height += margin * 2.;
        let mut positions = self.unbounded.clone();
        self.spatial.query(viewport, &mut positions);
        positions.extend(retained.filter_map(|id| self.positions.get(&id).copied()));
        positions.sort_unstable();
        positions.dedup();
        positions.into_iter().map(|i| self.order[i]).collect()
    }
}

#[derive(Default)]
pub struct Cache {
    nodes: Vec<Node>,
    order: Vec<usize>,
    parents: std::collections::BTreeMap<usize, usize>,
    raised: Vec<usize>,
    index: Option<Rc<Index>>,
}
impl Cache {
    pub fn current(&self) -> Option<&Rc<Index>> {
        self.index.as_ref()
    }
    pub fn resolve<I: Iterator<Item = Node>>(
        &mut self,
        nodes: impl Fn() -> I,
        order: &[usize],
        parents: &std::collections::BTreeMap<usize, usize>,
        raised: &[usize],
    ) -> Rc<Index> {
        if let Some(index) = &self.index
            && self.order == *order
            && self.parents == *parents
            && self.raised == *raised
            && nodes().eq(self.nodes.iter().cloned())
        {
            return index.clone();
        }
        self.nodes = nodes().collect();
        order.clone_into(&mut self.order);
        self.parents.clone_from(parents);
        raised.clone_into(&mut self.raised);
        let boards: HashMap<_, _> = self
            .nodes
            .iter()
            .filter(|n| n.kind == Kind::Board)
            .filter_map(|n| Some((n.id, n.rect?)))
            .collect();
        let (order, groups) = tree::layout(&self.nodes, parents, order, raised, &boards);
        let mut index = Index {
            boards: HashMap::new(),
            shapes: HashMap::new(),
            texts: HashMap::new(),
            groups,
            included: order.iter().copied().collect(),
            positions: order.iter().enumerate().map(|(i, id)| (*id, i)).collect(),
            order,
            spatial: Default::default(),
            unbounded: Vec::new(),
        };
        for node in &self.nodes {
            let map = match node.kind {
                Kind::Board => &mut index.boards,
                Kind::Shape => &mut index.shapes,
                Kind::Text => &mut index.texts,
                Kind::Group => continue,
            };
            map.insert(node.id, map.len());
        }
        let mut entries = Vec::new();
        for node in &self.nodes {
            let Some(&position) = index.positions.get(&node.id) else {
                continue;
            };
            if node.unbounded {
                index.unbounded.push(position);
                continue;
            }
            let mut rect = if let Some(mut rect) = node.rect {
                if let Some(board) = node.board.and_then(|id| boards.get(&id)) {
                    rect.x += board.x;
                    rect.y += board.y;
                }
                rect
            } else if let Some(rect) = index.groups.get(&node.id) {
                *rect
            } else {
                continue;
            };
            rect.x -= node.outset;
            rect.y -= node.outset;
            rect.width += node.outset * 2.;
            rect.height += node.outset * 2.;
            let rotation = if matches!(node.kind, Kind::Shape | Kind::Text) {
                node.rotation
            } else {
                0.
            };
            entries.push((position, crate::geometry::bounds(rect, rotation)));
        }
        index.spatial = spatial::SpatialIndex::new(entries);
        let index = Rc::new(index);
        self.index = Some(index.clone());
        index
    }
}
