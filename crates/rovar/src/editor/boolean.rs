use super::*;
use crate::{i18n::t, scene::boolean::Operation, ui::theme::Color};
use uic::components::dropdown::{DropdownPlacement, dropdown};
#[cfg(test)]
mod tests;

impl Workspace {
    pub(super) fn can_boolean(&self) -> bool {
        !self.preview_read_only() && self.model.can_boolean()
    }

    pub(super) fn apply_boolean(
        &mut self,
        operation: Operation,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.can_boolean() {
            return;
        }
        self.suspend(window, cx);
        if let Some(id) = self.boolean_target() {
            if self.hierarchy.groups[&id].boolean == Some(operation) {
                return;
            }
            let before = self.snapshot_hierarchy();
            let group = self.hierarchy.groups.get_mut(&id).unwrap();
            if Operation::ALL
                .iter()
                .any(|op| group.name == crate::i18n::t(op.key()))
            {
                group.name = crate::i18n::t(operation.key()).to_owned();
            }
            group.boolean = Some(operation);
            self.history.borrow_mut().record(vec![before], None);
        } else {
            self.group_selection_with(Some(operation), cx);
        }
        self.sync_fields(cx);
        cx.notify();
    }

    pub(super) fn boolean_menu(
        &self,
        toolbar: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let selected = self
            .boolean_target()
            .and_then(|id| self.hierarchy.groups[&id].boolean);
        let menu = &self.toolbar.boolean_menus[usize::from(toolbar)];
        let selector = if toolbar {
            "boolean-toolbar-menu"
        } else {
            "boolean-menu"
        };
        dropdown(menu)
            .placement(if toolbar {
                DropdownPlacement::TopEnd
            } else {
                DropdownPlacement::BottomStart
            })
            .w(px(210.))
            .min_w(px(210.))
            .p(px(5.))
            .rounded(px(10.))
            .bg(Color::Input.color())
            .border_1()
            .border_color(BORDER.color())
            .shadow_lg()
            .text_size(px(12.))
            .text_color(TEXT.color())
            .trigger(
                div()
                    .id(selector)
                    .debug_selector(move || selector.into())
                    .h(px(32.))
                    .px(px(8.))
                    .rounded(px(6.))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .cursor_pointer()
                    .text_size(px(12.))
                    .text_color(TEXT.color())
                    .when(!toolbar, |el| {
                        el.w_full()
                            .min_w_0()
                            .border_1()
                            .border_color(BORDER.color())
                            .bg(Color::Input.color())
                    })
                    .hover(|s| s.bg(BORDER.color()))
                    .child(icon(GpuiIcons::LucideCombine, 16.).flex_shrink_0())
                    .child(
                        div()
                            .min_w_0()
                            .when(!toolbar, |el| el.flex_1())
                            .truncate()
                            .child(selected.map_or(t("boolean-operations"), |op| t(op.key()))),
                    )
                    .child(icon(GpuiIcons::LucideChevronDown, 12.).flex_shrink_0()),
            )
            .menu(
                div()
                    .debug_selector(|| "boolean-options".into())
                    .flex()
                    .flex_col()
                    .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
                    .on_scroll_wheel(|_, _, cx| cx.stop_propagation())
                    .children(Operation::ALL.into_iter().map(|operation| {
                        let current = selected == Some(operation);
                        div()
                            .id(operation.key())
                            .debug_selector(move || format!("{}-option", operation.key()))
                            .h(px(28.))
                            .px(px(8.))
                            .rounded(px(5.))
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .cursor_pointer()
                            .when(current, |el| {
                                el.bg(Color::Selected.color()).text_color(ACCENT.color())
                            })
                            .hover(|s| s.bg(Color::Hover.color()))
                            .child(div().w(px(14.)).when(current, |el| {
                                el.child(
                                    icon(GpuiIcons::LucideCheck, 13.)
                                        .debug_selector(|| "boolean-current-option".into()),
                                )
                            }))
                            .child(crate::i18n::t(operation.key()))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.apply_boolean(operation, window, cx)
                            }))
                    })),
            )
    }
}
