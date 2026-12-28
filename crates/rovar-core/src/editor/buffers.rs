//! Document editing with directly owned text buffers. Layout still uses the
//! host's font measurement so saved geometry agrees with the canvas.
use super::*;
use crate::{
    auto_layout::{GridTracks, resolve_page},
    components,
    document::{Document, Text},
    geometry::Point,
    history::TextHistory,
    paint::ColorStyle,
    presentation::paint::ImageAsset,
    text::Snapshot,
};
use anyhow::{Result, ensure};

struct Buffers;

impl TextHistory<TextBuffer> for Buffers {
    fn bind(&mut self, _id: usize, value: Snapshot) -> TextBuffer {
        let mut buffer = TextBuffer::default();
        buffer.restore(value);
        buffer.editing = false;
        buffer
    }
    fn snapshot(&self, text: &TextBuffer) -> Snapshot {
        text.snapshot()
    }
    fn swap(&mut self, text: &mut TextBuffer, value: Snapshot) -> Snapshot {
        let current = text.snapshot();
        text.restore(value);
        current
    }
}

impl<A: Clone + PartialEq> Editor<A> {
    /// Open a validated document, returning its stable ID alongside its editor.
    pub fn open_document(document: Document<A>) -> (String, Self) {
        Self::open_with_views(document, Default::default())
    }

    pub fn open_with_views(
        document: Document<A>,
        views: crate::pages::PageViews,
    ) -> (String, Self) {
        let mut editor = Self::new(document.first_page().name.clone());
        let id = editor.prepare_document(document);
        let active = editor.pages.restore_views(views);
        editor.restore_buffers(&active);
        (id, editor)
    }

    fn restore_buffers(&mut self, id: &str) {
        let (page, selection) = self.begin_page(id).expect("existing page");
        self.install_page(page, false, |text, _| {
            let mut buffer = TextBuffer::default();
            buffer.load_document_text(text);
            buffer
        });
        self.select_layers(selection);
        self.reveal_selected_layer();
    }

    pub fn seal_text_edits(&mut self) {
        let mut history = self.history.borrow_mut();
        for item in &mut self.texts {
            history.finish_composition(item.id, &mut item.editor);
        }
        history.break_group();
    }
}

impl<A: Clone + PartialEq + ImageAsset> Editor<A> {
    /// Install a resolved page, keeping unchanged text buffers and the live selection.
    pub fn apply_live_page(&mut self, page: Page<A>) {
        self.install_page(page, true, |text, old| {
            let mut buffer = old.unwrap_or_default();
            if !buffer.matches_document(&text) {
                buffer.load_document_text(text);
            }
            buffer
        });
        self.select_layers(self.selection_ids());
    }

    pub fn set_document_color(&mut self, id: String, value: Option<ColorStyle>) -> Result<bool> {
        if let Some(style) = &value {
            style.validate()?;
        }
        let existing = self.pages.colors.get(&id);
        if existing == value.as_ref() {
            return Ok(false);
        }
        let update_links = existing.is_some();
        self.seal_text_edits();
        let ids: Vec<_> = if update_links {
            self.pages.park(self.page_state(self.capture_page(|t| t)));
            self.pages
                .entries
                .iter()
                .map(|s| s.page.id.clone())
                .collect()
        } else {
            Vec::new()
        };
        let before = self.pages.checkpoint(&ids, || self.pages.current().clone());
        if update_links {
            self.pages.set_color(id, value);
            self.apply_live_page(self.pages.current().page.clone());
        } else if let Some(value) = value {
            self.pages.colors.insert(id, value);
        }
        self.record_page_edit(before);
        Ok(true)
    }

    /// Layout previews update geometry without publishing intermediate values to instances.
    pub fn reflow(
        &mut self,
        mut measure: impl FnMut(&Text, f32) -> [f32; 2],
        sync_components: bool,
    ) -> Result<std::collections::BTreeMap<usize, GridTracks>> {
        let layout = !self.hierarchy.layouts.is_empty() || !self.hierarchy.sizing.is_empty();
        let sync = sync_components && !self.hierarchy.components.is_empty();
        if !layout && !sync {
            return Ok(Default::default());
        }
        let mut page = self.capture_page(|text| text);
        let mut tracks = resolve_page(&mut page, &mut measure)?;
        if sync {
            if self.pages.sync_components(Some(page))? {
                let mut resolved = self.pages.current().page.clone();
                tracks = resolve_page(&mut resolved, measure)?;
                self.apply_live_page(resolved);
            } else if layout {
                self.apply_layout(self.pages.current().page.clone());
            }
        } else {
            self.apply_layout(page);
        }
        Ok(tracks)
    }

