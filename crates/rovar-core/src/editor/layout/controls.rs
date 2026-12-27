use super::*;
use crate::auto_layout::{Axis, Constraint, Constraints, Container, Limits};
use crate::presentation::ScrollAxis;

impl Sizing {
    pub fn mode(self, axis: usize) -> Mode {
        if axis == 0 { self.width } else { self.height }
    }

    fn set_mode(&mut self, axis: usize, mode: Mode) {
        if axis == 0 {
            self.width = mode;
        } else {
            self.height = mode;
        }
    }

    pub fn constraint(self, axis: usize) -> Constraint {
        self.constraints.map_or(Constraint::Start, |c| {
            if axis == 0 { c.horizontal } else { c.vertical }
        })
    }
}

impl<A: Clone + PartialEq, T> Editor<A, T> {
    pub fn can_auto_layout(&self) -> bool {
        let ids = self.selection_ids();
        if ids.len() == 1 {
            let id = *ids.first().unwrap();
            if boolean::is_boolean(&self.hierarchy, id)
                || mask::source(&self.hierarchy, id).is_some()
                || !(self.hierarchy.groups.contains_key(&id) || self.board_by_id(id).is_some())
            {
                return false;
            }
        }
        !ids.is_empty()
            && self.common_parent(&ids).is_some()
            && ids.iter().all(|id| self.layer_editable(*id))
    }

    pub fn has_auto_layout(&self) -> bool {
        self.layout_target()
            .is_some_and(|id| self.hierarchy.layouts.contains_key(&id))
    }

    /// Grouping and the first layout pass must undo as a single page edit.
    pub fn toggle_auto_layout(&mut self, name: String, before: crate::history::PageEdit<A>) {
        if !self.can_auto_layout() {
            return;
        }
        if self.can_group() {
            let _pause = self.history.borrow().pause_recording();
            self.group_selection(name, GroupKind::Group);
        }
        let Some(id) = self.layout_target() else {
            return;
        };
        let group = self.hierarchy.groups.get(&id);
        if self.hierarchy.layouts.remove(&id).is_none() {
            let Some(mut rect) = self.world_rect(id) else {
                return;
            };
            let origin = self.board_origin(group.and_then(|g| g.board));
            rect.x -= origin.x;
            rect.y -= origin.y;
            rect.width = rect.width.max(1.);
            rect.height = rect.height.max(1.);
            self.hierarchy.layouts.insert(id, Container::new(rect));
            if group.is_some() {
                let mut sizing = self.sizing(id);
                for axis in [0, 1] {
                    let hug = self.sizing_enabled(id, axis, Mode::Hug);
                    sizing.set_mode(axis, if hug { Mode::Hug } else { Mode::Fixed });
                }
                self.hierarchy.sizing.insert(id, sizing);
            }
        } else {
            if group.is_some()
                && let Some(interaction) = self.hierarchy.interactions.get_mut(&id)
            {
                interaction.scroll = ScrollAxis::None;
                if interaction.is_empty() {
                    self.hierarchy.interactions.remove(&id);
                }
            }
            if let Some(sizing) = self.hierarchy.sizing.get_mut(&id) {
                sizing.width = Mode::Fixed;
                sizing.height = Mode::Fixed;
                if *sizing == Sizing::default() {
                    self.hierarchy.sizing.remove(&id);
                }
            }
        }
        for child in self.ordered_children(Some(id)) {
            self.refresh_constraints(child);
        }
        self.record_page_edit(before);
    }

    pub fn edit_layout(&mut self, edit: impl FnOnce(&mut Container)) {
        let Some(id) = self.layout_target().filter(|id| self.layer_editable(*id)) else {
            return;
        };
        let Some(previous) = self.hierarchy.layouts.get(&id) else {
            return;
        };
        let mut layout = previous.clone();
        edit(&mut layout);
        if layout == *previous || layout.validate().is_err() {
            return;
        }
        let before = self.snapshot_hierarchy();
        let locked = match layout.axis {
            Axis::Grid => layout.column_width.is_none().then_some(0),
            Axis::Horizontal => layout.wrap.then_some(0),
            Axis::Vertical => layout.wrap.then_some(1),
        };
        if let Some(axis) = locked
            && let Some(sizing) = self.hierarchy.sizing.get_mut(&id)
            && sizing.mode(axis) == Mode::Hug
        {
            sizing.set_mode(axis, Mode::Fixed);
        }
        self.hierarchy.layouts.insert(id, layout);
        self.history.borrow_mut().record(vec![before], None);
    }

    pub fn sizing(&self, id: usize) -> Sizing {
        self.hierarchy.sizing.get(&id).copied().unwrap_or_default()
    }

