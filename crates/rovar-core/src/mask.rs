//! Vector clipping uses geometry only; mask fills, opacity and effects are ignored.
use super::{
    boolean,
    geometry::{Point, Rect, point},
    layer::Hierarchy,
    shape::{Artboard, Shape},
};

use std::{
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
};

#[derive(PartialEq)]
struct OutlineKey<A> {
    shape: Shape<A>,
    contours: Option<boolean::Contours>,
    origin: Point,
}

pub struct Cache<A>(BTreeMap<usize, (OutlineKey<A>, Rc<Outline>)>);
impl<A> Default for Cache<A> {
    fn default() -> Self {
        Self(BTreeMap::new())
    }
}

impl<A: Clone + PartialEq> Cache<A> {
    pub fn get(
        &mut self,
        h: &Hierarchy<A>,
        shapes: &[Shape<A>],
        boards: &[Artboard<A>],
        booleans: &mut boolean::Cache<A>,
        id: usize,
    ) -> Rc<Outline> {
        let (shape, contours) =
            if let Some(s) = shapes.iter().find(|s| s.id == id && boolean::supported(s)) {
                (s.clone(), None)
            } else if let Some(g) = booleans.get(h, shapes, id) {
                (g.shape, Some(g.contours))
            } else {
                self.0.remove(&id);
                return Rc::default();
            };
        let origin = origin(boards, shape.board);
        let key = OutlineKey {
            shape,
            contours,
            origin,
        };
        if let Some((old, outline)) = self.0.get(&id)
            && *old == key
        {
            return outline.clone();
        }
        let outline = Rc::new(build_outline(&key.shape, key.contours.as_ref(), key.origin));
        self.0.insert(id, (key, outline.clone()));
        outline
    }

    pub fn outlines(
        &mut self,
        h: &Hierarchy<A>,
        shapes: &[Shape<A>],
        boards: &[Artboard<A>],
        booleans: &mut boolean::Cache<A>,
        active: &BTreeSet<usize>,
    ) -> BTreeMap<usize, Rc<Outline>> {
        let sources: BTreeMap<_, _> = h
            .groups
            .keys()
            .filter_map(|id| source(h, *id).map(|source| (*id, source)))
            .collect();
        let retained: BTreeSet<_> = sources.values().copied().collect();
        self.0.retain(|id, _| retained.contains(id));
        sources
            .into_iter()
            .filter(|(id, _)| active.contains(id))
            .map(|(id, source)| (id, self.get(h, shapes, boards, booleans, source)))
            .collect()
    }
}

pub fn source<A>(h: &Hierarchy<A>, group: usize) -> Option<usize> {
    h.groups
        .get(&group)?
        .mask
        .filter(|id| h.parents.get(id) == Some(&group))
}

/// Ancestor masks apply only when the group belongs to the requested render root.
pub fn ancestors<A>(h: &Hierarchy<A>, id: usize, included: &BTreeSet<usize>) -> Vec<usize> {
    let mut result = Vec::new();
    let mut next = h.parents.get(&id).copied();
    let mut seen = BTreeSet::new();
    while let Some(parent) = next.filter(|p| seen.insert(*p)) {
        if included.contains(&parent) && source(h, parent).is_some() {
            result.push(parent);
        }
        next = h.parents.get(&parent).copied();
    }
    result
}

pub fn is_source<A>(h: &Hierarchy<A>, id: usize, included: &BTreeSet<usize>) -> bool {
    let mut child = id;
    let mut seen = BTreeSet::new();
    while let Some(parent) = h.parents.get(&child).filter(|p| seen.insert(**p)) {
        if included.contains(parent) && source(h, *parent) == Some(child) {
            return true;
        }
        child = *parent;
    }
    false
}

#[derive(Clone, Default, PartialEq)]
pub struct Outline(pub Vec<Vec<Point>>);

impl Outline {
    pub fn contains(&self, p: Point) -> bool {
        let mut inside = false;
        for contour in &self.0 {
            for (a, b) in contour
                .iter()
                .zip(contour.iter().cycle().skip(1))
                .take(contour.len())
            {
                if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x
                {
                    inside = !inside;
                }
            }
        }
        inside
    }
    pub fn bounds(&self) -> Option<Rect> {
        let mut points = self.0.iter().flatten();
        let first = points.next()?;
        let (mut l, mut t, mut r, mut b) = (first.x, first.y, first.x, first.y);
        for p in points {
            l = l.min(p.x);
            t = t.min(p.y);
            r = r.max(p.x);
            b = b.max(p.y);
        }
        Some(Rect {
            x: l,
            y: t,
            width: r - l,
            height: b - t,
        })
    }
}

pub fn outline<A: Clone + PartialEq>(
    h: &Hierarchy<A>,
    shapes: &[Shape<A>],
    boards: &[Artboard<A>],
    cache: &mut boolean::Cache<A>,
    id: usize,
) -> Outline {
    if let Some(shape) = shapes.iter().find(|s| s.id == id && boolean::supported(s)) {
        build_outline(shape, None, origin(boards, shape.board))
    } else if let Some(g) = cache.get(h, shapes, id) {
        build_outline(&g.shape, Some(&g.contours), origin(boards, g.shape.board))
    } else {
        Outline::default()
    }
}

fn origin<A>(boards: &[Artboard<A>], board: Option<usize>) -> Point {
    board
        .and_then(|id| boards.iter().find(|b| b.id == id))
        .map_or(point(0., 0.), |b| point(b.rect.x, b.rect.y))
}

fn build_outline<A>(
    shape: &Shape<A>,
    contours: Option<&boolean::Contours>,
    origin: Point,
) -> Outline {
    let rect = shape.rect;
    if let Some(contours) = contours {
        Outline(
            contours
                .iter()
                .map(|c| {
                    c.iter()
                        .map(|p| {
                            point(rect.x + p.x * rect.width, rect.y + p.y * rect.height) + origin
                        })
                        .collect()
                })
                .collect(),
        )
    } else {
        Outline(vec![
            boolean::flatten(shape)
                .into_iter()
                .map(|[x, y]| point(x as f32, y as f32) + origin)
                .collect(),
        ])
    }
}

pub fn outlines<A: Clone + PartialEq>(
    h: &Hierarchy<A>,
    shapes: &[Shape<A>],
    boards: &[Artboard<A>],
    cache: &mut boolean::Cache<A>,
) -> BTreeMap<usize, Outline> {
    h.groups
        .keys()
        .filter_map(|id| source(h, *id).map(|s| (*id, outline(h, shapes, boards, cache, s))))
        .collect()
}

pub fn clip_bounds(mut rect: Rect, masks: impl IntoIterator<Item = Option<Rect>>) -> Option<Rect> {
    for mask in masks {
        let mask = mask?;
        let r = (rect.x + rect.width).min(mask.x + mask.width);
        let b = (rect.y + rect.height).min(mask.y + mask.height);
        rect.x = rect.x.max(mask.x);
        rect.y = rect.y.max(mask.y);
        rect.width = (r - rect.x).max(0.);
        rect.height = (b - rect.y).max(0.);
        if rect.width == 0. || rect.height == 0. {
            return None;
        }
    }
    Some(rect)
}
