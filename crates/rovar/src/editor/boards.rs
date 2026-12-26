use super::*;

impl Workspace {
    pub(super) fn select(&mut self, id: Option<usize>, cx: &mut Context<Self>) {
        if !self.reset_selection(id, cx) {
            return;
        }
        self.sync_fields(cx);
        cx.notify();
    }

    pub(super) fn reset_selection(&mut self, id: Option<usize>, cx: &mut Context<Self>) -> bool {
        self.image_crop = None;
        self.finish_corner_input(false, cx);
        self.corner_editor.clear_hover();
        if id.is_some_and(|id| !self.layer_editable(id)) {
            return false;
        }
        if self.selection_ids() != id.into_iter().collect() {
            self.duplicate = None;
        }
        self.multi_selection.clear();
        self.seal_text_edits(cx);
        for text in &self.texts {
            if text.editor.read(cx).editing {
                text.editor
                    .update(cx, |editor, _| editor.set_editing(false));
            }
        }
        self.selected_text = None;
        self.selected_shape = None;
        self.selected_node = None;
        self.vector_edit = None;
        self.vector_hover = None;
        if self.selected != id {
            self.inspector.active_stop = self
                .boards
                .iter()
                .find(|b| Some(b.id) == id)
                .map(|b| b.gradient.stops()[0].id)
                .unwrap_or(0);
        }
        self.selected = id;
        self.inspector.invalid.fill(false);
        true
    }
    pub(super) fn add_artboard(&mut self, rect: Rect, cx: &mut Context<Self>) {
        self.finish_bezier(cx);
        self.tools.drawing = None;
        self.seal_text_edits(cx);
        let name = crate::i18n::message("frame-name", &[("id", self.next_id.to_string())]);
        let id = self.model.add_artboard(rect, name);
        self.select(Some(id), cx);
    }
}
