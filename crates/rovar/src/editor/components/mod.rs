use super::*;
use crate::document::{Document, Page};
use crate::scene::components::{self as model, Binding, Definition};
use crate::ui::theme::Color;
use rovar_core::editor::Placement;
use std::collections::BTreeSet;

#[cfg(test)]
mod tests;
mod variants;

#[derive(Clone)]
pub(super) struct ComponentDrag {
    pub owner: gpui::EntityId,
    pub id: String,
    pub name: String,
    pub preview: Option<std::sync::Arc<crate::asset::ManagedImage>>,
}
impl Render for ComponentDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .w(px(112.))
            .p(px(7.))
            .rounded(px(10.))
            .bg(Color::Surface.color())
            .border_1()
            .border_color(ACCENT.color())
            .shadow_lg()
            .when_some(self.preview.clone(), |el, preview| {
                el.child(
                    preview
                        .element()
                        .w_full()
                        .h(px(76.))
                        .object_fit(gpui::ObjectFit::Contain),
                )
            })
            .child(
                div()
                    .text_size(px(11.))
                    .text_color(TEXT.color())
                    .truncate()
                    .child(self.name.clone()),
            )
    }
}

#[derive(Default)]
pub(super) struct State {
    pub rename: Option<variants::Rename>,
    pub revision: Option<u64>,
    pub previews: std::collections::BTreeMap<
        String,
        (Vec<u8>, Option<std::sync::Arc<crate::asset::ManagedImage>>),
    >,
}