    pub fn insert_component(&mut self, placement: Placement<'_, A>, offset: Point) -> Result<()> {
        self.seal_text_edits();
        let root =
            self.place_component(placement, offset, self.capture_page(|t| t), &mut Buffers)?;
        self.select_layer(Some(root));
        self.reveal_selected_layer();
        Ok(())
    }

    pub fn current_checkpoint(&self) -> crate::history::PageEdit<A> {
        self.live_checkpoint(self.capture_page(|text| text))
    }

    pub fn pages_checkpoint(&self, ids: &[String]) -> crate::history::PageEdit<A> {
        self.pages
            .checkpoint(ids, || self.page_state(self.capture_page(|text| text)))
    }

    /// Apply a validated page list without resetting the live view when it remains active.
    pub fn replace_pages(
        &mut self,
        pages: Vec<Page<A>>,
        active: String,
        changed: &[String],
        measure: impl FnMut(&Text, f32) -> [f32; 2],
    ) -> Result<()> {
        let before = self.pages_checkpoint(changed);
        self.park_page(measure)?;
        let switch = self.pages.active != active;
        self.pages.replace_pages(pages, active.clone());
        if switch {
            self.restore_buffers(&active);
        }
        self.record_page_edit(before);
        Ok(())
    }

    pub fn reset_instance(&mut self, root: usize) -> Result<()> {
        ensure!(
            self.descendants(&BTreeSet::from([root]))
                .iter()
                .all(|&id| self.layer_editable(id)),
            "Instance contains locked layers"
        );
        self.seal_text_edits();
        let mut page = self.capture_page(|t| t);
        let mut definitions = self.pages.components.clone();
        components::reset_instance(&mut page, root, &mut definitions)?;
        let before = self.current_checkpoint();
        self.pages.components = definitions;
        self.apply_live_page(page);
        self.record_page_edit(before);
        Ok(())
    }

    pub fn switch_variant(&mut self, root: usize, target: &str) -> Result<()> {
        ensure!(self.layer_editable(root), "Cannot edit this instance");
        self.seal_text_edits();
        let mut page = self.capture_page(|t| t);
        components::variants::switch(
            &mut page,
            root,
            target,
            &self.pages.components,
            &self.pages.component_sets,
        )?;
        let before = self.current_checkpoint();
        self.apply_live_page(page);
        self.record_page_edit(before);
        Ok(())
    }

    pub fn paste_fragment(&mut self, fragment: LayerFragment<A>, paste: Paste) -> bool {
        self.seal_text_edits();
        let before = fragment.checkpoint(&self.pages, || self.page_state(self.capture_page(|t| t)));
        let Some(selection) = self.insert_fragment(fragment, paste, before, &mut Buffers) else {
            return false;
        };
        self.select_layers(selection);
        self.reveal_selected_layer();
        true
    }

    pub fn resolved_page(&self, measure: impl FnMut(&Text, f32) -> [f32; 2]) -> Result<Page<A>> {
        let mut page = self.capture_page(|text| text);
        resolve_page(&mut page, measure)?;
        Ok(page)
    }

    fn park_page(&mut self, measure: impl FnMut(&Text, f32) -> [f32; 2]) -> Result<()> {
        self.seal_text_edits();
        let mut page = self.resolved_page(measure)?;
        if !self.pages.components.is_empty() {
            if page.hierarchy.components.is_empty() {
                self.pages.sync_components(None)?;
            } else {
                self.pages.sync_components(Some(page))?;
                page = self.pages.current().page.clone();
            }
        }
        self.pages.park(self.page_state(page));
        Ok(())
    }

    pub fn insert_page(
        &mut self,
        after: &str,
        page: Page<A>,
        measure: impl FnMut(&Text, f32) -> [f32; 2],
    ) -> Result<bool> {
        self.park_page(measure)?;
        Ok(self.insert_parked_page(after, page))
    }

    pub fn duplicate_page(
        &mut self,
        id: &str,
        name: String,
        measure: impl FnMut(&Text, f32) -> [f32; 2],
    ) -> Result<bool> {
        let Some(index) = self.pages.index(id) else {
            return Ok(false);
        };
        self.park_page(measure)?;
        let page = self.pages.entries[index].page.duplicate(name);
        Ok(self.insert_parked_page(id, page))
    }

