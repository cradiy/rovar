use super::*;
use crate::scene::bezier::local;
use rovar_core::editor::{LayerClipboard, LayerFragment, Paste};

type Asset = std::sync::Arc<crate::asset::FileAsset>;
type Fragment = LayerFragment<Asset>;

#[derive(Default)]
struct Clipboard(Option<LayerClipboard<Asset, gpui::EntityId>>);
impl gpui::Global for Clipboard {}

fn copy_name(name: String) -> String {
    crate::i18n::message("copy-name", &[("name", name)])
}

impl Workspace {
    pub(in crate::editor) fn can_paste_objects(&self, cx: &gpui::App) -> bool {
        cx.try_global::<Clipboard>()
            .and_then(|c| c.0.as_ref())
            .is_some_and(|clipboard| {
                cx.read_from_clipboard()
                    .as_ref()
                    .and_then(|item| item.metadata())
                    == Some(&clipboard.marker)
            })
    }

    fn snapshot_selection(&self, cx: &gpui::App) -> Fragment {
        self.model
            .selection_fragment(|text| text.read(cx).snapshot())
    }

    pub(in crate::editor) fn copy_selection(&mut self, cx: &mut Context<Self>) {
        if self.selection_ids().is_empty() {
            return;
        }
        self.seal_text_edits(cx);
        let clipboard = LayerClipboard::new(cx.entity_id(), self.snapshot_selection(cx));
        cx.write_to_clipboard(gpui::ClipboardItem::new_string_with_metadata(
            crate::i18n::count("clipboard-summary", clipboard.root_count()),
            clipboard.marker.clone(),
        ));
        cx.set_global(Clipboard(Some(clipboard)));
    }

    pub(in crate::editor) fn paste_selection(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.paste_objects(false, window, cx);
    }

    pub(in crate::editor) fn paste_in_place(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.paste_objects(true, window, cx);
    }

    pub(in crate::editor) fn cut_selection(&mut self, cx: &mut Context<Self>) {
        if self.selection_ids().is_empty() {
            return;
        }
        self.copy_selection(cx);
        self.delete_selected(cx);
    }

    fn paste_objects(&mut self, in_place: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_paste_objects(cx) {
            return;
        }
        let target = cx.entity_id();
        let clipboard = cx.global_mut::<Clipboard>().0.as_mut().unwrap();
        let (fragment, paste) = clipboard.paste(&target, in_place, copy_name);
        self.insert_copies(fragment, paste, window, cx);
    }

    pub(in crate::editor) fn duplicate_selection(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.seal_text_edits(cx);
        self.sync_components(window, cx);
        let Some((origin, paste)) = self.model.duplicate_placement(copy_name) else {
            return;
        };
        self.insert_copies(self.snapshot_selection(cx), paste, window, cx);
        self.model.remember_duplicate(origin);
    }

    pub(in crate::editor) fn move_selection_to_page(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if id == self.pages.active
            || self.pages.index(id).is_none()
            || self.selection_ids().is_empty()
            || self
                .selection_ids()
                .iter()
                .any(|id| !self.layer_editable(*id))
        {
            return;
        }
        self.suspend(window, cx);
        let before = self.page_edit(&[self.pages.active.clone(), id.into()], cx);
        let fragment = self.snapshot_selection(cx);
        let paste = Paste {
            offset: Default::default(),
            in_place: true,
            same_document: true,
            copy_name: None,
        };
        {
            let _pause = self.history.borrow().pause_recording();
            self.delete_selected(cx);
            self.switch_page(id, window, cx);
            self.insert_copies(fragment, paste, window, cx);
        }
        self.record_page_edit(before);
        cx.notify();
    }

    pub(in crate::editor) fn insert_component_page(
        &mut self,
        document: crate::document::Page,
        name: String,
        offset: Point<f32>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.cancel_gesture(window, cx);
        self.seal_text_edits(cx);
        self.tools.drawing = None;
        self.vector_edit = None;
        let paste = Paste {
            offset: local(offset),
            in_place: false,
            same_document: true,
            copy_name: None,
        };
        self.insert_copies(Fragment::component(document, name), paste, window, cx);
    }

    fn insert_copies(
        &mut self,
        fragment: Fragment,
        paste: Paste,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let before = fragment.checkpoint(&self.pages, || {
            self.model.page_state(self.snapshot_page(cx))
        });
        let mut host = crate::editor::history::TextHost {
            history: self.history.clone(),
            window,
            cx,
        };
        if let Some(selection) = self
            .model
            .insert_fragment(fragment, paste, before, &mut host)
        {
            self.set_selection(selection, cx);
            self.focus.focus(window, cx);
            cx.notify();
        }
    }
}
