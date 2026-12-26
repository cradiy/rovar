//! Presentation geometry is in document coordinates, including nested clips and scroll offsets.
mod bars;
mod hit;
mod hover;
use super::ScrollAxis;
use crate::{
    editor::Editor,
    geometry::{self, Point, Rect, point},
    scene_index::Index,
};
pub use bars::Bar;
pub use hit::Press;
pub use hover::HoverRegion;
use std::{cell::RefCell, collections::HashMap, rc::Rc};

#[derive(Clone, Default)]
pub struct State {
    pub active: bool,
    pub scrolling: bool,
    pub offsets: HashMap<usize, Point>,
    pub nodes: HashMap<usize, Node>,
    index: Option<Rc<Index>>,
    hit_order: RefCell<Option<Rc<hit::HitOrder>>>,
    roots: Option<[usize; 2]>,
    settings: std::collections::BTreeMap<usize, (ScrollAxis, bool)>,
    dirty: bool,
}

#[derive(Clone)]
pub struct Node {
    pub rect: Rect,
    pub offset: Point,
    pub clip: Option<Rect>,
    pub range: Option<Range>,
    rotation: f32,
    pub ancestors: Vec<usize>,
}

#[derive(Clone, Copy)]
pub struct Range {
    pub min: Point,
    pub max: Point,
    pub axis: ScrollAxis,
}

impl Node {
    pub fn intersects(&self, viewport: Rect, margin: f32) -> bool {
        let mut rect = geometry::bounds(self.rect, self.rotation);
        rect.x -= self.offset.x;
        rect.y -= self.offset.y;
        let area = Rect {
            x: rect.x - margin,
            y: rect.y - margin,
            width: rect.width + margin * 2.,
            height: rect.height + margin * 2.,
        };
        let area = self.clip.map_or(area, |clip| area.intersect(clip));
        !area.intersect(viewport).is_empty()
    }

    pub fn displayed(&self) -> Rect {
        let mut rect = self.rect;
        rect.x -= self.offset.x;
        rect.y -= self.offset.y;
        rect
    }
}

impl State {
    pub fn refresh<A: Clone + PartialEq, T>(
        &mut self,
        editor: &Editor<A, T>,
        roots: Option<[usize; 2]>,
    ) {
        if !self.active {
            return;
        }
        let index = editor.scene_index();
        let settings = editor
            .hierarchy
            .interactions
            .iter()
            .filter(|(_, i)| !i.scroll.is_none() || i.fixed)
            .map(|(id, i)| (*id, (i.scroll, i.fixed)))
            .collect();
        let geometry_changed = !self
            .index
            .as_ref()
            .is_some_and(|old| Rc::ptr_eq(old, &index))
            || self.settings != settings
            || self.roots != roots;
        if !geometry_changed && !self.dirty {
            return;
        }
        self.dirty = false;
        let order: Vec<_> = index
            .order
            .iter()
            .copied()
            .filter(|id| {
                roots.is_none_or(|roots| {
                    roots.contains(id)
                        || editor
                            .ancestors(*id)
                            .iter()
                            .any(|parent| roots.contains(parent))
                })
            })
            .collect();
        let mut nodes: HashMap<_, _> = if geometry_changed {
            order
                .iter()
                .filter_map(|id| {
                    Some((
                        *id,
                        Node {
                            rect: if editor.hierarchy.groups.get(id).is_some_and(|group| {
                                group.mask.is_none()
                                    && group.boolean.is_none()
                                    && !editor.hierarchy.layouts.contains_key(id)
                            }) {
                                index.groups.get(id).copied()?
                            } else {
                                editor.world_rect(*id)?
                            },
                            offset: point(0., 0.),
                            clip: None,
                            rotation: editor.object_rotation(*id),
                            ancestors: editor.ancestors(*id),
                            range: editor
                                .hierarchy
                                .interactions
                                .get(id)
                                .filter(|i| !i.scroll.is_none())
                                .map(|i| Range {
                                    min: point(0., 0.),
                                    max: point(0., 0.),
                                    axis: i.scroll,
                                }),
                        },
                    ))
                })
                .collect()
        } else {
            std::mem::take(&mut self.nodes)
        };
        // Nested viewports contribute their own frame, not their overflowing content.
        if geometry_changed {
            for id in &order {
                if editor.hierarchy.groups.contains_key(id)
                    && !editor.hierarchy.layouts.contains_key(id)
                    && !crate::boolean::is_boolean(&editor.hierarchy, *id)
                {
                    continue;
                }
                let Some(node) = nodes.get(id) else {
                    continue;
                };
                let extent = geometry::bounds(node.rect, node.rotation);
                let ancestors = node.ancestors.clone();
                let mut fixed = editor
                    .hierarchy
                    .interactions
                    .get(id)
                    .is_some_and(|i| i.fixed);
                for parent in ancestors {
                    if let Some(container) = nodes.get_mut(&parent)
                        && let Some(range) = &mut container.range
                    {
                        if !fixed {
                            range.min.x = range.min.x.min(extent.x - container.rect.x);
                            range.min.y = range.min.y.min(extent.y - container.rect.y);
                            range.max.x = range.max.x.max(
                                extent.x + extent.width - container.rect.x - container.rect.width,
                            );
                            range.max.y = range.max.y.max(
                                extent.y + extent.height - container.rect.y - container.rect.height,
                            );
                        }
                        break;
                    }
                    fixed |= editor
                        .hierarchy
                        .interactions
                        .get(&parent)
                        .is_some_and(|i| i.fixed);
                }
            }
        }

        self.scrolling = nodes.values().any(|node| node.range.is_some());
        self.offsets.retain(|id, _| {
            index.included.contains(id) && settings.get(id).is_some_and(|(axis, _)| !axis.is_none())
        });
        for (id, node) in &mut nodes {
            if let Some(range) = &mut node.range {
                if !range.axis.horizontal() {
                    range.min.x = 0.;
                    range.max.x = 0.;
                }
                if !range.axis.vertical() {
                    range.min.y = 0.;
                    range.max.y = 0.;
                }
                let offset = self.offsets.entry(*id).or_insert(point(0., 0.));
                offset.x = offset.x.clamp(range.min.x, range.max.x);
                offset.y = offset.y.clamp(range.min.y, range.max.y);
            }
        }
        // Parents precede children; all geometry is expressed in document units.
        for id in order {
            let mut offset = point(0., 0.);
            let mut clip: Option<Rect> = None;
            let mut fixed = editor
                .hierarchy
                .interactions
                .get(&id)
                .is_some_and(|i| i.fixed);
            let ancestors = nodes
                .get(&id)
                .map(|n| n.ancestors.clone())
                .unwrap_or_default();
            for parent in ancestors {
                if let Some(container) = nodes.get(&parent).filter(|n| n.range.is_some()) {
                    let viewport = container.displayed();
                    clip = Some(clip.map_or(viewport, |clip| clip.intersect(viewport)));
                    if !fixed {
                        offset += self.offsets[&parent];
                    }
                    fixed = false;
                }
                fixed |= editor
                    .hierarchy
                    .interactions
                    .get(&parent)
                    .is_some_and(|i| i.fixed);
            }
            if let Some(node) = nodes.get_mut(&id) {
                node.offset = offset;
                node.clip = clip;
            }
        }
        self.nodes = nodes;
        self.index = Some(index);
        self.settings = settings;
        self.roots = roots;
    }

