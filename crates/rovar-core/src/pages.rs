//! Ordered pages and resources shared by all pages in an open document.
//! While editing, the host supplies the live page in place of its parked copy.
use crate::{
    components::{self, Definitions},
    document::{Document, Page, Sets},
    geometry::Point,
    history::{PageEdit, SavedPage},
    paint::{ColorStyle, Palette, styles},
    presentation::paint::ImageAsset,
};
use std::collections::BTreeMap;

#[derive(Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PageViews {
    pub active: String,
    pub pages: BTreeMap<String, [f32; 3]>,
    /// Logical canvas size when pan offsets were last saved on this device.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub viewport: Option<Point>,
}

pub struct Pages<A> {
    pub entries: Vec<SavedPage<A>>,
    pub active: String,
    pub generation: usize,
    pub colors: Palette,
    pub components: Definitions<A>,
    pub component_sets: Sets,
    pub(crate) viewport: Option<Point>,
}

impl<A: Clone> Page<A> {
    pub fn duplicate(&self, name: String) -> Self {
        let mut page = self.clone();
        page.id = uuid::Uuid::new_v4().to_string();
        page.name = name;
        page.renew_node_ids();
        for binding in page.hierarchy.components.values_mut() {
            binding.master = false;
        }
        page
    }
}

impl<A: Clone> Pages<A> {
    pub fn new(page: Page<A>) -> Self {
        Self {
            active: page.id.clone(),
            entries: vec![SavedPage::new(page)],
            generation: 0,
            colors: Palette::new(),
            components: Definitions::new(),
            component_sets: Sets::new(),
            viewport: None,
        }
    }

    /// Replace the document with an already validated snapshot.
    pub fn load(&mut self, document: Document<A>) -> String {
        self.active = document.first_page().id.clone();
        self.entries = document.pages.into_iter().map(SavedPage::new).collect();
        self.colors = document.colors;
        self.components = document.components;
        self.component_sets = document.component_sets;
        self.generation += 1;
        document.id
    }

    pub fn index(&self, id: &str) -> Option<usize> {
        self.entries.iter().position(|entry| entry.page.id == id)
    }

    fn active_index(&self) -> usize {
        self.index(&self.active).expect("active page")
    }

    pub fn current(&self) -> &SavedPage<A> {
        &self.entries[self.active_index()]
    }

    pub fn park(&mut self, live: SavedPage<A>) {
        debug_assert_eq!(live.page.id, self.active);
        let index = self.active_index();
        self.entries[index] = live;
    }

    pub fn activate(&mut self, id: &str) -> Option<SavedPage<A>> {
        let index = self.index(id)?;
        self.active = id.into();
        self.generation += 1;
        Some(self.entries[index].clone())
    }

    pub fn views(&self, view: [f32; 3]) -> PageViews {
        PageViews {
            active: self.active.clone(),
            viewport: self.viewport,
            pages: self
                .entries
                .iter()
                .map(|state| {
                    (
                        state.page.id.clone(),
                        if state.page.id == self.active {
                            view
                        } else {
                            state.view
                        },
                    )
                })
                .collect(),
        }
    }

    pub fn restore_views(&mut self, views: PageViews) -> String {
        self.viewport = views
            .viewport
            .filter(|p| p.x.is_finite() && p.y.is_finite() && p.x > 0. && p.y > 0.);
        for state in &mut self.entries {
            if let Some(view) = views.pages.get(&state.page.id)
                && view.iter().all(|v| v.is_finite())
            {
                state.view = *view;
            }
        }
        if self.index(&views.active).is_some() {
            views.active
        } else {
            self.active.clone()
        }
    }

    pub fn with_live_page(&self, live: Page<A>) -> Vec<Page<A>> {
        debug_assert_eq!(live.id, self.active);
        let (before, rest) = self.entries.split_at(self.active_index());
        before
            .iter()
            .map(|s| s.page.clone())
            .chain(std::iter::once(live))
            .chain(rest[1..].iter().map(|s| s.page.clone()))
            .collect()
    }

    pub fn document(&self, id: String, pages: Vec<Page<A>>) -> Document<A> {
        Document {
            id,
            pages,
            colors: self.colors.clone(),
            components: self.components.clone(),
            component_sets: self.component_sets.clone(),
        }
    }

