use super::{Studio, Ui};
use crate::{
    canvas,
    document::{Asset, Canvas},
    export,
};
use rovar_agent::{
    editor::{self, Host, Inspect, Prepared, Session, State},
    protocol::{Error, Reply, Request, Result},
};
use rovar_core::{
    document::{Document, Page, Text},
    geometry::Rect,
    text::{SYSTEM_FONT, TextBuffer},
};
use solor::TextShaper;
use std::{collections::BTreeSet, ops::Deref};

pub(super) fn session_index(studio: &Studio, request: &Request) -> Result<usize> {
    let index = studio.tabs.iter().position(|tab| {
        request.session_id.as_deref() == Some(tab.agent.id())
            && request.document_id.as_deref() == Some(tab.document_id())
            && tab.editor().is_some()
    }).ok_or_else(|| Error::new("SESSION_CLOSED",
        "No matching loaded session; call session.describe and use its document_id and session_id"))?;
    if studio.tabs[index].closing || studio.quitting || studio.window.transferring() {
        return Err(Error::new(
            "BUSY",
            "Window or tab has a pending interaction",
        ));
    }
    Ok(index)
}

fn target(studio: &Studio, ui: Ui, request: &Request) -> Result<usize> {
    let index = session_index(studio, request)?;
    if ui.busy {
        return Err(Error::new(
            "BUSY",
            "Window or tab has a pending interaction",
        ));
    }
    Ok(index)
}

pub(super) fn query(
    studio: &Studio,
    ui: Ui,
    request: &Request,
) -> Result<Option<Reply<export::Host>>> {
    let index = target(studio, ui, request)?;
    Session(Bridge {
        studio,
        index,
        ui,
        fonts: &[],
    })
    .query(
        request,
        studio.active == Some(index),
        super::editing(studio, index),
    )
}

pub(super) fn request(
    studio: &mut Studio,
    ui: Ui,
    request: &Request,
    imports: Option<&Prepared<export::Host>>,
    fonts: &[String],
) -> Result<Reply<export::Host>> {
    let index = target(studio, ui, request)?;
    if studio.tabs[index].deleted {
        return Err(Error::new(
            "SESSION_CLOSED",
            "The document was deleted on the server",
        ));
    }
    let active = Some(index) == studio.active;
    let busy = super::editing(studio, index);
    let mut session = Session(Bridge {
        studio: &mut *studio,
        index,
        ui,
        fonts,
    });
    let revision = session.history.borrow().revision();
    let reply = session.request(request, imports, active, busy)?;
    if session.history.borrow().revision() != revision
        || matches!(
            request.method.as_str(),
            "pages.activate" | "canvas.focus" | "canvas.fit" | "selection.set"
        )
    {
        studio.tab_changed(index);
    }
    Ok(reply)
}

struct Bridge<'a, T> {
    studio: T,
    index: usize,
    ui: Ui,
    fonts: &'a [String],
}

fn invalid(error: anyhow::Error) -> Error {
    Error::invalid(error.to_string())
}

impl<T: Deref<Target = Studio>> Inspect for Bridge<'_, T> {
    type Backend = export::Host;
    type Text = TextBuffer;
    fn editor(&self) -> &Canvas {
        self.studio.tabs[self.index]
            .editor()
            .expect("matched loaded document")
    }
    fn state(&self) -> &State {
        &self.studio.tabs[self.index].agent
    }
    fn snapshot(&self) -> Page<Asset> {
        self.editor().capture_page(|t| t)
    }
    fn capture(&self, page: Page<Asset>, id: usize) -> anyhow::Result<export::Job> {
        export::capture(page, id, &self.studio.shaper)
    }
}

impl Bridge<'_, &mut Studio> {
    fn edit(&mut self) -> (&mut Canvas, &TextShaper) {
        let editor = self.studio.tabs[self.index]
            .editor_mut()
            .expect("matched loaded document");
        (editor, &self.studio.shaper)
    }
}

impl Host for Bridge<'_, &mut Studio> {
    fn state_mut(&mut self) -> &mut State {
        &mut self.studio.tabs[self.index].agent
    }
    fn measure(&self, text: &Text, width: f32) -> [f32; 2] {
        canvas::measure(&self.studio.shaper)(text, width)
    }
    fn has_font(&self, family: &str) -> bool {
        family == SYSTEM_FONT
            || self
                .fonts
                .binary_search_by(|f| f.as_str().cmp(family))
                .is_ok()
    }
    fn commit(&mut self, document: Document<Asset>, changed: &[String]) {
        let (editor, _) = self.edit();
        let before = editor.pages_checkpoint(changed);
        editor::install(editor, document, changed);
        if changed.contains(&editor.pages.active) {
            editor.apply_live_page(editor.pages.current().page.clone());
        }
        editor.duplicate = None;
        editor.record_page_edit(before);
    }
    fn replace_pages(
        &mut self,
        pages: Vec<Page<Asset>>,
        active: String,
        changed: &[String],
    ) -> Result<()> {
        let (editor, shaper) = self.edit();
        editor
            .replace_pages(pages, active, changed, canvas::measure(shaper))
            .map_err(invalid)
    }
    fn activate(&mut self, page: &str) -> Result<()> {
        let (editor, shaper) = self.edit();
        editor
            .switch_page(page, canvas::measure(shaper))
            .map_err(invalid)?;
        Ok(())
    }
    fn replay(&mut self, redo: bool) -> Result<()> {
        let (editor, shaper) = self.edit();
        editor
            .replay_history(redo, canvas::measure(shaper))
            .map_err(invalid)?;
        editor.duplicate = None;
        Ok(())
    }
    fn select(&mut self, ids: BTreeSet<usize>) {
        let (editor, _) = self.edit();
        editor.select_layers(ids);
        editor.reveal_selected_layer();
    }
    fn frame(&mut self, rect: Rect, fit: bool) -> Result<()> {
        let size = self.studio.gesture.size.get();
        let (width, height) = (size.width.get(), size.height.get());
        let insets = self.ui.insets;
        if width <= insets.0 + insets.1 || height <= 0. {
            return Err(Error::new("BUSY", "Canvas layout is not ready"));
        }
        self.edit().0.view.frame(rect, fit, width, height, insets);
        Ok(())
    }
}
