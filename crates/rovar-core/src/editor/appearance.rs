use super::*;
use crate::{effects::Effect, paint::Stroke};
use std::collections::BTreeMap;

impl<A: Clone + PartialEq, T> Editor<A, T> {
    /// A newly appended effect stays editable when the earlier stacks differ.
    pub fn shared_effects(&self, ids: &BTreeSet<usize>) -> &[Effect] {
        let mut values = ids.iter().map(|id| {
            self.hierarchy
                .effects
                .get(id)
                .map(Vec::as_slice)
                .unwrap_or_default()
        });
        let mut shared = values.next().unwrap_or_default();
        for value in values {
            let len = shared
                .iter()
                .rev()
                .zip(value.iter().rev())
                .take_while(|(a, b)| a == b)
                .count();
            shared = &shared[shared.len() - len..];
            if shared.is_empty() {
                break;
            }
        }
        shared
    }

    pub fn edit_effect_stack(
        &mut self,
        index: usize,
        group: Option<Group>,
        edit: impl Fn(&mut Vec<Effect>, usize),
    ) -> bool {
        let ids = self.appearance_targets();
        let shared = self.shared_effects(&ids).len();
        if ids.is_empty() || index > shared {
            return false;
        }
        let before = (!(self.history.borrow().is_previewing()
            && self.history.borrow().can_merge(None)))
        .then(|| self.snapshot_hierarchy());
        for id in ids {
            let effects = self.hierarchy.effects.entry(id).or_default();
            let position = effects.len() - shared + index;
            edit(effects, position);
            if effects.is_empty() {
                self.hierarchy.effects.remove(&id);
            }
        }
        if let Some(Change::Hierarchy { value, .. }) = &before
            && *value == self.hierarchy
        {
            return false;
        }
        let mut history = self.history.borrow_mut();
        if group.is_none() {
            history.break_group();
        }
        history.record(before.into_iter().collect(), group);
        true
    }

    pub fn batch_stroke_targets(
        &self,
        ids: &BTreeSet<usize>,
    ) -> (Vec<(usize, usize)>, Option<&Stroke>) {
        let mut targets = Vec::new();
        let mut shared = None;
        for shape in self
            .shapes
            .iter()
            .filter(|s| ids.contains(&s.id) && !s.kind.is_asset())
        {
            let top = shape.stroke_layers.last().unwrap_or(&shape.stroke);
            if targets.is_empty() {
                shared = top.enabled.then_some(top);
            } else if shared != Some(top) {
                shared = None;
            }
            targets.push((shape.id, shape.stroke_layers.len()));
        }
        (targets, shared)
    }

    /// Only the first update in a drag needs to retain the inverse.
    pub fn edit_strokes(&mut self, ids: &BTreeSet<usize>, edit: impl Fn(&mut Shape<A>)) -> bool {
        let preview =
            self.history.borrow().is_previewing() && self.history.borrow().can_merge(None);
        let mut values = BTreeMap::new();
        for shape in self
            .shapes
            .iter_mut()
            .filter(|s| ids.contains(&s.id) && !s.kind.is_asset())
        {
            let before = (!preview).then(|| (shape.stroke.clone(), shape.stroke_layers.clone()));
            edit(shape);
            if let Some(before) = before
                && (shape.stroke != before.0 || shape.stroke_layers != before.1)
            {
                values.insert(shape.id, before);
            }
        }
        if preview {
            self.history.borrow_mut().mark_changed();
        } else if !values.is_empty() {
            let change = Change::Strokes {
                values,
                selection: self.selection_ids(),
            };
            self.history.borrow_mut().record(vec![change], None);
        } else {
            return false;
        }
        true
    }
}