impl Workspace {
    pub(super) fn sync_components(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let revision = self.history.borrow().revision();
        if self.components.revision == Some(revision) || self.gesture.is_some() {
            return;
        }
        self.components.revision = Some(revision);
        if self.pages.components.is_empty() {
            return;
        }
        let live = (!self.hierarchy.components.is_empty()).then(|| self.snapshot_page(cx));
        match self.pages.sync_components(live) {
            Ok(true) => self.apply_component_page(self.pages.current().page.clone(), window, cx),
            Ok(false) => {}
            Err(error) => {
                self.assets.error = Some(error.to_string());
                return;
            }
        }
        self.refresh_component_previews(cx);
    }
    fn refresh_component_previews(&mut self, cx: &mut Context<Self>) {
        self.components
            .previews
            .retain(|id, _| self.model.pages.components.contains_key(id));
        for (id, definition) in &self.model.pages.components {
            let signature = serde_json::to_vec(&definition.page).unwrap();
            if self
                .components
                .previews
                .get(id)
                .is_some_and(|(old, _)| old == &signature)
            {
                continue;
            }
            let previous = self
                .components
                .previews
                .get(id)
                .and_then(|(_, p)| p.clone());
            self.components
                .previews
                .insert(id.clone(), (signature.clone(), previous));
            let id = id.clone();
            let json = signature.clone();
            let sources = definition.page.sources();
            let text_system = cx.text_system().clone();
            cx.spawn(async move |this, cx| {
                let result = cx
                    .background_executor()
                    .spawn(async move {
                        crate::render::raster::prepare().await?;
                        let page: Page = serde_json::from_slice(&json)?;
                        let png = crate::document::render_preview(&page, &sources, &text_system)?;
                        let mut pixels = image::load_from_memory(&png)?.into_rgba8();
                        for pixel in pixels.pixels_mut() {
                            pixel.0.swap(0, 2);
                        }
                        anyhow::Ok(crate::asset::ManagedImage::new(std::sync::Arc::new(
                            gpui::RenderImage::new(vec![image::Frame::new(pixels)]),
                        )))
                    })
                    .await;
                let _ = this.update(cx, |this, cx| {
                    if let Some((current, preview)) = this.components.previews.get_mut(&id)
                        && *current == signature
                    {
                        *preview = result.ok();
                        cx.notify();
                    }
                });
            })
            .detach();
        }
    }
    pub(super) fn apply_component_page(
        &mut self,
        page: Page,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.apply_page(page, true, window, cx);
        self.reflow_layout(cx);
        let selected = self
            .selection_ids()
            .into_iter()
            .filter(|id| self.layer_info(*id).is_some())
            .collect();
        self.set_selection(selected, cx);
        self.sync_fields(cx);
        self.scene.update(cx, |_, cx| cx.notify());
    }
    pub(super) fn can_create_component(&self) -> bool {
        self.gesture.is_none() && self.model.can_create_component()
    }
    pub(super) fn create_component(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_create_component() {
            return;
        }
        self.suspend(window, cx);
        let previous = (self.selected, self.selected_shape);
        let ids = self.selection_ids();
        let name = if ids.len() > 1 {
            crate::i18n::message("group-name", &[("id", self.next_id.to_string())])
        } else {
            self.layer_name(*ids.first().unwrap(), cx)
        };
        if let Err(error) = self.model.create_component(self.snapshot_page(cx), name) {
            self.assets.error = Some(error.to_string());
            return;
        }
        self.sync_selection(previous, cx);
        self.assets.scope = assets::Scope::Document;
        self.sidebar.resources = true;
        self.sidebar.collapsed = false;
        self.components.revision = None;
        cx.notify();
    }
    pub(super) fn insert_document_component(
        &mut self,
        id: &str,
        master: bool,
        offset: Option<Point<f32>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.suspend(window, cx);
        self.sync_components(window, cx);
        let Some(definition) = self.pages.components.get(id) else {
            return;
        };
        let size = model::bounds(&definition.page, definition.root).unwrap();
        let offset = offset.unwrap_or_else(|| {
            let bounds = self.bounds.get();
            let (left, right) = self.canvas_insets();
            let center = self.view.world(point(
                (left + f32::from(bounds.size.width) - right) / 2.,
                f32::from(bounds.size.height) / 2.,
            ));
            point(center.x - size.width / 2., center.y - size.height / 2.)
        });
        let placement = if master {
            Placement::Main(id)
        } else {
            Placement::Instance(id)
        };
        self.place_component(placement, offset, window, cx);
    }
    fn place_component(
        &mut self,
        placement: Placement<'_, std::sync::Arc<crate::asset::FileAsset>>,
        offset: Point<f32>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let live = self.snapshot_page(cx);
        let mut host = crate::editor::history::TextHost {
            history: self.history.clone(),
            window,
            cx,
        };
        match self.model.place_component(
            placement,
            crate::scene::bezier::local(offset),
            live,
            &mut host,
        ) {
            Ok(root) => {
                self.select(Some(root), cx);
                self.focus.focus(window, cx);
            }
            Err(error) => self.assets.error = Some(error.to_string()),
        }
        self.components.revision = None;
        cx.notify();
    }
    pub(super) fn import_library_component(
        &mut self,
        source: String,
        name: String,
        document: Document,
        offset: Point<f32>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(id) = self.pages.library_component(&source).map(str::to_owned) {
            self.insert_document_component(&id, false, Some(offset), window, cx);
            return;
        }
        self.suspend(window, cx);
        match Definition::from_library(source, name, document.first_page().clone()) {
            Ok(definition) => {
                self.place_component(Placement::Library(&definition), offset, window, cx)
            }
            Err(error) => self.assets.error = Some(error.to_string()),
        }
        cx.notify();
    }
    pub(super) fn edit_document_component(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some((page, root)) = self.model.component_master(id) {
            self.switch_page(&page, window, cx);
            self.set_selection(BTreeSet::from([root]), cx);
            self.sidebar.resources = false;
            cx.notify();
        } else {
            self.insert_document_component(id, true, None, window, cx);
            self.sidebar.resources = false;
        }
    }
    pub(super) fn detach_component(&mut self, root: usize, cx: &mut Context<Self>) {
        if self.model.detach_component(root) {
            self.components.revision = None;
            cx.notify();
        }
    }
    pub(super) fn reset_component(
        &mut self,
        root: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self
            .hierarchy
            .components
            .get(&root)
            .is_some_and(|l| !l.master)
            || self
                .descendants(&BTreeSet::from([root]))
                .iter()
                .any(|id| !self.layer_editable(*id))
        {
            return;
        }
        let before = self.page_edit(std::slice::from_ref(&self.pages.active), cx);
        let mut page = self.snapshot_page(cx);
        let mut definitions = self.pages.components.clone();
        if model::reset_instance(&mut page, root, &mut definitions).is_ok() {
            self.pages.components = definitions;
            self.apply_component_page(page, window, cx);
            self.components.revision = None;
            self.sync_components(window, cx);
            self.record_page_edit(before);
            cx.notify();
        }
    }
}
