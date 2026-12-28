use super::*;

impl<H: Host> Session<H> {
    pub(super) fn agent_history(&mut self, request: &Request) -> Result<p::Reply<H::Backend>> {
        let params: p::HistoryTarget = p::parse(request.params.clone())?;
        self.agent_guard(&self.pages.active, &params.base_revision)?;
        let redo = request.method == "document.redo";
        let changed = if redo {
            self.history.borrow().can_redo()
        } else {
            self.history.borrow().can_undo()
        };
        let revision = self
            .document_revision()
            .checked_add(u64::from(changed))
            .ok_or_else(|| Error::new("LIMIT_REACHED", "Document revision exhausted"))?;
        let result = json!({"revision":revision.to_string(),"changed":changed});
        // Reserve the acknowledgement before touching history, including for no-ops.
        let receipt = self.reserve(request, &result)?;
        if changed {
            self.0.replay(redo)?;
        }
        Ok(self.acknowledge(request, result, receipt))
    }
}
