use super::*;
use crate::{
    document::Page,
    i18n::{message, t},
    scene::history::PageEdit,
};
use std::collections::BTreeMap;

#[cfg(test)]
mod tests;
mod view;
pub(super) use crate::scene::history::SavedPage as PageState;

pub(crate) use rovar_core::pages::PageViews;
pub(super) type Pages = rovar_core::pages::Pages<std::sync::Arc<crate::asset::FileAsset>>;

pub(super) fn initial_pages() -> Pages {
    Pages::new(Page::empty(message(
        "page-default-name",
        &[("id", "1".into())],
    )))
}

pub(super) struct Panel {
    expanded: bool,
    pub(super) renaming: Option<String>,
    input: Entity<TextInput>,
    pub(super) delete: Option<String>,
    row_bounds: Rc<std::cell::RefCell<BTreeMap<String, Bounds<Pixels>>>>,
    _subscriptions: Vec<Subscription>,
}

impl Panel {
    pub fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self {
        let input = cx.new(TextInput::new);
        let mut subscriptions =
            vec![
                cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| {
                    if matches!(event, InputEvent::Submit(_)) {
                        this.finish_page_rename(true, window, cx);
                    }
                }),
            ];
        subscriptions.push(
            cx.on_blur(&input.focus_handle(cx), window, |this, window, cx| {
                if this.page_panel.renaming.is_some() {
                    this.finish_page_rename(true, window, cx);
                }
            }),
        );
        Self {
            expanded: true,
            renaming: None,
            input,
            delete: None,
            row_bounds: Default::default(),
            _subscriptions: subscriptions,
        }
    }
}

impl Workspace {
    fn current_page_state(&self, cx: &gpui::App) -> PageState {
        PageState {
            page: self.snapshot_page(cx),
            view: self.view_state(),
            selection: self.selection_ids(),
            folded: self.sidebar.folded.clone(),
        }
    }
    pub(super) fn park_page(&mut self, cx: &gpui::App) {
        let state = self.current_page_state(cx);
        self.pages.park(state);
    }
    pub(super) fn activate_page(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.restore_page(id, window, cx);
        self.focus_canvas(window, cx);
    }

    pub(super) fn restore_page(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(state) = self.pages.activate(id) else {
            return;
        };
        self.history.borrow_mut().set_page(id.into());
        self.selected = None;
        self.selected_text = None;
        self.selected_shape = None;
        self.multi_selection.clear();
        self.vector_edit = None;
        self.selected_node = None;
        self.vector_hover = None;
        self.tools.drawing = None;
        self.shape_paths.borrow_mut().clear();
        *self.boolean_cache.borrow_mut() = Default::default();
        self.media.clear_page();
        self.load_page(state.page, window, cx);
        self.restore_view(state.view);
        self.sidebar.folded = state.folded;
        self.set_selection(state.selection, cx);
        cx.notify();
    }
    pub(super) fn switch_page(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.pages.active == id || !self.pages.entries.iter().any(|p| p.page.id == id) {
            return;
        }
        self.finish_page_rename(true, window, cx);
        self.finish_rename(true, window, cx);
        self.suspend(window, cx);
        self.sync_components(window, cx);
        self.park_page(cx);
        self.activate_page(id, window, cx);
    }
    pub(crate) fn page_views(&self) -> PageViews {
        self.pages.views(self.view_state())
    }
    pub(crate) fn restore_page_views(
        &mut self,
        views: PageViews,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = self.pages.restore_views(views);
        self.activate_page(&id, window, cx);
    }
    pub(in crate::editor) fn page_edit(&self, ids: &[String], cx: &gpui::App) -> PageEdit {
        self.pages.checkpoint(ids, || self.current_page_state(cx))
    }
    pub(in crate::editor) fn record_page_edit(&mut self, before: PageEdit) {
        self.history
            .borrow_mut()
            .record_for(before.active.clone(), vec![Change::Pages { value: before }]);
    }
    pub(super) fn replay_page_edit(
        &mut self,
        value: &mut PageEdit,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.suspend(window, cx);
        self.park_page(cx);
        self.pages.replay(value);
        self.components.rename = None;
        self.components.revision = None;
        let target = self.pages.active.clone();
        self.activate_page(&target, window, cx);
    }
    pub(super) fn add_page(
        &mut self,
        duplicate: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.suspend(window, cx);
        self.finish_page_rename(true, window, cx);
        self.sync_components(window, cx);
        self.park_page(cx);
        let page = if let Some(id) = duplicate {
            let Some(source) = self.pages.entries.iter().find(|p| p.page.id == id) else {
                return;
            };
            source.page.duplicate(message(
                "page-copy-name",
                &[("name", source.page.name.chars().take(180).collect())],
            ))
        } else {
            let mut number = self.pages.entries.len() + 1;
            let name = loop {
                let name = message("page-default-name", &[("id", number.to_string())]);
                if !self.pages.entries.iter().any(|p| p.page.name == name) {
                    break name;
                }
                number += 1;
            };
            Page::empty(name)
        };
        let id = page.id.clone();
        let after = duplicate.unwrap_or(&self.pages.active).to_owned();
        let Some(before) = self.pages.insert_after(&after, page) else {
            return;
        };
        self.page_panel.expanded = true;
        self.activate_page(&id, window, cx);
        self.record_page_edit(before);
    }
    pub(super) fn delete_page(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.page_panel.delete = None;
        if self.pages.entries.len() <= 1 || self.pages.index(id).is_none() {
            return;
        }
        self.suspend(window, cx);
        self.park_page(cx);
        let Some(before) = self.pages.remove(id) else {
            return;
        };
        if self.pages.active != before.active {
            let target = self.pages.active.clone();
            self.activate_page(&target, window, cx);
        }
        self.record_page_edit(before);
        cx.notify();
    }
    pub(super) fn reorder_page(&mut self, id: &str, before: Option<&str>, cx: &mut Context<Self>) {
        if let Some(edit) = self.pages.move_before(id, before) {
            self.record_page_edit(edit);
            cx.notify();
        }
    }
}
