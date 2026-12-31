use super::*;
use crate::{
    document::{Document, Text},
    geometry::Point,
    history::SavedPage,
    presentation::paint::ImageAsset,
};
use std::collections::{HashMap, HashSet};

struct PageSession {
    view: [f32; 3],
    selection: BTreeSet<usize>,
    folded: HashSet<usize>,
}

pub struct Session {
    active: String,
    pages: HashMap<String, PageSession>,
}

impl<A: Clone, T> Editor<A, T> {
    pub fn prepare_document(&mut self, document: Document<A>) -> String {
        let id = self.pages.load(document);
        let mut history = self.history.borrow_mut();
        history.mark_changed();
        history.set_page(self.pages.active.clone());
        id
    }

    pub fn page_views(&self) -> crate::pages::PageViews {
        self.pages.views(self.view.state())
    }

    /// Frame untouched pages once the host knows the available canvas.
    /// Use the parked page geometry so opening a document never has to activate
    /// its other pages or build their text buffers and scene indices.
    pub fn frame_new_pages(&mut self, size: Point, insets: (f32, f32)) {
        if self.pages.viewport.is_some() {
            return;
        }
        for entry in &mut self.pages.entries {
            let page = &entry.page;
            // A desktop session records the identity view even for unvisited pages.
            let active = page.id == self.pages.active;
            let view = if active {
                self.view.state()
            } else {
                entry.view
            };
            if view != Viewport::default().state() {
                continue;
            }
            // Children use board-local coordinates. The board already covers them.
            let content = page
                .boards
                .iter()
                .map(|b| (b.rect, b.layer))
                .chain(
                    page.shapes
                        .iter()
                        .filter(|s| s.board.is_none())
                        .map(|s| (s.rect, s.layer)),
                )
                .chain(
                    page.texts
                        .iter()
                        .filter(|t| t.board.is_none())
                        .map(|t| (t.rect, t.layer)),
                )
                .filter(|(_, layer)| !layer.hidden)
                .map(|(rect, layer)| crate::geometry::bounds(rect, layer.rotation))
                .reduce(crate::geometry::union);
            if let Some(bounds) = content {
                let mut view = Viewport::default();
                view.frame(bounds, true, size.x, size.y, insets);
                entry.view = view.state();
                if active {
                    self.view = view;
                }
            }
        }
    }

    /// Keep the same artwork under the center of each page, including pages
    /// restored from a session saved with the tablet in another orientation.
    pub fn resize_page_views(&mut self, size: Point) -> bool {
        if self.pages.viewport == Some(size) {
            return false;
        }
        if let Some(old) = self.pages.viewport.replace(size) {
            let delta = (size - old) * 0.5;
            self.view.pan += delta;
            for saved in &mut self.pages.entries {
                if saved.page.id != self.pages.active {
                    saved.view[0] += delta.x;
                    saved.view[1] += delta.y;
                }
            }
        }
        true
    }

    pub fn page_state(&self, page: Page<A>) -> SavedPage<A> {
        SavedPage {
            page,
            view: self.view.state(),
            selection: self.selection_ids(),
            folded: self.layer_tree.folded.clone(),
        }
    }

    pub fn record_page_edit(&mut self, before: crate::history::PageEdit<A>) {
        self.history
            .borrow_mut()
            .record_for(before.active.clone(), vec![Change::Pages { value: before }]);
    }

    pub fn begin_page(&mut self, id: &str) -> Option<(Page<A>, BTreeSet<usize>)> {
        let state = self.pages.activate(id)?;
        self.history.borrow_mut().set_page(id.into());
        self.selected = None;
        self.selected_text = None;
        self.selected_shape = None;
        self.multi_selection.clear();
        self.duplicate = None;
        self.raised.clear();
        self.layer_tree.folded = state.folded;
        self.view.restore(state.view);
        self.vector_edit = None;
        self.selected_node = None;
        self.vector_hover = None;
        self.tools.drawing = None;
        *self.boolean_cache.get_mut() = Default::default();
        *self.mask_cache.get_mut() = Default::default();
        Some((state.page, state.selection))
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

impl<A: Clone, T> Editor<A, T> {
    /// Capture only view state for an in-process window transfer.
    pub fn capture_session(&self) -> Session {
        let pages = self
            .pages
            .entries
            .iter()
            .map(|entry| {
                let state = if entry.page.id == self.pages.active {
                    PageSession {
                        view: self.view.state(),
                        selection: self.selection_ids(),
                        folded: self.layer_tree.folded.clone(),
                    }
                } else {
                    PageSession {
                        view: entry.view,
                        selection: entry.selection.clone(),
                        folded: entry.folded.clone(),
                    }
                };
                (entry.page.id.clone(), state)
            })
            .collect();
        Session {
            active: self.pages.active.clone(),
            pages,
        }
    }

    pub fn restore_session(&mut self, mut session: Session) -> String {
        for entry in &mut self.pages.entries {
            if let Some(state) = session.pages.remove(&entry.page.id) {
                entry.view = state.view;
                entry.selection = state.selection;
                entry.folded = state.folded;
            }
        }
        if self.pages.index(&session.active).is_some() {
            session.active
        } else {
            self.pages.active.clone()
        }
    }
}
impl<A: Clone + PartialEq + ImageAsset, T> Editor<A, T> {
    pub fn snapshot_document(
        &self,
        id: &str,
        live: Page<A>,
    ) -> anyhow::Result<crate::document::Loaded<A>> {
        self.pages
            .document(id.into(), self.pages.with_live_page(live))
            .into_snapshot()
    }
}
