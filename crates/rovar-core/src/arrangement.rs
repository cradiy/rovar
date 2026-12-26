use crate::geometry::MAX_SIZE;
use crate::geometry::{Point, Rect, point, union};
use crate::measurement::interval;
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug)]
pub enum LayoutAction {
    Left,
    CenterX,
    Right,
    Top,
    CenterY,
    Bottom,
    DistributeX,
    DistributeY,
}
impl LayoutAction {
    pub const ALL: [Self; 8] = [
        Self::Left,
        Self::CenterX,
        Self::Right,
        Self::Top,
        Self::CenterY,
        Self::Bottom,
        Self::DistributeX,
        Self::DistributeY,
    ];
    fn horizontal(self) -> bool {
        matches!(
            self,
            Self::Left | Self::CenterX | Self::Right | Self::DistributeX
        )
    }
    fn distribute(self) -> bool {
        matches!(self, Self::DistributeX | Self::DistributeY)
    }
}

pub struct Arrangement {
    items: Vec<(usize, Rect)>,
    frame: Option<Rect>,
}

impl Arrangement {
    /// A single layer aligns to its containing board, multiple layers to their joint bounds.
    pub fn new(items: Vec<(usize, Rect)>, board: Option<Rect>) -> Self {
        let frame = match items.as_slice() {
            [] => None,
            [_] => board,
            _ => items.iter().map(|(_, rect)| *rect).reduce(union),
        };
        Self { items, frame }
    }

    pub fn supports(&self, action: LayoutAction) -> bool {
        if action.distribute() {
            self.items.len() >= 3
        } else {
            self.frame.is_some()
        }
    }

    pub fn apply(self, action: LayoutAction, mut translate: impl FnMut(usize, Point)) {
        let Some(frame) = self.frame.filter(|_| self.supports(action)) else {
            return;
        };
        let mut rects = self.items;
        let horizontal = action.horizontal();
        let start = |r: Rect| if horizontal { r.x } else { r.y };
        let length = |r: Rect| if horizontal { r.width } else { r.height };
        if action.distribute() {
            rects.sort_by(|a, b| start(a.1).total_cmp(&start(b.1)).then(a.0.cmp(&b.0)));
            let last = rects.last().unwrap().1;
            let first = rects[0].1;
            let gap = (start(last) + length(last)
                - start(first)
                - rects.iter().map(|(_, r)| length(*r)).sum::<f32>())
                / (rects.len() - 1) as f32;
            let mut at = start(first) + length(first) + gap;
            for &(id, rect) in rects.iter().skip(1).take(rects.len() - 2) {
                let delta = at - start(rect);
                translate(
                    id,
                    if horizontal {
                        point(delta, 0.)
                    } else {
                        point(0., delta)
                    },
                );
                at += length(rect) + gap;
            }
        } else {
            for (id, rect) in rects {
                let delta = match action {
                    LayoutAction::Left => frame.x - rect.x,
                    LayoutAction::CenterX => frame.x + (frame.width - rect.width) / 2. - rect.x,
                    LayoutAction::Right => frame.x + frame.width - rect.x - rect.width,
                    LayoutAction::Top => frame.y - rect.y,
                    LayoutAction::CenterY => frame.y + (frame.height - rect.height) / 2. - rect.y,
                    LayoutAction::Bottom => frame.y + frame.height - rect.y - rect.height,
                    _ => unreachable!(),
                };
                translate(
                    id,
                    if horizontal {
                        point(delta, 0.)
                    } else {
                        point(0., delta)
                    },
                );
            }
        }
    }
}

pub struct SpacingPlan {
    axis: usize,
    items: Vec<(usize, Rect)>,
    cross: f32,
}

impl SpacingPlan {
    pub fn new(mut items: Vec<(usize, Rect)>) -> Option<Self> {
        if items.len() < 2 {
            return None;
        }
        for axis in 0..2 {
            let low = items
                .iter()
                .map(|(_, r)| interval(*r, 1 - axis).0)
                .fold(f32::NEG_INFINITY, f32::max);
            let high = items
                .iter()
                .map(|(_, r)| interval(*r, 1 - axis).1)
                .fold(f32::INFINITY, f32::min);
            if low >= high {
                continue;
            }
            items.sort_by(|a, b| {
                interval(a.1, axis)
                    .0
                    .total_cmp(&interval(b.1, axis).0)
                    .then(a.0.cmp(&b.0))
            });
            if items
                .windows(2)
                .any(|pair| interval(pair[0].1, axis).1 > interval(pair[1].1, axis).0 + 0.001)
            {
                continue;
            }
            return Some(Self {
                axis,
                items,
                cross: (low + high) / 2.,
            });
        }
        None
    }

    pub fn axis(&self) -> usize {
        self.axis
    }

    pub fn handles(&self) -> impl Iterator<Item = (Point, f32)> + '_ {
        self.items.windows(2).map(|pair| {
            let end = interval(pair[0].1, self.axis).1;
            let start = interval(pair[1].1, self.axis).0;
            let mid = (start + end) / 2.;
            let pos = if self.axis == 0 {
                point(mid, self.cross)
            } else {
                point(self.cross, mid)
            };
            (pos, start - end)
        })
    }

    pub fn gap(&self, index: usize) -> Option<f32> {
        let pair = self.items.get(index..)?.first_chunk::<2>()?;
        Some(interval(pair[1].1, self.axis).0 - interval(pair[0].1, self.axis).1)
    }

    pub fn ids(&self) -> BTreeSet<usize> {
        self.items.iter().map(|(id, _)| *id).collect()
    }

    /// Within the drag threshold restore the initial, possibly unequal gaps.
    pub fn dragged_gap(&self, original: f32, delta: Point, zoom: f32) -> Option<f32> {
        let distance = if self.axis == 0 { delta.x } else { delta.y };
        (distance.abs() >= 3.).then(|| (original + distance / zoom).round().clamp(0., MAX_SIZE))
    }

    pub fn parse_gap(input: &str) -> Option<f32> {
        input
            .trim()
            .parse::<f32>()
            .ok()
            .filter(|v| (0. ..=MAX_SIZE).contains(v))
    }

    /// Keep the first item anchored and derive every target from the original sizes.
    pub fn positions(&self, gap: f32) -> impl Iterator<Item = (usize, f32)> + '_ {
        let mut next = interval(self.items[0].1, self.axis).0;
        self.items.iter().map(move |&(id, original)| {
            let target = next;
            let (start, end) = interval(original, self.axis);
            next += end - start + gap;
            (id, target)
        })
    }

    pub fn delta(&self, current: Rect, target: f32) -> Point {
        let offset = target - interval(current, self.axis).0;
        if self.axis == 0 {
            point(offset, 0.)
        } else {
            point(0., offset)
        }
    }
}
