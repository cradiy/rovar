use super::{Action, MediaCommand, Trigger};
use crate::{
    document::Page,
    editor::Editor,
    geometry::{Point, Rect, point},
    scene_index::Index,
};
use std::collections::BTreeSet;

/// A connection edits one step, even when the action editor closes during the drag.
pub struct Connection<A> {
    pub source: usize,
    pub trigger: Trigger,
    pub step: usize,
    pub target: Option<(usize, Action<A>)>,
    end: Point,
    property_page: Option<Box<Page<A>>>,
}

pub struct Wire {
    pub from: Point,
    pub first: Point,
    pub last: Point,
    pub to: Point,
    pub direction: f32,
    pub trigger: Trigger,
    pub active: bool,
}

impl Wire {
    fn new(
        from: Point,
        to: Point,
        direction: f32,
        trigger: Trigger,
        active: bool,
        paired: bool,
    ) -> Self {
        let offset = match (paired, trigger) {
            (true, Trigger::Click) => -24.,
            (true, Trigger::Hover) => 24.,
            _ => 0.,
        };
        let bend = ((to.x - from.x).abs() * 0.5).clamp(40., 160.);
        Self {
            from,
            first: from + point(bend, offset),
            last: to + point(bend * direction, offset),
            to,
            direction,
            trigger,
            active,
        }
    }

    pub fn visible(&self, width: f32, height: f32) -> bool {
        let points = [self.from, self.first, self.last, self.to];
        !(points.iter().all(|p| p.x < -9.)
            || points.iter().all(|p| p.y < -9.)
            || points.iter().all(|p| p.x > width + 9.)
            || points.iter().all(|p| p.y > height + 9.))
    }
}

impl<A: Clone + PartialEq> Connection<A> {
    pub fn new<T>(
        editor: &Editor<A, T>,
        source: usize,
        trigger: Trigger,
        step: usize,
        end: Point,
        snapshot: impl FnOnce() -> Page<A>,
    ) -> Self {
        let mut drag = Self {
            source,
            trigger,
            step,
            end,
            target: None,
            property_page: None,
        };
        // A property needs the page to check target compatibility. Capture it once
        // at pointer down instead of cloning the document on each pointer move.
        if matches!(drag.action(editor), Some(Action::SetProperty { .. })) {
            drag.property_page = Some(Box::new(snapshot()));
        }
        drag
    }

    fn action<'e, T>(&self, editor: &'e Editor<A, T>) -> Option<&'e Action<A>> {
        editor
            .hierarchy
            .interactions
            .get(&self.source)?
            .action(self.trigger)?
            .steps()
            .get(self.step)
    }

    pub fn update<T>(&mut self, editor: &Editor<A, T>, world: Point, over_canvas: bool) {
        self.end = world;
        self.target = over_canvas.then(|| self.hit(editor, world)).flatten();
    }

    pub fn finish<T>(self, editor: &mut Editor<A, T>) {
        let Some((_, action)) = self.target else {
            return;
        };
        editor.edit_interaction(self.source, |item| {
            item.edit_steps(self.trigger, |steps| {
                if let Some(step) = steps.get_mut(self.step) {
                    *step = action;
                } else {
                    steps.push(action);
                }
            })
        });
    }

    fn hit<T>(&self, e: &Editor<A, T>, world: Point) -> Option<(usize, Action<A>)> {
        let current = self.action(e);
        let index = e.scene_index();
        index.order.iter().copied().rev().find_map(|id| {
            if id == self.source || !e.indexed_world_bounds(id, &index)?.contains(world) {
                return None;
            }
            match current {
                Some(Action::ScrollTo { .. }) => {
                    return e
                        .scroll_target(id)
                        .then_some((id, Action::ScrollTo { target: id }));
                }
                Some(Action::SetProperty { property, .. }) => {
                    return property
                        .supports(self.property_page.as_deref()?, id)
                        .then(|| {
                            (
                                id,
                                Action::SetProperty {
                                    target: id,
                                    property: property.clone(),
                                },
                            )
                        });
                }
                _ => {}
            }
            if let Some(binding) = e.hierarchy.components.get(&id)
                && binding.master
                && let Ok(target) = uuid::Uuid::parse_str(&binding.component)
                && e.prototype_variants(self.source)
                    .iter()
                    .any(|(id, _)| *id == target)
            {
                return Some((id, Action::ChangeVariant { target }));
            }
            if let Some(shape) = index.shapes.get(&id).map(|&i| &e.shapes[i])
                && shape.kind.is_playable()
            {
                let command = match current {
                    Some(Action::Media { command, .. }) if command.supports(shape.kind) => *command,
                    _ => MediaCommand::Toggle,
                };
                return Some((
                    id,
                    Action::Media {
                        target: id,
                        command,
                    },
                ));
            }
            index.boards.contains_key(&id).then(|| {
                (
                    id,
                    match current {
                        Some(Action::OpenOverlay { settings, .. }) => Action::OpenOverlay {
                            target: id,
                            settings: *settings,
                        },
                        _ => Action::Navigate { target: id },
                    },
                )
            })
        })
    }
}

