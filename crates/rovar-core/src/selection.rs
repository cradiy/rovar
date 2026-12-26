pub mod resize;
use crate::geometry::{MAX_SIZE, Point, Rect, around, center, intersects, normalize};
use std::collections::BTreeSet;

pub fn roots(
    mut ids: BTreeSet<usize>,
    mut editable: impl FnMut(usize) -> bool,
    mut ancestors: impl FnMut(usize) -> Vec<usize>,
) -> BTreeSet<usize> {
    ids.retain(|id| editable(*id));
    if ids.len() < 2 {
        return ids;
    }
    ids.iter()
        .copied()
        .filter(|id| !ancestors(*id).iter().any(|p| ids.contains(p)))
        .collect()
}

pub enum PointerAction {
    Toggle(usize),
    SelectChild,
    SelectAndMove(usize),
    MoveSelection,
    Pass,
}

pub fn pointer_action(
    id: usize,
    selected: bool,
    multi: &BTreeSet<usize>,
    direct: bool,
    shift: bool,
    double: bool,
    group: impl FnOnce() -> usize,
) -> PointerAction {
    use PointerAction::*;
    if direct {
        return if shift { Toggle(id) } else { SelectAndMove(id) };
    }
    if double {
        if !shift && (!selected || multi.len() > 1) && group() != id {
            return SelectChild;
        }
    } else if !selected {
        let target = group();
        if target != id {
            return if shift {
                Toggle(target)
            } else {
                SelectAndMove(target)
            };
        }
    }
    if shift {
        Toggle(id)
    } else if !double && multi.contains(&id) {
        MoveSelection
    } else {
        Pass
    }
}

/// The layer picker expands thin targets, while previews use the exact rectangle.
pub fn hit(rect: Rect, angle: f32, world: Point, min_size: f32) -> bool {
    let p = around(world, center(rect), -angle);
    let x = ((min_size - rect.width) / 2.).max(0.);
    let y = ((min_size - rect.height) / 2.).max(0.);
    p.x >= rect.x - x
        && p.x <= rect.x + rect.width + x
        && p.y >= rect.y - y
        && p.y <= rect.y + rect.height + y
}

pub fn drag_rect(start: Point, end: Point) -> Rect {
    let mut delta = end - start;
    delta.x = delta.x.clamp(-MAX_SIZE, MAX_SIZE);
    delta.y = delta.y.clamp(-MAX_SIZE, MAX_SIZE);
    Rect {
        x: start.x + delta.x.min(0.),
        y: start.y + delta.y.min(0.),
        width: delta.x.abs(),
        height: delta.y.abs(),
    }
}

#[derive(Clone)]
pub struct Marquee {
    start: Point,
    pub rect: Rect,
    pub initial: BTreeSet<usize>,
    additive: bool,
}

impl Marquee {
    pub fn new(start: Point, initial: BTreeSet<usize>, additive: bool) -> Self {
        Self {
            start,
            initial,
            additive,
            rect: drag_rect(start, start),
        }
    }
    pub fn update(
        &mut self,
        end: Point,
        zoom: f32,
        boards: impl Iterator<Item = (usize, Rect)>,
        objects: impl Iterator<Item = (usize, Rect, f32)>,
        mut group: impl FnMut(usize) -> usize,
    ) -> Option<BTreeSet<usize>> {
        self.rect = drag_rect(self.start, end);
        let rect = self.rect;
        if rect.width * zoom < 3. && rect.height * zoom < 3. {
            return None;
        }
        let mut ids = if self.additive {
            self.initial.clone()
        } else {
            BTreeSet::new()
        };
        // A frame must be enclosed; dragging inside it selects its children.
        for (id, r) in boards {
            if r.x >= rect.x
                && r.y >= rect.y
                && r.x + r.width <= rect.x + rect.width
                && r.y + r.height <= rect.y + rect.height
            {
                ids.insert(group(id));
            }
        }
        for (id, r, angle) in objects {
            if intersects(r, angle, rect) {
                ids.insert(group(id));
            }
        }
        Some(ids)
    }
}

/// Pointer coordinates are in screen pixels so the dead zones are zoom-independent.
pub fn rotation(
    original: f32,
    pivot: Point,
    start: Point,
    position: Point,
    shift: bool,
) -> Option<f32> {
    let a = start - pivot;
    let b = position - pivot;
    if b.x.hypot(b.y) < 2. {
        return None;
    }
    let moved = position - start;
    if moved.x.hypot(moved.y) < 3. {
        return Some(original);
    }
    let angle = original + normalize((b.y.atan2(b.x) - a.y.atan2(a.x)).to_degrees());
    Some(normalize(if shift {
        (angle / 15.).round() * 15.
    } else {
        angle
    }))
}
