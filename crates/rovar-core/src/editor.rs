//! Editable state for one open document. A host can attach its native input
//! handler to each text box or use the shared text buffer directly.
mod buffers;
mod edit;
mod layers;
mod layout;
mod organization;
pub use organization::GroupKind;
mod page;
pub use page::Session;
mod scene;
mod transform;
mod tree;
use crate::{
    boolean,
    document::Page,
    geometry::Rect,
    history::{Change, Group, History},
    layer::{Hierarchy, LayerState},
    mask,
    pages::Pages,
    scene_index,
    shape::{Artboard, Shape},
    text::TextBuffer,
    tools::Tools,
    viewport::Viewport,
};
use std::{cell::RefCell, collections::BTreeSet, rc::Rc};
pub use tree::{LayerRow, LayerTree};

pub type SharedHistory<A> = Rc<RefCell<History<Change<A>, Group>>>;

pub struct TextBox<T = TextBuffer> {
    pub uid: uuid::Uuid,
    pub id: usize,
    pub layer: LayerState,
    pub board: Option<usize>,
    pub rect: Rect,
    pub editor: T,
}

pub struct Editor<A, T = TextBuffer> {
    pub pages: Pages<A>,
    pub history: SharedHistory<A>,
    pub view: Viewport,
    pub tools: Tools,
    pub next_id: usize,
    pub hierarchy: Hierarchy<A>,
    pub boards: Vec<Artboard<A>>,
    pub shapes: Vec<Shape<A>>,
    pub texts: Vec<TextBox<T>>,
    pub layer_tree: LayerTree,
    pub selected: Option<usize>,
    pub selected_text: Option<usize>,
    pub selected_shape: Option<usize>,
    pub multi_selection: BTreeSet<usize>,
    pub selected_node: Option<(usize, usize)>,
    pub vector_edit: Option<usize>,
    pub vector_hover: Option<(usize, usize)>,
    pub vector_bend: bool,
    pub vector_segment_t: f32,
    /// Playback-only stacking overrides, excluded from the document.
    pub raised: Vec<usize>,
    pub scene_index: RefCell<scene_index::Cache>,
    pub boolean_cache: RefCell<boolean::Cache<A>>,
    pub mask_cache: RefCell<mask::Cache<A>>,
}

impl<A: Clone, T> Editor<A, T> {
    pub fn new(first_page_name: String) -> Self {
        let pages = Pages::new(Page::empty(first_page_name));
        let history = SharedHistory::default();
        history.borrow_mut().set_page(pages.active.clone());
        Self {
            pages,
            hierarchy: Default::default(),
            multi_selection: Default::default(),
            boards: Vec::new(),
            layer_tree: Default::default(),
            selected: None,
            texts: Vec::new(),
            selected_text: None,
            shapes: Vec::new(),
            selected_shape: None,
            selected_node: None,
            vector_edit: None,
            vector_hover: None,
            vector_bend: false,
            vector_segment_t: 0.5,
            raised: Vec::new(),
            scene_index: Default::default(),
            boolean_cache: Default::default(),
            mask_cache: Default::default(),
            tools: Default::default(),
            next_id: 1,
            history,
            view: Viewport::default(),
        }
    }

    pub fn selected_board(&self) -> Option<&Artboard<A>> {
        self.boards.iter().find(|b| Some(b.id) == self.selected)
    }

    pub fn selected_shape(&self) -> Option<&Shape<A>> {
        self.shapes
            .iter()
            .find(|s| Some(s.id) == self.selected_shape)
    }

    pub fn selected_text(&self) -> Option<&TextBox<T>> {
        self.texts.iter().find(|t| Some(t.id) == self.selected_text)
    }
    pub fn selected_text_mut(&mut self) -> Option<&mut TextBox<T>> {
        self.texts
            .iter_mut()
            .find(|t| Some(t.id) == self.selected_text)
    }

    pub fn selection_ids(&self) -> BTreeSet<usize> {
        if !self.multi_selection.is_empty() {
            self.multi_selection.clone()
        } else {
            self.selected_text
                .or(self.selected_shape)
                .or(self.selected)
                .into_iter()
                .collect()
        }
    }

    pub fn is_selected(&self, id: usize) -> bool {
        if self.multi_selection.is_empty() {
            self.selected_text.or(self.selected_shape).or(self.selected) == Some(id)
        } else {
            self.multi_selection.contains(&id)
        }
    }
}
