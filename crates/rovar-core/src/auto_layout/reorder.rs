use super::{Axis, Container, Rect, Sizing};
use std::collections::BTreeMap;

impl Container {
    /// Keep absolutely positioned siblings in their original slots.
    pub fn reorder(
        &self,
        id: usize,
        mut order: Vec<usize>,
        sizing: &BTreeMap<usize, Sizing>,
        world_rect: impl Fn(usize) -> Option<Rect>,
    ) -> Option<Vec<usize>> {
        let axis = self.axis;
        let in_flow = |id: usize| !sizing.get(&id).is_some_and(|s| s.absolute);
        if !in_flow(id) || !order.contains(&id) {
            return None;
        }
        let mut flow: Vec<_> = order.iter().copied().filter(|id| in_flow(*id)).collect();
        if axis == Axis::Grid {
            let moved = world_rect(id)?;
            let center = crate::geometry::center(moved);
            flow.retain(|item| *item != id);
            let closest = flow
                .iter()
                .enumerate()
                .filter_map(|(index, id)| world_rect(*id).map(|rect| (index, rect)))
                .min_by(|(_, a), (_, b)| {
                    let distance = |r: Rect| {
                        (center.x - center.x.clamp(r.x, r.x + r.width)).powi(2)
                            + (center.y - center.y.clamp(r.y, r.y + r.height)).powi(2)
                    };
                    distance(*a).total_cmp(&distance(*b))
                });
            let at = closest.map_or(0, |(index, rect)| {
                let after = center.y > rect.y + rect.height
                    || (center.y >= rect.y && center.x > rect.x + rect.width / 2.);
                index + usize::from(after)
            });
            flow.insert(at, id);
        } else if self.wrap {
            let moved = world_rect(id)?;
            flow.retain(|item| *item != id);
            let spans = |r: Rect| {
                if axis != Axis::Vertical {
                    (r.x + r.width / 2., r.y, r.y + r.height)
                } else {
                    (r.y + r.height / 2., r.x, r.x + r.width)
                }
            };
            let (main, start, end) = spans(moved);
            let cross = (start + end) / 2.;
            let mut lines: Vec<(f32, f32, usize, usize)> = Vec::new();
            for (index, item) in flow.iter().enumerate() {
                let (_, start, end) = spans(world_rect(*item)?);
                if let Some(line) = lines
                    .last_mut()
                    .filter(|line| start < line.1 && end > line.0)
                {
                    line.0 = line.0.min(start);
                    line.1 = line.1.max(end);
                    line.3 = index + 1;
                } else {
                    lines.push((start, end, index, index + 1));
                }
            }
            let at = lines
                .iter()
                .min_by(|a, b| {
                    let distance = |line: &(f32, f32, usize, usize)| {
                        (cross - cross.clamp(line.0, line.1)).abs()
                    };
                    distance(a).total_cmp(&distance(b))
                })
                .map_or(0, |line| {
                    (line.2..line.3)
                        .find(|index| world_rect(flow[*index]).is_some_and(|r| spans(r).0 > main))
                        .unwrap_or(line.3)
                });
            flow.insert(at, id);
        } else {
            flow.sort_by(|a, b| {
                let key = |id| {
                    world_rect(id).map_or(0., |r| {
                        if axis == Axis::Horizontal {
                            r.x + r.width / 2.
                        } else {
                            r.y + r.height / 2.
                        }
                    })
                };
                key(*a).total_cmp(&key(*b))
            });
        }

        let mut changed = false;
        for (slot, next) in order.iter_mut().filter(|slot| in_flow(**slot)).zip(flow) {
            changed |= *slot != next;
            *slot = next;
        }
        changed.then_some(order)
    }
}
