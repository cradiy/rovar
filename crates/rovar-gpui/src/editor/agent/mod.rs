use super::*;
use crate::{
    agent::protocol::{self as p, Error, Request, Result},
    asset::AssetContent,
    document::{Document, Page},
    render::svg::Host as Backend,
};
pub(super) use rovar_agent::editor::State;
use rovar_agent::editor::{self, Host, Inspect, Session};
use serde_json::Value;
use std::collections::BTreeSet;

#[cfg(test)]
mod tests;

impl editor::Media for AssetContent {
    fn svg_editability(&self) -> Option<std::result::Result<(), &str>> {
        let AssetContent::Svg(svg) = self else {
            return None;
        };
        Some(svg.editable.as_ref().map(|_| ()).map_err(String::as_str))
    }
}

impl Workspace {
    pub(crate) fn agent_session_id(&self) -> &str {
        self.agent.id()
    }

    pub(crate) fn agent_scope(&self, document_id: &str) -> Value {
        self.agent.scope(document_id, &self.model)
    }

    pub(crate) fn agent_session(
        &self,
        document_id: &str,
        title: &str,
        window: &Window,
        cx: &gpui::App,
    ) -> Value {
        self.agent
            .describe(document_id, title, &self.model, self.agent_busy(window, cx))
    }

    pub(crate) fn agent_busy(&self, window: &Window, cx: &gpui::App) -> bool {
        !self.sync_ready(cx)
            || self.history.borrow().is_previewing()
            || self.preview_read_only()
            || self.presentation.player.is_some()
            || self.draft.is_some()
            || self.gesture.is_some()
            || self.box_draft.is_some()
            || self.layer_drag.is_some()
            || self.selection_resize.is_some()
            || self.path_before.is_some()
            || self.page_panel.renaming.is_some()
            || self.sidebar.renaming.is_some()
            || self.corner_editor.editing()
            || self.spacing.editing()
            || self.texts.iter().any(|t| t.editor.read(cx).editing)
            || self
                .inspector
                .fields
                .iter()
                .any(|f| f.read(cx).focus_handle(cx).is_focused(window))
            || self
                .rename_input
                .read(cx)
                .focus_handle(cx)
                .is_focused(window)
    }

    pub(crate) fn agent_request(
        &mut self,
        request: &Request,
        imports: Option<&crate::agent::imports::Prepared>,
        active_tab: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<p::Reply<Backend>> {
        let busy = self.agent_busy(window, cx);
        Session(Bridge {
            workspace: self,
            window,
            cx,
        })
        .request(request, imports, active_tab, busy)
    }
}

struct Bridge<'a, 'cx> {
    workspace: &'a mut Workspace,
    window: &'a mut Window,
    cx: &'a mut Context<'cx, Workspace>,
}

impl Inspect for Bridge<'_, '_> {
    type Backend = Backend;
    type Text = crate::scene::text::TextBinding;
    fn editor(&self) -> &Editor {
        &self.workspace.model
    }
    fn state(&self) -> &State {
        &self.workspace.agent
    }
    fn snapshot(&self) -> Page {
        self.workspace.snapshot_page(self.cx)
    }
    fn capture(&self, page: Page, id: usize) -> anyhow::Result<rovar_export::Job<Backend>> {
        Ok(super::export::jobs(page, [id].into(), self.window)?.remove(0))
    }
}

impl Host for Bridge<'_, '_> {
    fn state_mut(&mut self) -> &mut State {
        &mut self.workspace.agent
    }
    fn has_font(&self, family: &str) -> bool {
        family == crate::ui::font::SYSTEM
            || self
                .cx
                .text_system()
                .all_font_names()
                .iter()
                .any(|f| f == family)
    }
    fn measure(&self, text: &rovar_core::document::Text, width: f32) -> [f32; 2] {
        crate::scene::text::measure_content(
            &text.content,
            &text.styles,
            width,
            self.window.text_system(),
        )
    }
    fn commit(&mut self, document: Document, changed: &[String]) {
        let editor = &mut *self.workspace;
        let before = editor.page_edit(changed, self.cx);
        editor.shape_paths.borrow_mut().clear();
        editor.components.revision = None;
        editor::install(&mut editor.model, document, changed);
        if changed.contains(&editor.pages.active) {
            let active = editor.pages.current().page.clone();
            let remaining = rovar_core::components::ids(&active);
            let selection = editor
                .selection_ids()
                .intersection(&remaining)
                .copied()
                .collect();
            editor.load_page(active, self.window, self.cx);
            editor.set_selection(selection, self.cx);
        }
        editor.record_page_edit(before);
        self.cx.notify();
    }
    fn replace_pages(
        &mut self,
        pages: Vec<Page>,
        active: String,
        changed: &[String],
    ) -> Result<()> {
        let editor = &mut *self.workspace;
        let before = editor.page_edit(changed, self.cx);
        editor.park_page(self.cx);
        let switch = active != editor.pages.active;
        editor.pages.replace_pages(pages, active.clone());
        if switch {
            editor.restore_page(&active, self.window, self.cx);
        }
        editor.record_page_edit(before);
        self.cx.notify();
        Ok(())
    }
    fn activate(&mut self, page: &str) -> Result<()> {
        self.workspace.park_page(self.cx);
        self.workspace.activate_page(page, self.window, self.cx);
        Ok(())
    }
    fn replay(&mut self, redo: bool) -> Result<()> {
        self.workspace.undo_redo(redo, self.window, self.cx);
        Ok(())
    }
    fn select(&mut self, ids: BTreeSet<usize>) {
        self.workspace.set_selection(ids, self.cx);
    }
    fn frame(&mut self, rect: rovar_core::geometry::Rect, fit: bool) -> Result<()> {
        let size = self.workspace.bounds.get().size;
        let (left, right) = self.workspace.canvas_insets();
        if f32::from(size.width) <= left + right || f32::from(size.height) <= 0. {
            return Err(Error::new("BUSY", "Canvas layout is not ready"));
        }
        self.workspace.frame_canvas_rect(rect, fit, self.cx);
        Ok(())
    }
}
