use super::*;
use crate::{i18n::t, scene::mask};
use std::collections::BTreeSet;
mod paint;
#[cfg(test)]
mod tests;

impl Workspace {
    pub(super) fn mask_hit(&self, id: usize, world: Point<f32>) -> bool {
        self.model.mask_hit(id, crate::scene::bezier::local(world))
    }

    pub(super) fn can_mask(&self) -> bool {
        !self.preview_read_only() && self.model.can_mask()
    }

    pub(super) fn create_mask(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_mask() {
            return;
        }
        let source = self.mask_candidate().unwrap();
        self.suspend(window, cx);
        self.group_selection(cx);
        let id = *self.selection_ids().first().unwrap();
        let group = self.hierarchy.groups.get_mut(&id).unwrap();
        group.mask = Some(source);
        group.name = t("mask-group").into();
        self.sync_fields(cx);
        cx.notify();
    }

    pub(super) fn release_mask(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self
            .selected_mask()
            .filter(|id| !self.preview_read_only() && self.layer_editable(*id))
        {
            self.suspend(window, cx);
            self.set_selection(BTreeSet::from([id]), cx);
            self.ungroup_selection(cx);
        }
    }

    pub(super) fn mask_controls(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let release = self.selected_mask().is_some();
        if self.preview_read_only() || (!release && !self.can_mask()) {
            return None;
        }
        Some(
            inspector::composition::action(
                "mask-action",
                t(if release { "mask-release" } else { "mask-use" }),
                if release {
                    GpuiIcons::LucideUngroup
                } else {
                    GpuiIcons::LucideScan
                },
            )
            .flex_1()
            .on_click(cx.listener(move |this, _, window, cx| {
                if release {
                    this.release_mask(window, cx);
                } else {
                    this.create_mask(window, cx);
                }
            }))
            .into_any_element(),
        )
    }

    pub(super) fn mask_element(
        &self,
        id: usize,
        element: gpui::AnyElement,
        outline: Rc<mask::Outline>,
    ) -> gpui::AnyElement {
        let mut view = self.view;
        let offset = self.playback_scroll_offset(mask::source(&self.hierarchy, id).unwrap_or(id));
        view.pan -= crate::scene::bezier::local(offset) * view.zoom;
        paint::Masked {
            id,
            child: element,
            outline,
            view,
        }
        .into_any_element()
    }
}
