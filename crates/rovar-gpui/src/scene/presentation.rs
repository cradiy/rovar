pub(crate) use rovar_core::presentation::*;
pub(crate) type Action = rovar_core::presentation::Action<std::sync::Arc<crate::asset::FileAsset>>;
#[cfg(test)]
pub(crate) type Interaction =
    rovar_core::presentation::Interaction<std::sync::Arc<crate::asset::FileAsset>>;
pub(crate) mod paint;
pub(crate) mod property;
