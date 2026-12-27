use super::*;
use crate::i18n::t;
use model::variants::ComponentSet;

#[cfg(test)]
mod tests;
mod view;

pub(in crate::editor) struct Rename {
    page: String,
    component: String,
    set: String,
    set_name: bool,
    input: Entity<TextInput>,
    error: bool,
    _subscriptions: Vec<Subscription>,
}

impl Workspace {
    pub(in crate::editor) fn component_display_name(&self, id: &str) -> String {
        self.pages.component_name(id).unwrap_or_default()
    }

    fn selected_component(&self) -> Option<(usize, Binding)> {
        self.model
            .selected_component()
            .map(|(id, binding)| (id, binding.clone()))
    }

    fn variant_set(&self, component: &str) -> Option<(&String, &ComponentSet)> {
        self.pages.variant_set(component)
    }

    fn selected_masters(&self) -> Option<Vec<String>> {
        if self.preview.is_some() || self.gesture.is_some() {
            return None;
        }
        self.model.selected_masters()
    }

    fn combine_variants(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_masters().is_none() {
            return;
        }
        self.suspend(window, cx);
        self.sync_components(window, cx);
        self.model.combine_variants();
        cx.notify();
    }

    fn add_variant(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((root, binding)) = self.selected_component() else {
            return;
        };
        if !binding.master || !self.layer_editable(root) || self.preview.is_some() {
            return;
        }
        self.suspend(window, cx);
        self.sync_components(window, cx);
        let rect = self.world_rect(root).unwrap();
        self.place_component(
            Placement::Variant(&binding.component),
            point(rect.x + rect.width + 40., rect.y),
            window,
            cx,
        );
        self.sidebar.resources = false;
        cx.notify();
    }

    fn switch_variant(
        &mut self,
        root: usize,
        page_id: &str,
        target: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.pages.active != page_id || !self.layer_editable(root) || self.preview.is_some() {
            return;
        }
        let Some(binding) = self.hierarchy.components.get(&root) else {
            return;
        };
        if binding.component == target
            || self
                .variant_set(&binding.component)
                .is_none_or(|(_, set)| !set.variants.contains_key(target))
        {
            return;
        }
        if binding.master {
            self.edit_document_component(target, window, cx);
            return;
        }
        self.suspend(window, cx);
        self.sync_components(window, cx);
        let before = self.page_edit(std::slice::from_ref(&self.pages.active), cx);
        let mut page = self.snapshot_page(cx);
        if let Err(error) = model::variants::switch(
            &mut page,
            root,
            target,
            &self.pages.components,
            &self.pages.component_sets,
        ) {
            self.assets.error = Some(error.to_string());
            return;
        }
        self.apply_component_page(page, window, cx);
        self.record_page_edit(before);
        self.components.revision = None;
        self.auto_layout.revision = None;
        self.reflow_layout(cx);
        cx.notify();
    }

    fn begin_variant_rename(
        &mut self,
        set_name: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((root, binding)) = self.selected_component() else {
            return;
        };
        if !binding.master || !self.layer_editable(root) || self.preview.is_some() {
            return;
        }
        let Some((id, set)) = self.variant_set(&binding.component) else {
            return;
        };
        let id = id.clone();
        let name = if set_name {
            &set.name
        } else {
            &set.variants[&binding.component]
        }
        .clone();
        self.suspend(window, cx);
        let input = cx.new(|cx| {
            let mut input = TextInput::new(cx);
            input.set_value(name, cx);
            input
        });
        let submit = cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| {
            if matches!(event, InputEvent::Submit(_)) {
                this.finish_variant_rename(true, window, cx);
            }
        });
        let blur = cx.on_blur(&input.focus_handle(cx), window, |this, window, cx| {
            this.finish_variant_rename(true, window, cx);
        });
        input.focus_handle(cx).focus(window, cx);
        self.components.rename = Some(Rename {
            page: self.pages.active.clone(),
            component: binding.component,
            set: id,
            set_name,
            input,
            error: false,
            _subscriptions: vec![submit, blur],
        });
        cx.notify();
    }

    pub(in crate::editor) fn finish_variant_rename(
        &mut self,
        commit: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(rename) = self.components.rename.take() else {
            return;
        };
        let focused = rename.input.focus_handle(cx).is_focused(window);
        let valid_target = rename.page == self.pages.active
            && self.selected_component().is_some_and(|(root, b)| {
                b.master && b.component == rename.component && self.layer_editable(root)
            });
        if commit && valid_target {
            let name = rename.input.read(cx).value().trim().to_owned();
            if self.pages.component_sets.contains_key(&rename.set)
                && !self
                    .model
                    .rename_variant(&rename.component, rename.set_name, &name)
            {
                if focused {
                    self.components.rename = Some(Rename {
                        error: true,
                        ..rename
                    });
                }
                cx.notify();
                return;
            }
        }
        if focused {
            self.focus.focus(window, cx);
        }
        cx.notify();
    }
}
