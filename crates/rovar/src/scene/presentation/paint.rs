pub(crate) type Paint =
    rovar_core::presentation::paint::Paint<std::sync::Arc<crate::asset::FileAsset>>;
impl rovar_core::presentation::paint::ImageAsset for crate::asset::FileAsset {
    fn hash(&self) -> &str {
        &self.hash
    }
}