impl<A: Clone + PartialEq, T> Editor<A, T> {
    pub fn scroll_target(&self, id: usize) -> bool {
        self.ancestors(id).iter().any(|parent| {
            self.hierarchy
                .interactions
                .get(parent)
                .is_some_and(|i| !i.scroll.is_none())
        })
    }

    pub fn connection_frame(&self, id: usize, index: &Index) -> usize {
        if index.boards.contains_key(&id) {
            return id;
        }
        let board = self
            .hierarchy
            .groups
            .get(&id)
            .and_then(|group| group.board)
            .or_else(|| self.object_info(id).and_then(|(board, _, _)| board));
        board
            .filter(|b| index.boards.contains_key(b))
            .or_else(|| {
                self.ancestors(id)
                    .into_iter()
                    .rev()
                    .find(|id| index.boards.contains_key(id))
            })
            .unwrap_or(id)
    }

    fn connection_target_id(&self, action: &Action<A>) -> Option<usize> {
        match action {
            Action::Navigate { target }
            | Action::OpenOverlay { target, .. }
            | Action::Media { target, .. }
            | Action::ScrollTo { target }
            | Action::SetProperty { target, .. } => Some(*target),
            Action::ChangeVariant { target } => {
                let target = target.to_string();
                self.hierarchy
                    .components
                    .iter()
                    .find(|(_, b)| b.master && b.component == target)
                    .map(|(id, _)| *id)
            }
            Action::Back | Action::CloseOverlay | Action::Multiple { .. } => None,
        }
    }

    fn port(&self, rect: Rect) -> Point {
        self.view
            .project(point(rect.x + rect.width, rect.y + rect.height * 0.5))
    }

    pub fn connection_port(&self, index: &Index) -> Option<(usize, Point)> {
        let selected = self.selection_ids();
        let &id = selected.first()?;
        if selected.len() != 1 || !self.layer_editable(id) {
            return None;
        }
        Some((id, self.port(self.indexed_world_bounds(id, index)?)))
    }

    pub fn connection_wires(
        &self,
        index: &Index,
        trigger: Trigger,
        drag: Option<&Connection<A>>,
    ) -> Vec<Wire> {
        let mut wires = Vec::new();
        let selected = self.selection_ids();
        let focused = !selected.is_empty();
        let scope = if focused {
            self.descendants(&selected)
        } else {
            BTreeSet::new()
        };
        let overview = !focused && self.view.zoom < 0.25;
        let mut seen = BTreeSet::new();
        let endpoint = |from: Point, r: Rect| {
            let left = self.view.project(point(r.x, r.y + r.height * 0.5));
            if left.x >= from.x {
                (left, -1.)
            } else {
                (self.port(r), 1.)
            }
        };
        let node = |id| {
            if overview {
                self.connection_frame(id, index)
            } else {
                id
            }
        };
        for (&source, item) in &self.hierarchy.interactions {
            if !index.included.contains(&source) || (item.click.is_none() && item.hover.is_none()) {
                continue;
            }
            let start = node(source);
            let Some(rect) = self.indexed_world_bounds(start, index) else {
                continue;
            };
            let from = self.port(rect);
            let paired = item.click.is_some() && item.hover.is_some();
            for event in [Trigger::Click, Trigger::Hover] {
                let Some(action) = item.action(event) else {
                    continue;
                };
                for (step, action) in action.steps().iter().enumerate() {
                    if drag
                        .is_some_and(|d| d.source == source && d.trigger == event && d.step == step)
                    {
                        continue;
                    }
                    let target = self.connection_target_id(action);
                    if focused
                        && !scope.contains(&source)
                        && !target.is_some_and(|id| scope.contains(&id))
                    {
                        continue;
                    }
                    let target = target.map(node);
                    if (overview && target == Some(start) && index.boards.contains_key(&start))
                        || !seen.insert((start, target, event == Trigger::Hover))
                    {
                        continue;
                    }
                    let (to, direction) = target
                        .and_then(|id| self.indexed_world_bounds(id, index))
                        .map_or((from + point(64., -32.), -1.), |r| endpoint(from, r));
                    let active = scope.contains(&source) && trigger == event;
                    wires.push(Wire::new(from, to, direction, event, active, paired));
                }
            }
        }
        if let Some(d) = drag
            && let Some(rect) = self.indexed_world_bounds(d.source, index)
        {
            let from = self.port(rect);
            let (to, direction) = d
                .target
                .as_ref()
                .and_then(|(id, _)| self.indexed_world_bounds(*id, index))
                .map_or((self.view.project(d.end), -1.), |r| endpoint(from, r));
            wires.push(Wire::new(from, to, direction, d.trigger, true, false));
        }
        wires
    }
}
