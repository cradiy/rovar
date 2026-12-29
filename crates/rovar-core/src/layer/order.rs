use std::collections::{BTreeSet, HashMap, HashSet};

pub(crate) fn sort_siblings<'a>(lists: impl Iterator<Item = &'a mut Vec<usize>>, order: &[usize]) {
    let rank: HashMap<_, _> = order.iter().enumerate().map(|(i, id)| (*id, i)).collect();
    for list in lists {
        list.sort_unstable_by_key(|id| rank.get(id).map_or((1, *id), |i| (0, *i)));
    }
}

pub fn replace_siblings(mut all: Vec<usize>, order: &[usize], ids: &[usize]) -> Vec<usize> {
    let siblings: HashSet<_> = ids.iter().copied().collect();
    all.retain(|id| !siblings.contains(id));
    sort_siblings(std::iter::once(&mut all), order);
    all.extend_from_slice(ids);
    all
}

pub fn shift(
    mut ids: Vec<usize>,
    selected: &BTreeSet<usize>,
    forward: bool,
    edge: bool,
) -> Option<Vec<usize>> {
    let original = ids.clone();
    if edge {
        let moved: Vec<_> = ids
            .iter()
            .copied()
            .filter(|id| selected.contains(id))
            .collect();
        ids.retain(|id| !selected.contains(id));
        if forward {
            ids.extend(moved);
        } else {
            ids.splice(0..0, moved);
        }
    } else if forward {
        for i in (0..ids.len().saturating_sub(1)).rev() {
            if selected.contains(&ids[i]) && !selected.contains(&ids[i + 1]) {
                ids.swap(i, i + 1);
            }
        }
    } else {
        for i in 1..ids.len() {
            if selected.contains(&ids[i]) && !selected.contains(&ids[i - 1]) {
                ids.swap(i, i - 1);
            }
        }
    }
    (ids != original).then_some(ids)
}

pub fn move_to(
    mut order: Vec<usize>,
    selected: &[usize],
    target: usize,
    above: bool,
) -> Option<Vec<usize>> {
    let original = order.clone();
    let selected: HashSet<_> = selected.iter().copied().collect();
    let moving: Vec<_> = order
        .iter()
        .copied()
        .filter(|id| selected.contains(id))
        .collect();
    order.retain(|id| !selected.contains(id));
    let at = order.iter().position(|id| *id == target)? + usize::from(above);
    order.splice(at..at, moving);
    (order != original).then_some(order)
}

pub(super) fn relocate(order: &mut Vec<usize>, ids: &BTreeSet<usize>, before: Option<usize>) {
    let mut missing = ids.clone();
    let mut moving = Vec::with_capacity(ids.len());
    order.retain(|id| {
        if missing.remove(id) {
            moving.push(*id);
            false
        } else {
            true
        }
    });
    moving.extend(missing);
    let at = before
        .and_then(|target| order.iter().position(|id| *id == target))
        .unwrap_or(order.len());
    order.splice(at..at, moving);
}
