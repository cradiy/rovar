use super::{Kind, Node};
use crate::geometry::{Rect, bounds};
use std::collections::{BTreeMap, HashMap};
type Children = HashMap<Option<usize>, Vec<usize>>;

pub fn sort_children(children: &mut Children, order: &[usize]) {
    let ranks: HashMap<_, _> = order.iter().enumerate().map(|(i, id)| (*id, i)).collect();
    for ids in children.values_mut() {
        ids.sort_unstable_by_key(|id| ranks.get(id).map_or((1, *id), |rank| (0, *rank)));
    }
}

pub fn visible_layers(
    mut children: Children,
    raised: &[usize],
    hidden: &HashMap<usize, bool>,
) -> Vec<usize> {
    if !raised.is_empty() {
        let ranks: HashMap<_, _> = raised.iter().enumerate().map(|(i, id)| (*id, i)).collect();
        for siblings in children.values_mut() {
            siblings.sort_by_key(|id| ranks.get(id).map_or((0, 0), |rank| (1, *rank)));
        }
    }
    let mut result = Vec::new();
    let mut stack = children.remove(&None).unwrap_or_default();
    stack.reverse();
    while let Some(id) = stack.pop() {
        if hidden[&id] {
            continue;
        }
        result.push(id);
        if let Some(ids) = children.get(&Some(id)) {
            stack.extend(ids.iter().rev().copied());
        }
    }
    result
}

pub(super) fn layout(
    nodes: &[Node],
    parents: &BTreeMap<usize, usize>,
    order: &[usize],
    raised: &[usize],
    boards: &HashMap<usize, Rect>,
) -> (Vec<usize>, HashMap<usize, Rect>) {
    let mut children = Children::new();
    let mut hidden = HashMap::with_capacity(nodes.len());
    let mut groups = HashMap::new();
    for n in nodes {
        let parent = parents.get(&n.id).copied().or(n.board);
        children.entry(parent).or_default().push(n.id);
        hidden.insert(n.id, n.hidden);
        if n.kind == Kind::Group {
            groups.insert(n.id, parent);
        }
    }
    sort_children(&mut children, order);
    let order = visible_layers(children, raised, &hidden);
    let mut extents: HashMap<usize, Rect> = HashMap::new();
    // Hidden descendants still contribute to conservative group bounds.
    if !groups.is_empty() {
        for n in nodes.iter().filter(|n| n.kind != Kind::Group) {
            let mut parent = parents.get(&n.id).copied().or(n.board);
            let Some(mut rect) = n.rect else { continue };
            if let Some(origin) = n.board.and_then(|id| boards.get(&id)) {
                rect.x += origin.x;
                rect.y += origin.y;
            }
            let rect = bounds(rect, n.rotation);
            for _ in 0..groups.len() {
                let Some(id) = parent else { break };
                let Some(next) = groups.get(&id) else { break };
                extents
                    .entry(id)
                    .and_modify(|current| {
                        let right = (current.x + current.width).max(rect.x + rect.width);
                        let bottom = (current.y + current.height).max(rect.y + rect.height);
                        current.x = current.x.min(rect.x);
                        current.y = current.y.min(rect.y);
                        current.width = right - current.x;
                        current.height = bottom - current.y;
                    })
                    .or_insert(rect);
                parent = *next;
            }
        }
    }
    (order, extents)
}