    pub fn offset(&self, id: usize) -> Point {
        self.nodes
            .get(&id)
            .filter(|_| self.active)
            .map_or(point(0., 0.), |node| node.offset)
    }

    pub fn restore_offsets(&mut self, offsets: HashMap<usize, Point>) {
        self.offsets = offsets;
        self.dirty = true;
    }
    pub fn scroll_by<A: Clone + PartialEq, T>(
        &mut self,
        editor: &Editor<A, T>,
        containers: &[usize],
        mut delta: Point,
    ) -> bool {
        let mut changed = false;
        for id in containers {
            let Some(range) = self.nodes.get(id).and_then(|n| n.range) else {
                continue;
            };
            let offset = self.offsets.entry(*id).or_insert(point(0., 0.));
            let old = *offset;
            offset.x = (old.x + delta.x).clamp(range.min.x, range.max.x);
            offset.y = (old.y + delta.y).clamp(range.min.y, range.max.y);
            let consumed = *offset - old;
            delta -= consumed;
            changed |= consumed != point(0., 0.);
        }
        if changed {
            self.dirty = true;
            self.refresh(editor, self.roots);
        }
        changed
    }

    pub fn scroll_to<A: Clone + PartialEq, T>(&mut self, editor: &Editor<A, T>, target: usize) {
        for container in editor.ancestors(target) {
            let Some(range) = self.nodes.get(&container).and_then(|n| n.range) else {
                continue;
            };
            let Some(target_rect) = self.nodes.get(&target).map(Node::displayed) else {
                break;
            };
            let viewport = self.nodes[&container].displayed();
            let old = self.offsets[&container];
            // A fixed branch does not move with this viewport.
            let mut fixed = false;
            for id in std::iter::once(target)
                .chain(editor.ancestors(target))
                .take_while(|id| *id != container)
            {
                if self.nodes.get(&id).is_some_and(|n| n.range.is_some()) {
                    fixed = false;
                }
                fixed |= editor
                    .hierarchy
                    .interactions
                    .get(&id)
                    .is_some_and(|i| i.fixed);
            }
            if fixed {
                continue;
            }
            let next = point(
                if range.axis.horizontal() {
                    (old.x + target_rect.x - viewport.x).clamp(range.min.x, range.max.x)
                } else {
                    old.x
                },
                if range.axis.vertical() {
                    (old.y + target_rect.y - viewport.y).clamp(range.min.y, range.max.y)
                } else {
                    old.y
                },
            );
            self.offsets.insert(container, next);
            self.dirty = true;
            self.refresh(editor, self.roots);
        }
    }
}
impl<A: Clone + PartialEq, T> Editor<A, T> {
    pub fn playback_visible(&self, scroll: &State, id: usize, viewport: Rect) -> bool {
        let Some(node) = scroll.nodes.get(&id) else {
            return true;
        };
        let margin = self.effect_padding(id) + 32. / self.view.zoom;
        node.intersects(viewport, margin)
    }

    pub fn playback_scroll_containers(&self, scroll: &State, hit: Option<usize>) -> Vec<usize> {
        hit.into_iter()
            .flat_map(|id| std::iter::once(id).chain(self.ancestors(id)))
            .filter(|id| scroll.nodes.get(id).is_some_and(|n| n.range.is_some()))
            .collect()
    }
}