    fn insert_parked_page(&mut self, after: &str, page: Page<A>) -> bool {
        let Some(before) = self.pages.insert_after(after, page) else {
            return false;
        };
        self.restore_buffers(&self.pages.active.clone());
        self.record_page_edit(before);
        true
    }

    pub fn rename_page(&mut self, id: &str, name: &str) -> bool {
        let Some(index) = self.pages.index(id) else {
            return false;
        };
        let name = name.trim();
        if name.is_empty()
            || name.chars().count() > 200
            || self.pages.entries[index].page.name == name
        {
            return false;
        }
        self.seal_text_edits();
        let before = self
            .pages
            .checkpoint(&[id.into()], || self.page_state(self.capture_page(|t| t)));
        self.pages.entries[index].page.name = name.into();
        self.record_page_edit(before);
        true
    }

    pub fn move_selection_to_page(
        &mut self,
        id: &str,
        measure: impl FnMut(&Text, f32) -> [f32; 2],
    ) -> Result<bool> {
        let selection = self.selection_ids();
        if self.pages.active == id
            || self.pages.index(id).is_none()
            || selection.is_empty()
            || selection.iter().any(|&id| !self.layer_editable(id))
        {
            return Ok(false);
        }
        self.seal_text_edits();
        let mut before = self
            .pages
            .checkpoint(&[self.pages.active.clone(), id.into()], || {
                self.page_state(self.capture_page(|t| t))
            });
        let fragment = self.selection_fragment(TextBuffer::snapshot);
        let moved = {
            let _pause = self.history.borrow().pause_recording();
            self.delete_selection(TextBuffer::snapshot);
            self.switch_page(id, measure).map(|switched| {
                switched
                    && self.paste_fragment(
                        fragment,
                        Paste {
                            offset: Default::default(),
                            in_place: true,
                            same_document: true,
                            copy_name: None,
                        },
                    )
            })
        };
        if matches!(moved, Ok(true)) {
            self.record_page_edit(before);
        } else {
            self.pages.replay(&mut before);
            self.restore_buffers(&self.pages.active.clone());
        }
        moved
    }

    pub fn remove_page(
        &mut self,
        id: &str,
        measure: impl FnMut(&Text, f32) -> [f32; 2],
    ) -> Result<bool> {
        let active = id == self.pages.active;
        self.park_page(measure)?;
        let Some(before) = self.pages.remove(id) else {
            return Ok(false);
        };
        if active {
            self.restore_buffers(&self.pages.active.clone());
        }
        self.record_page_edit(before);
        Ok(true)
    }

    pub fn switch_page(
        &mut self,
        id: &str,
        measure: impl FnMut(&Text, f32) -> [f32; 2],
    ) -> Result<bool> {
        if self.pages.active == id || self.pages.index(id).is_none() {
            return Ok(false);
        }
        self.park_page(measure)?;
        self.restore_buffers(id);
        Ok(true)
    }

    pub fn replay_history(
        &mut self,
        redo: bool,
        measure: impl FnMut(&Text, f32) -> [f32; 2],
    ) -> Result<bool> {
        self.seal_text_edits();
        // Resolve the outgoing page before consuming history. A failed layout
        // must leave the undo and redo stacks untouched.
        let park = {
            let history = self.history.borrow();
            let Some((id, changes)) = history.pending(redo) else {
                return Ok(false);
            };
            let pages = matches!(changes, [Change::Pages { .. }]);
            ensure!(
                pages || self.pages.index(id).is_some(),
                "Missing history page"
            );
            pages || id != self.pages.active
        };
        if park {
            self.park_page(measure)?;
        }
        let (id, mut changes) = self
            .history
            .borrow_mut()
            .take(redo)
            .expect("pending history entry");
        if let [Change::Pages { value }] = changes.as_mut_slice() {
            self.pages.replay(value);
            self.restore_buffers(&self.pages.active.clone());
            self.history.borrow_mut().finish_replay(changes, redo);
        } else {
            if id != self.pages.active {
                self.restore_buffers(&id);
            }
            let replay = self.replay_changes(changes, redo, &mut Buffers);
            self.restore_replay_selection(replay);
            self.reveal_selected_layer();
        }
        Ok(true)
    }
}
