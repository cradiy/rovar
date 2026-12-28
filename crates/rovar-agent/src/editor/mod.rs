use crate::protocol::{self as p, Error, Request, Result};
use rovar_core::{
    asset::FileAsset,
    document::{Document, Page, Text},
    editor::Editor,
    geometry::Rect,
    presentation::paint::ImageAsset,
};
use rovar_export::Backend;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    ops::Deref,
    sync::Arc,
};

mod appearance;
mod colors;
mod geometry;
mod history;
mod import;
mod interaction;
mod layout;
mod model;
mod pages;
mod session;
mod structure;
mod typography;
mod variants;
mod view;

#[cfg(feature = "test-support")]
pub mod testing {
    pub use super::{model::lookup, structure::instantiate};

    pub fn receipt_bytes(state: &mut super::State) -> &mut usize {
        &mut state.receipt_bytes
    }
}

pub type MediaAsset<B> = Arc<FileAsset<<B as Backend>::Source, <B as Backend>::Content>>;

pub type Import<B> = rovar_core::asset::Import<MediaAsset<B>>;

pub trait Media {
    fn svg_editability(&self) -> Option<std::result::Result<(), &str>>;
}

trait Asset:
    Clone + PartialEq + ImageAsset + Deref<Target = FileAsset<Self::Source, Self::Content>>
{
    type Source;
    type Content: Media;
}

impl<S, C: Media> Asset for Arc<FileAsset<S, C>> {
    type Source = S;
    type Content = C;
}

pub type Prepared<B> = BTreeMap<usize, Import<B>>;
pub type Sheet<B> = Page<MediaAsset<B>>;
pub type Model<H> = Editor<MediaAsset<<H as Inspect>::Backend>, <H as Inspect>::Text>;

/// Read access to a live editor without publishing a UI change.
pub trait Inspect {
    type Backend: Backend<Source: Send + Sync, Content: Media + Send + Sync> + 'static;
    type Text;
    fn editor(&self) -> &Model<Self>;
    fn state(&self) -> &State;
    fn snapshot(&self) -> Sheet<Self::Backend>;
    fn capture(
        &self,
        page: Sheet<Self::Backend>,
        id: usize,
    ) -> anyhow::Result<rovar_export::Job<Self::Backend>>;
}

/// Validation and receipt reservation happen before a commit.
pub trait Host: Inspect {
    fn state_mut(&mut self) -> &mut State;
    fn measure(&self, text: &Text, width: f32) -> [f32; 2];
    fn has_font(&self, family: &str) -> bool;
    fn commit(&mut self, document: Document<MediaAsset<Self::Backend>>, changed: &[String]);
    fn replace_pages(
        &mut self,
        pages: Vec<Sheet<Self::Backend>>,
        active: String,
        changed: &[String],
    ) -> Result<()>;
    fn activate(&mut self, page: &str) -> Result<()>;
    fn replay(&mut self, redo: bool) -> Result<()>;
    fn select(&mut self, ids: BTreeSet<usize>);
    fn frame(&mut self, rect: Rect, fit: bool) -> Result<()>;
}

pub struct Session<H: Inspect>(pub H);

impl<H: Inspect> Deref for Session<H> {
    type Target = Model<H>;
    fn deref(&self) -> &Self::Target {
        self.0.editor()
    }
}

/// Apply the already validated document to the parked pages, keeping live selection IDs.
pub fn install<A: Clone, T>(editor: &mut Editor<A, T>, document: Document<A>, changed: &[String]) {
    editor.history.borrow_mut().break_group();
    *editor.boolean_cache.borrow_mut() = Default::default();
    editor.pages.components = document.components;
    editor.pages.component_sets = document.component_sets;
    editor.pages.colors = document.colors;
    for (state, updated) in editor.pages.entries.iter_mut().zip(document.pages) {
        debug_assert_eq!(state.page.id, updated.id);
        if !changed.contains(&updated.id) {
            continue;
        }
        let remaining = rovar_core::components::ids(&updated);
        state.selection.retain(|id| remaining.contains(id));
        state.folded.retain(|id| remaining.contains(id));
        state.page = updated;
    }
}

pub struct State {
    session: String,
    receipts: BTreeMap<String, Receipt>,
    receipt_bytes: usize,
}

struct Receipt {
    fingerprint: [u8; 32],
    result: Arc<[u8]>,
}

