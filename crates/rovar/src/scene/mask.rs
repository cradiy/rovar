pub(crate) use rovar_core::mask::{
    Outline, ancestors, clip_bounds, is_source, outline, outlines, source,
};
pub(crate) type Cache = rovar_core::mask::Cache<std::sync::Arc<crate::asset::FileAsset>>;
