use super::*;
use std::collections::BTreeSet;

impl<H: Host> Session<H> {
    pub(super) fn agent_view_request(&mut self, method: &str, params: p::Targets) -> Result<Value> {
        self.agent_guard(&params.page_id, &params.revision)?;
        if params.page_id != self.pages.active {
            return Err(Error::new(
                "PAGE_NOT_ACTIVE",
                "Call pages.activate before changing the view",
            ));
        }
        if params.ids.len() > p::MAX_NODES {
            return Err(Error::invalid("ID count must not exceed 200"));
        }
        let ids = BTreeSet::from_iter(model::lookup_many(&params.ids, self.identities())?);
        if method == "selection.set" {
            if ids.iter().any(|id| !self.layer_editable(*id)) {
                return Err(Error::new(
                    "NOT_SELECTABLE",
                    "Hidden or locked nodes and their descendants cannot be selected",
                ));
            }
            self.0.select(ids);
        } else {
            if method == "canvas.focus" && ids.is_empty() {
                return Err(Error::invalid("canvas.focus requires at least one ID"));
            }
            let visible: BTreeSet<_> = self.canvas_layer_order().into_iter().collect();
            if !ids.is_subset(&visible) {
                return Err(Error::new(
                    "NOT_VISIBLE",
                    "Target or its ancestor is hidden",
                ));
            }
            let targets = if ids.is_empty() { &visible } else { &ids };
            if ids.iter().any(|id| self.world_bounds(*id).is_none()) {
                return Err(Error::invalid("Target has no canvas bounds"));
            }
            let rect = targets
                .iter()
                .filter_map(|id| self.world_bounds(*id))
                .reduce(rovar_core::geometry::union)
                .ok_or_else(|| Error::invalid("No visible content to frame"))?;
            self.0.frame(rect, method == "canvas.fit")?;
        }
        Ok(
            json!({"revision":self.document_revision().to_string(),"page_id":params.page_id,
            "selection":selection(self.0.editor()),
            "view":view(self.0.editor())}),
        )
    }
}
