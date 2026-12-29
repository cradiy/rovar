use super::{Action, Interaction, Trigger, paint::ImageAsset, property::Property};
use crate::{components::variants, document::Page, editor::Editor};

pub struct SceneChanges<A> {
    pub page: Page<A>,
    pub raised: Vec<usize>,
}

impl<A: Clone> Interaction<A> {
    pub fn step_mut(&mut self, trigger: Trigger, index: usize) -> Option<&mut Action<A>> {
        let action = match trigger {
            Trigger::Click => self.click.as_mut(),
            Trigger::Hover => self.hover.as_mut(),
        }?;
        action.steps_mut().get_mut(index)
    }

    pub fn edit_steps(&mut self, trigger: Trigger, change: impl FnOnce(&mut Vec<Action<A>>)) {
        let slot = match trigger {
            Trigger::Click => &mut self.click,
            Trigger::Hover => &mut self.hover,
        };
        let mut steps = slot.take().map(Action::into_steps).unwrap_or_default();
        change(&mut steps);
        self.set(trigger, Action::from_steps(steps));
    }
}

impl<A, T> Editor<A, T> {
    pub fn prototype_media_targets(&self) -> impl Iterator<Item = &crate::shape::Shape<A>> {
        self.shapes
            .iter()
            .filter(|s| s.kind.is_playable() && !self.effective_layer(s.layer, s.board).hidden)
    }
}

impl<A: Clone + PartialEq, T> Editor<A, T> {
    pub fn edit_interaction(&mut self, source: usize, edit: impl FnOnce(&mut Interaction<A>)) {
        if !self.layer_editable(source) {
            return;
        }
        let current = self.hierarchy.interactions.get(&source);
        let mut item = current.cloned().unwrap_or_default();
        edit(&mut item);
        if current.map_or_else(|| item.is_empty(), |old| old == &item) {
            return;
        }
        let before = self.snapshot_hierarchy();
        if item.is_empty() {
            self.hierarchy.interactions.remove(&source);
        } else {
            self.hierarchy.interactions.insert(source, item);
        }
        self.history.borrow_mut().record(vec![before], None);
    }
}

impl<A: Clone + PartialEq + ImageAsset, T> Editor<A, T> {
    /// Prepare all edits for one trigger on a private page. Navigation and
    /// scrolling can run without capturing the document at all.
    pub fn prototype_changes(
        &self,
        source: usize,
        actions: &[Action<A>],
        snapshot: impl FnOnce() -> Page<A>,
    ) -> anyhow::Result<Option<SceneChanges<A>>> {
        if !actions.iter().any(|step| {
            matches!(
                step,
                Action::SetProperty { .. } | Action::ChangeVariant { .. }
            )
        }) {
            return Ok(None);
        }
        let mut page = snapshot();
        let mut raised = self.raised.clone();
        for step in actions {
            match step {
                Action::SetProperty { target, property } => {
                    property.apply(&mut page, *target)?;
                    if matches!(property, Property::Visible(_))
                        && let Some(group) = page
                            .hierarchy
                            .groups
                            .get(target)
                            .filter(|g| g.boolean.is_none())
                    {
                        // A newly revealed menu must intercept clicks above its siblings.
                        raised.retain(|id| id != target);
                        if !group.layer.hidden {
                            raised.push(*target);
                        }
                    }
                }
                Action::ChangeVariant { target } => {
                    let root = self
                        .prototype_component(source)
                        .ok_or_else(|| anyhow::anyhow!("Missing prototype component"))?;
                    variants::switch(
                        &mut page,
                        root,
                        &target.to_string(),
                        &self.pages.components,
                        &self.pages.component_sets,
                    )?;
                }
                _ => {}
            }
        }
        Ok(Some(SceneChanges { page, raised }))
    }
}
