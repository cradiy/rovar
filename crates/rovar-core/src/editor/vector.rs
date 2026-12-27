use super::*;
use crate::{
    drawing::nodes::EditablePath,
    effects::{Effect, supports_backdrop},
};

impl<A: Clone + PartialEq, T> Editor<A, T> {
    pub fn start_vector_edit(&mut self, id: usize) -> bool {
        if !self.layer_editable(id)
            || !self
                .shapes
                .iter()
                .any(|s| s.id == id && s.editable_nodes().len() >= 2)
        {
            return false;
        }
        self.select_layer(Some(id));
        self.vector_edit = Some(id);
        self.vector_bend = false;
        self.tools.drawing = None;
        self.tools.hand = false;
        true
    }

    pub fn end_vector_edit(&mut self) {
        self.vector_edit = None;
        self.vector_hover = None;
        self.selected_node = None;
        self.vector_bend = false;
    }

    pub fn vector_shape(&self) -> Option<&Shape<A>> {
        let id = self.vector_edit?;
        self.selected_shape()
            .filter(|s| s.id == id && self.layer_editable(id))
    }

    pub fn node_path(&self) -> Option<EditablePath> {
        let shape = self.vector_shape()?;
        let selected = self
            .selected_node
            .filter(|(id, _)| *id == shape.id)
            .map(|(_, i)| i);
        Some(EditablePath::new(shape, selected))
    }

    pub fn apply_node_path(&mut self, path: &EditablePath) -> bool {
        self.vector_hover = None;
        let Some(id) = self.vector_shape().map(|s| s.id) else {
            return false;
        };
        let Some(shape) = self.shapes.iter_mut().find(|s| s.id == id) else {
            return false;
        };
        let before = shape.clone();
        if !path.apply(shape) {
            return false;
        }
        let previous = self.selected_node;
        self.selected_node = path.selected().map(|i| (id, i));
        self.finish_path_change(before, previous)
    }

    /// Record the entire gesture, including effects lost when a primitive becomes a path.
    pub fn finish_path_change(
        &mut self,
        before: Shape<A>,
        previous: Option<(usize, usize)>,
    ) -> bool {
        let id = before.id;
        let Some(index) = self.shapes.iter().position(|s| s.id == id) else {
            return false;
        };
        if self.shapes[index] == before {
            return false;
        }
        let size = self.fix_layout_size(id, before.rect, self.shapes[index].rect);
        let effects = self.remove_unsupported_background_blur(id);
        let mut changes: Vec<_> = size.or(effects).into_iter().collect();
        changes.extend([
            Change::NodeSelection { value: previous },
            Change::Shape {
                id,
                index,
                value: Some(Box::new(before)),
            },
        ]);
        self.history.borrow_mut().record(changes, None);
        true
    }

    pub fn remove_unsupported_background_blur(&mut self, id: usize) -> Option<Change<A>> {
        if !self
            .shapes
            .iter()
            .any(|s| s.id == id && !supports_backdrop(s))
            || !self
                .hierarchy
                .effects
                .get(&id)?
                .iter()
                .any(|e| matches!(e, Effect::BackgroundBlur { .. }))
        {
            return None;
        }
        let before = self.snapshot_hierarchy();
        let effects = self.hierarchy.effects.get_mut(&id)?;
        effects.retain(|e| !matches!(e, Effect::BackgroundBlur { .. }));
        if effects.is_empty() {
            self.hierarchy.effects.remove(&id);
        }
        Some(before)
    }
}
