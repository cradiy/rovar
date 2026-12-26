use super::*;
use crate::scene::{
    history::SavedText,
    layer::{Hierarchy, LayerState},
    text::Snapshot,
};
use rovar_core::history::ReplayTarget;

pub(super) struct Host<'a, 'cx> {
    pub workspace: &'a mut Workspace,
    pub window: &'a mut Window,
    pub cx: &'a mut Context<'cx, Workspace>,
}

impl ReplayTarget<std::sync::Arc<crate::asset::FileAsset>> for Host<'_, '_> {
    fn hierarchy(&mut self) -> &mut Hierarchy {
        &mut self.workspace.hierarchy
    }
    fn boards(&mut self) -> &mut Vec<Artboard> {
        &mut self.workspace.boards
    }
    fn shapes(&mut self) -> &mut Vec<Shape> {
        &mut self.workspace.shapes
    }
    fn layer(&mut self, id: usize) -> Option<&mut LayerState> {
        self.workspace.layer_state_mut(id)
    }
    fn remove_shape_path(&mut self, id: usize) {
        self.workspace.shape_paths.borrow_mut().remove(&id);
    }
    fn swap_text_box(
        &mut self,
        id: usize,
        index: usize,
        value: Option<SavedText>,
    ) -> Option<SavedText> {
        let current = self
            .workspace
            .texts
            .iter()
            .position(|t| t.id == id)
            .map(|i| {
                let text = self.workspace.texts.remove(i);
                text.saved(text.editor.read(self.cx).snapshot())
            });
        if let Some(saved) = value {
            let mut text =
                self.workspace
                    .make_text(saved.id, saved.board, saved.rect, self.window, self.cx);
            text.uid = saved.uid;
            text.layer = saved.layer;
            text.editor.update(self.cx, |editor, _| {
                editor.restore(saved.text);
                editor.set_editing(false);
            });
            self.workspace
                .model
                .texts
                .insert(index.min(self.workspace.model.texts.len()), text);
        }

        current
    }
    fn swap_text(&mut self, id: usize, value: Snapshot) -> Option<Snapshot> {
        let text = self.workspace.texts.iter().find(|t| t.id == id)?;
        Some(text.editor.update(self.cx, |editor, _| {
            let old = editor.snapshot();
            editor.restore(value);
            old
        }))
    }
    fn swap_text_rect(
        &mut self,
        id: usize,
        board: Option<usize>,
        rect: Rect,
    ) -> Option<(Option<usize>, Rect)> {
        let text = self.workspace.texts.iter_mut().find(|t| t.id == id)?;
        Some((
            std::mem::replace(&mut text.board, board),
            std::mem::replace(&mut text.rect, rect),
        ))
    }
}
