use super::*;

impl Workspace {
    pub(super) fn add_artboard(&mut self, rect: Rect, cx: &mut Context<Self>) {
        self.finish_bezier(cx);
        self.tools.drawing = None;
        self.seal_text_edits(cx);
        let name = crate::i18n::message("frame-name", &[("id", self.next_id.to_string())]);
        let id = self.model.add_artboard(rect, name);
        self.select(Some(id), cx);
    }
}
