pub(crate) use rovar_core::boolean::{Contours, Operation, consumed, is_boolean, supported};
pub(crate) type Cache = rovar_core::boolean::Cache<std::sync::Arc<crate::asset::FileAsset>>;
pub(crate) type Geometry = rovar_core::boolean::Geometry<std::sync::Arc<crate::asset::FileAsset>>;