    /// Capture only affected pages, including an empty slot for each new page.
    pub fn checkpoint(&self, ids: &[String], live: impl FnOnce() -> SavedPage<A>) -> PageEdit<A> {
        let mut pages: BTreeMap<_, _> = ids.iter().cloned().map(|id| (id, None)).collect();
        let mut order = Vec::with_capacity(self.entries.len());
        for state in &self.entries {
            order.push(state.page.id.clone());
            if state.page.id != self.active
                && let Some(slot) = pages.get_mut(&state.page.id)
            {
                *slot = Some(state.clone());
            }
        }
        if let Some(slot) = pages.get_mut(&self.active) {
            *slot = Some(live());
        }
        PageEdit {
            colors: self.colors.clone(),
            components: self.components.clone(),
            component_sets: self.component_sets.clone(),
            pages,
            order,
            active: self.active.clone(),
        }
    }

    pub fn replay(&mut self, edit: &mut PageEdit<A>) {
        edit.swap(
            &mut self.entries,
            &mut self.colors,
            &mut self.components,
            &mut self.component_sets,
        );
        std::mem::swap(&mut self.active, &mut edit.active);
    }

    pub fn insert_after(&mut self, after: &str, page: Page<A>) -> Option<PageEdit<A>> {
        let index = self.index(after)?;
        if self.index(&page.id).is_some() {
            return None;
        }
        let before = self.checkpoint(std::slice::from_ref(&page.id), || self.current().clone());
        self.active = page.id.clone();
        self.entries.insert(index + 1, SavedPage::new(page));
        Some(before)
    }

    /// The active page must be parked before deleting it.
    pub fn remove(&mut self, id: &str) -> Option<PageEdit<A>> {
        if self.entries.len() <= 1 {
            return None;
        }
        let index = self.index(id)?;
        let mut before = self.checkpoint(&[], || self.current().clone());
        before
            .pages
            .insert(id.into(), Some(self.entries.remove(index)));
        if self.active == id {
            self.active = self.entries[index.min(self.entries.len() - 1)]
                .page
                .id
                .clone();
        }
        Some(before)
    }

    pub fn move_before(&mut self, id: &str, before: Option<&str>) -> Option<PageEdit<A>> {
        let index = self.index(id)?;
        let target = before
            .and_then(|id| self.index(id))
            .unwrap_or(self.entries.len());
        if target == index || target == index + 1 {
            return None;
        }
        let edit = self.checkpoint(&[], || self.current().clone());
        let entry = self.entries.remove(index);
        self.entries
            .insert(if target > index { target - 1 } else { target }, entry);
        Some(edit)
    }

    pub fn set_color(&mut self, id: String, value: Option<ColorStyle>) {
        if let Some(style) = value {
            self.colors.insert(id, style);
        } else {
            self.colors.remove(&id);
        }
        for page in self
            .entries
            .iter_mut()
            .map(|s| &mut s.page)
            .chain(self.components.values_mut().map(|d| &mut d.page))
        {
            styles::resolve_with_baselines(page, &self.colors);
        }
    }

    /// Prefer the next surviving neighbor, then the previous one, after deletion.
    pub fn active_after(&self, pages: &[Page<A>]) -> Option<String> {
        let index = self.active_index();
        self.entries[index..]
            .iter()
            .chain(self.entries[..index].iter().rev())
            .find(|old| pages.iter().any(|p| p.id == old.page.id))
            .map(|s| s.page.id.clone())
            .or_else(|| pages.first().map(|p| p.id.clone()))
    }

    /// Keep page-local selection, viewport and folding when applying a batch.
    pub fn replace_pages(&mut self, pages: Vec<Page<A>>, active: String) {
        let mut old: BTreeMap<_, _> = self
            .entries
            .drain(..)
            .map(|s| (s.page.id.clone(), s))
            .collect();
        self.entries = pages
            .into_iter()
            .map(|page| {
                if let Some(mut state) = old.remove(&page.id) {
                    state.page = page;
                    state
                } else {
                    SavedPage::new(page)
                }
            })
            .collect();
        self.active = active;
    }
}

impl<A: Clone + ImageAsset + PartialEq> Pages<A> {
    /// Only bound pages can contribute masters or receive instance updates.
    /// The caller can skip taking a live snapshot when it has no bindings.
    pub fn sync_components(&mut self, live: Option<Page<A>>) -> anyhow::Result<bool> {
        let mut pages = Vec::new();
        let mut targets = Vec::new();
        for state in &mut self.entries {
            let source = if state.page.id == self.active {
                live.as_ref()
            } else {
                (!state.page.hierarchy.components.is_empty()).then_some(&state.page)
            };
            if let Some(page) = source {
                pages.push(page.clone());
                targets.push(state);
            }
        }
        components::synchronize(&mut pages, &mut self.components)?;
        let mut changed = false;
        for (state, page) in targets.into_iter().zip(pages) {
            if page.id == self.active {
                changed = live.as_ref() != Some(&page);
            }
            state.page = page;
        }
        Ok(changed)
    }
}
