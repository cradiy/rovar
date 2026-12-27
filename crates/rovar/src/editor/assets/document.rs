use super::*;
use crate::document::{AssetSource, Document};
use rovar_core::components::LibrarySelection;

pub(in crate::editor) struct SavedComponent {
    pub json: Vec<u8>,
    pub sources: Vec<AssetSource>,
    pub size: [f32; 2],
}

impl SavedComponent {
    pub(super) fn new(
        selection: LibrarySelection<std::sync::Arc<crate::asset::FileAsset>>,
    ) -> anyhow::Result<Self> {
        Ok(Self {
            sources: selection.page.sources(),
            json: serde_json::to_vec(&Document::single(selection.page))?,
            size: selection.size,
        })
    }
}

impl Workspace {
    pub(in crate::editor) fn component_snapshot(
        &self,
        cx: &gpui::App,
    ) -> anyhow::Result<SavedComponent> {
        SavedComponent::new(
            self.model
                .library_selection(&self.snapshot_page(cx), t("asset-default-name").into())?,
        )
    }
}
