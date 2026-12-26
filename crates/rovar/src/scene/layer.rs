use super::{effects::Effect, presentation::Interaction};
pub use rovar_core::layer::{LayerGroup, LayerState};

pub(crate) type Hierarchy = rovar_core::layer::Hierarchy<Interaction, Effect>;

impl rovar_core::layer::InteractionTargets for Interaction {
    fn retain_targets(&self, ids: &std::collections::BTreeSet<usize>) -> Option<Self> {
        self.remap(|target| ids.contains(&target).then_some(target))
    }
}
