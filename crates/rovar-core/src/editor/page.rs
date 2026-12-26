use super::*;
use crate::{
    document::{Document, Text},
    history::SavedPage,
    presentation::paint::ImageAsset,
};
use std::collections::{HashMap, HashSet};

impl<A: Clone, T> Editor<A, T> {
    pub fn prepare_document(&mut self, document: Document<A>) -> String {
        let id = self.pages.load(document);
        let mut history = self.history.borrow_mut();
        history.mark_changed();
        history.set_page(self.pages.active.clone());
        id
    }

    pub fn page_state(&self, page: Page<A>, folded: HashSet<usize>) -> SavedPage<A> {
        SavedPage {
            page,
            view: self.view.state(),
            selection: self.selection_ids(),
            folded,
        }
    }

    pub fn begin_page(&mut self, id: &str) -> Option<SavedPage<A>> {
        let state = self.pages.activate(id)?;
        self.history.borrow_mut().set_page(id.into());
        self.selected = None;
        self.selected_text = None;
        self.selected_shape = None;
        self.multi_selection.clear();
        self.raised.clear();
        self.vector_edit = None;
        self.selected_node = None;
        self.vector_hover = None;
        self.tools.drawing = None;
        *self.boolean_cache.get_mut() = Default::default();
        *self.mask_cache.get_mut() = Default::default();
        Some(state)
    }
}

impl<A: Clone + ImageAsset, T> Editor<A, T> {
    pub fn capture_page<'a>(&'a self, read: impl Fn(&'a T) -> &'a TextBuffer) -> Page<A> {
        let mut page = Page {
            id: self.pages.active.clone(),
            name: self.pages.current().page.name.clone(),
            boards: self.boards.clone(),
            shapes: self.shapes.clone(),
            texts: self
                .texts
                .iter()
                .map(|t| read(&t.editor).document_text(t.id, t.uid, t.board, t.rect, t.layer))
                .collect(),
            hierarchy: self.hierarchy.clone(),
            next_id: self.next_id,
            assets: Vec::new(),
        };
        page.refresh_asset_index();
        page
    }
}

impl<A: PartialEq, T> Editor<A, T> {
    /// Install the incoming page in document order. A retained text editor must
    /// match both the local layer ID and its stable node identity.
    pub fn install_page(
        &mut self,
        page: Page<A>,
        retain_text: bool,
        mut bind: impl FnMut(Text, Option<T>) -> T,
    ) -> Vec<usize> {
        let changed_media =
            self.shapes
                .iter()
                .filter(|s| s.kind.is_playable())
                .filter(|old| {
                    !page.shapes.iter().any(|new| {
                        new.id == old.id && new.kind == old.kind && new.asset == old.asset
                    })
                })
                .map(|s| s.id)
                .collect();
        self.boards = page.boards;
        self.shapes = page.shapes;
        self.hierarchy = page.hierarchy;
        self.next_id = page.next_id;
        let mut previous = HashMap::new();
        if retain_text {
            previous.extend(self.texts.drain(..).map(|t| ((t.id, t.uid), t.editor)));
        } else {
            self.texts.clear();
        }
        self.texts.extend(page.texts.into_iter().map(|text| {
            let prior = previous.remove(&(text.id, text.uid));
            TextBox {
                uid: text.uid,
                id: text.id,
                layer: text.layer,
                rect: text.rect,
                board: text.board,
                editor: bind(text, prior),
            }
        }));
        changed_media
    }
}
