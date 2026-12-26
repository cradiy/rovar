use super::*;
use rovar_core::editor::GroupKind;
use std::collections::BTreeSet;
mod controls;

#[derive(Default)]
pub(super) struct LayerDrag {
    pub ids: Vec<usize>,
    pub target: Option<(usize, bool)>, // true means above in the layer list
    pub moved: bool,
}

impl Workspace {
    // Place the group's hit area below its children, at the group's own layer depth.
    pub(super) fn group_element(
        &self,
        id: usize,
        rect: Rect,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        if !self.layer_editable(id) {
            return None;
        }
        let position = self.view.screen(point(rect.x, rect.y));
        Some(
            div()
                .id(("canvas-group", id))
                .debug_selector(move || format!("canvas-group-{id}"))
                .absolute()
                .left(px(position.x))
                .top(px(position.y))
                .w(px(rect.width * self.view.zoom))
                .h(px(rect.height * self.view.zoom))
                .cursor(gpui::CursorStyle::OpenHand)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                        if this.space_down {
                            this.begin(
                                GestureKind::Pan {
                                    original: this.view.pan,
                                },
                                event.position,
                                event.button,
                                window,
                                cx,
                            );
                            return;
                        }
                        if this.selection_pointer(id, event, window, cx) {
                            return;
                        }
                        this.set_selection(BTreeSet::from([id]), cx);
                        this.batch_before = this.before_geometry();
                        this.begin(
                            GestureKind::SelectionMove,
                            event.position,
                            event.button,
                            window,
                            cx,
                        );
                    }),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                        this.open_context_menu(Some(id), false, event.position, window, cx);
                        cx.stop_propagation();
                    }),
                )
                .into_any_element(),
        )
    }

    pub(super) fn group_selection(&mut self, cx: &mut Context<Self>) {
        let name = crate::i18n::message("group-name", &[("id", self.next_id.to_string())]);
        self.create_group(name, GroupKind::Group, cx);
    }

    pub(super) fn create_group(&mut self, name: String, kind: GroupKind, cx: &mut Context<Self>) {
        self.seal_text_edits(cx);
        let previous = (self.selected, self.selected_shape);
        if self.model.group_selection(name, kind).is_some() {
            self.sync_selection(previous, cx);
        }
    }

    pub(super) fn ungroup_selection(&mut self, cx: &mut Context<Self>) {
        self.seal_text_edits(cx);
        let previous = (self.selected, self.selected_shape);
        let removed = self.model.ungroup_selection();
        if !removed.is_empty() {
            let mut paths = self.shape_paths.borrow_mut();
            for id in removed {
                paths.remove(&id);
            }
            drop(paths);
            self.sync_selection(previous, cx);
        }
    }

    pub(super) fn shift_layers(&mut self, forward: bool, edge: bool, cx: &mut Context<Self>) {
        self.seal_text_edits(cx);
        if self.model.shift_layers(forward, edge) {
            cx.notify();
        }
    }

    pub(super) fn layer_name(&self, id: usize, cx: &gpui::App) -> String {
        if let Some(name) = self.hierarchy.names.get(&id) {
            return name.clone();
        }
        if let Some(g) = self.hierarchy.groups.get(&id) {
            return g.name.clone();
        }
        if let Some(b) = self.boards.iter().find(|b| b.id == id) {
            return b.name.clone();
        }
        if let Some(s) = self.shapes.iter().find(|s| s.id == id) {
            return s.name.clone();
        }
        self.texts
            .iter()
            .find(|t| t.id == id)
            .map(|t| {
                t.editor
                    .read(cx)
                    .content
                    .chars()
                    .take(64)
                    .map(|c| if c.is_whitespace() { ' ' } else { c })
                    .collect::<String>()
            })
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| crate::i18n::message("text-name", &[("id", id.to_string())]))
    }
}

#[cfg(test)]
mod tests;