    pub fn sizing_enabled(&self, id: usize, axis: usize, mode: Mode) -> bool {
        if mode != Mode::Fixed
            && matches!(
                self.sizing(id).constraint(axis),
                Constraint::Stretch | Constraint::Scale
            )
        {
            return false;
        }
        match mode {
            Mode::Fixed => true,
            Mode::Hug => {
                if let Some(layout) = self.hierarchy.layouts.get(&id) {
                    if layout.axis == Axis::Grid {
                        if axis == 0 {
                            return layout.column_width.is_some();
                        }
                    } else if layout.wrap && (layout.axis == Axis::Horizontal) == (axis == 0) {
                        return false;
                    }
                } else if !self.texts.iter().any(|t| t.id == id) {
                    return false;
                }
                !self.ordered_children(Some(id)).iter().any(|&child| {
                    self.is_layout_flow_item(child) && self.sizing(child).mode(axis) == Mode::Fill
                })
            }
            Mode::Fill => self.is_layout_flow_item(id) && self.parent_allows_fill(id, axis),
        }
    }

    fn parent_allows_fill(&self, id: usize, axis: usize) -> bool {
        self.layer_parent(id).is_some_and(|p| {
            self.sizing(p).mode(axis) != Mode::Hug
                || (axis == 0
                    && self
                        .hierarchy
                        .layouts
                        .get(&p)
                        .is_some_and(|l| l.axis == Axis::Grid && l.column_width.is_some()))
        })
    }

    fn apply_sizing(&mut self, id: usize, sizing: Sizing) {
        if !self.layer_editable(id) || self.sizing(id) == sizing || sizing.validate().is_err() {
            return;
        }
        // Once a fixed size is clamped or replaced by a computed size, reflow
        // cannot infer its old value from the new hierarchy alone.
        let mut before = self.geometry_changes(BTreeSet::from([id]));
        if !matches!(before.last(), Some(Change::Hierarchy { .. })) {
            before.push(self.snapshot_hierarchy());
        }
        if sizing == Sizing::default() && !self.sizing(id).limits.is_empty() {
            self.hierarchy.sizing.remove(&id);
        } else {
            self.hierarchy.sizing.insert(id, sizing);
        }
        self.history.borrow_mut().record(before, None);
    }

    pub fn choose_sizing(&mut self, id: usize, axis: usize, mode: Mode) {
        if self.sizing_enabled(id, axis, mode) {
            let mut sizing = self.sizing(id);
            sizing.set_mode(axis, mode);
            self.apply_sizing(id, sizing);
        }
    }

    pub fn toggle_layout_absolute(&mut self, id: usize) {
        if !self.is_auto_layout_child(id) {
            return;
        }
        let mut sizing = self.sizing(id);
        sizing.absolute = !sizing.absolute;
        sizing.constraints = None;
        if !sizing.absolute {
            for axis in [0, 1] {
                if sizing.mode(axis) == Mode::Fill && !self.parent_allows_fill(id, axis) {
                    sizing.set_mode(axis, Mode::Fixed);
                }
            }
        }
        self.apply_sizing(id, sizing);
    }

    pub fn choose_constraint(&mut self, id: usize, axis: usize, mode: Constraint) {
        let Some((rect, parent_size)) = self.constraint_geometry(id) else {
            return;
        };
        let mut sizing = self.sizing(id);
        if sizing.constraint(axis) == mode {
            return;
        }
        let constraints = sizing.constraints.get_or_insert(Constraints {
            horizontal: Constraint::Start,
            vertical: Constraint::Start,
            rect,
            parent_size,
        });
        constraints.rect = rect;
        constraints.parent_size = parent_size;
        if axis == 0 {
            constraints.horizontal = mode;
        } else {
            constraints.vertical = mode;
        }
        if matches!(mode, Constraint::Stretch | Constraint::Scale) {
            sizing.set_mode(axis, Mode::Fixed);
        }
        self.apply_sizing(id, sizing);
    }

    pub fn size_limit_target(&self) -> Option<usize> {
        self.layout_target().filter(|id| {
            !self.hierarchy.groups.contains_key(id) || self.hierarchy.layouts.contains_key(id)
        })
    }

    pub fn set_size_limits(&mut self, id: usize, limits: Limits) {
        self.apply_sizing(
            id,
            Sizing {
                limits,
                ..self.sizing(id)
            },
        );
    }

    pub fn grid_item_target(&self) -> Option<usize> {
        let id = self.layout_target()?;
        (self.is_layout_flow_item(id)
            && self.hierarchy.layouts.get(&self.layer_parent(id)?)?.axis == Axis::Grid)
            .then_some(id)
    }

    pub fn set_grid_span(&mut self, axis: usize, value: u16) {
        let Some(id) = self.grid_item_target() else {
            return;
        };
        let mut sizing = self.sizing(id);
        if axis == 0 {
            let columns = self.hierarchy.layouts[&self.layer_parent(id).unwrap()].columns;
            sizing.column_span = value.min(columns);
        } else {
            sizing.row_span = value;
        }
        self.apply_sizing(id, sizing);
    }
}
