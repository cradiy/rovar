use super::*;
use crate::scene::text::{Snapshot, TextBinding};
use rovar_core::history::TextHistory;

pub(in crate::editor) struct Host<'a, 'cx> {
    pub history: SharedHistory,
    pub window: &'a mut Window,
    pub cx: &'a mut Context<'cx, Workspace>,
}

impl TextHistory<TextBinding> for Host<'_, '_> {
    fn bind(&mut self, id: usize, value: Snapshot) -> TextBinding {
        let text = Workspace::bind_text(id, self.history.clone(), self.window, self.cx);
        text.update(self.cx, |editor, _| {
            editor.restore(value);
            editor.set_editing(false);
        });
        text
    }

    fn snapshot(&self, text: &TextBinding) -> Snapshot {
        text.read(self.cx).snapshot()
    }

    fn swap(&mut self, text: &mut TextBinding, value: Snapshot) -> Snapshot {
        text.update(self.cx, |editor, _| {
            let old = editor.snapshot();
            editor.restore(value);
            old
        })
    }
}