impl Receipt {
    fn bytes(&self, request: &Request) -> usize {
        request.request_id.len() + self.fingerprint.len() + self.result.len()
    }
}

fn fingerprint(request: &Request) -> Result<[u8; 32]> {
    use sha2::{Digest, Sha256};
    let mut value =
        serde_json::to_value(request).map_err(|error| Error::invalid(error.to_string()))?;
    value.sort_all_objects();
    let bytes = serde_json::to_vec(&value).map_err(|error| Error::invalid(error.to_string()))?;
    Ok(Sha256::digest(bytes).into())
}
impl Default for State {
    fn default() -> Self {
        Self {
            session: uuid::Uuid::new_v4().to_string(),
            receipts: BTreeMap::new(),
            receipt_bytes: 0,
        }
    }
}

pub fn view<A, T>(editor: &Editor<A, T>) -> Value {
    json!({"zoom":editor.view.zoom,"pan":{"x":editor.view.pan.x,"y":editor.view.pan.y}})
}

fn selection<A: Clone + PartialEq, T>(editor: &Editor<A, T>) -> Value {
    if editor.single_selection().is_none() && editor.multi_selection.is_empty() {
        return json!([]);
    }
    let mut selected: Vec<_> = editor
        .identities()
        .filter(|(id, _)| editor.is_selected(*id))
        .collect();
    selected.sort_unstable_by_key(|(id, _)| *id);
    json!(selected.into_iter().map(|(_, uid)| uid).collect::<Vec<_>>())
}

impl State {
    pub fn id(&self) -> &str {
        &self.session
    }

    pub fn scope<A, T>(&self, document_id: &str, editor: &Editor<A, T>) -> Value {
        let history = editor.history.borrow();
        json!({"session_id":self.session,"document_id":document_id,
            "page_id":editor.pages.active,"revision":history.revision().to_string(),
            "history":{"can_undo":history.can_undo(),"can_redo":history.can_redo()}})
    }

    pub fn describe<A: Clone + PartialEq, T>(
        &self,
        document_id: &str,
        title: &str,
        editor: &Editor<A, T>,
        busy: bool,
    ) -> Value {
        let mut result = self.scope(document_id, editor);
        result["title"] = json!(title);
        result["pages"] = json!(
            editor
                .pages
                .entries
                .iter()
                .map(|p| json!({"id":p.page.id,"name":p.page.name}))
                .collect::<Vec<_>>()
        );
        result["components"] = json!(
            editor
                .pages
                .components
                .iter()
                .map(|(id, d)| json!({"id":id,"name":d.name}))
                .collect::<Vec<_>>()
        );
        result["selection"] = selection(editor);
        result["view"] = view(editor);
        result["start_frame_id"] = json!(editor.hierarchy.start.and_then(|id| {
            editor
                .boards
                .iter()
                .find(|board| board.id == id)
                .map(|board| board.uid)
        }));
        result["busy"] = json!(busy);
        result["remaining_apply_receipts"] = json!(p::MAX_RECEIPTS - self.receipts.len());
        result["remaining_receipt_bytes"] = json!(p::MAX_RECEIPT_BYTES - self.receipt_bytes);
        result
    }
}

impl<H: Inspect> Session<H> {
    fn document_revision(&self) -> u64 {
        self.history.borrow().revision()
    }
}

impl<H: Host> Session<H> {
    fn reserve(&self, request: &Request, result: &Value) -> Result<Receipt> {
        let receipt = Receipt {
            fingerprint: fingerprint(request)?,
            result: serde_json::to_vec(result)
                .map_err(|e| Error::invalid(e.to_string()))?
                .into(),
        };
        let state = self.0.state();
        if state.receipts.len() >= p::MAX_RECEIPTS
            || state.receipt_bytes.saturating_add(receipt.bytes(request)) > p::MAX_RECEIPT_BYTES
        {
            return Err(Error::new(
                "LIMIT_REACHED",
                "Session receipt capacity reached; reopen the document for a new session",
            ));
        }
        Ok(receipt)
    }

    fn acknowledge(
        &mut self,
        request: &Request,
        result: Value,
        receipt: Receipt,
    ) -> p::Reply<H::Backend> {
        let state = self.0.state_mut();
        state.receipt_bytes += receipt.bytes(request);
        state.receipts.insert(request.request_id.clone(), receipt);
        p::Reply::Ready(result)
    }
}
