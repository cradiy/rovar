use super::*;
use crate::i18n::t;
use crate::ui::theme::Color;
use std::collections::BTreeSet;
mod measurement;
mod snapping;
mod spacing;
pub(super) use snapping::Snapping;
pub(super) use spacing::State as Spacing;

pub(super) use rovar_core::arrangement::LayoutAction;
pub(super) use rovar_core::geometry::union;

pub(super) fn action_details(action: LayoutAction) -> (&'static str, &'static str, GpuiIcons) {
    match action {
        LayoutAction::Left => (
            "align-left",
            t("align-left"),
            GpuiIcons::LucideAlignStartVertical,
        ),
        LayoutAction::CenterX => (
            "align-center-x",
            t("align-center-x"),
            GpuiIcons::LucideAlignCenterVertical,
        ),
        LayoutAction::Right => (
            "align-right",
            t("align-right"),
            GpuiIcons::LucideAlignEndVertical,
        ),
        LayoutAction::Top => (
            "align-top",
            t("align-top"),
            GpuiIcons::LucideAlignStartHorizontal,
        ),
        LayoutAction::CenterY => (
            "align-center-y",
            t("align-center-y"),
            GpuiIcons::LucideAlignCenterHorizontal,
        ),
        LayoutAction::Bottom => (
            "align-bottom",
            t("align-bottom"),
            GpuiIcons::LucideAlignEndHorizontal,
        ),
        LayoutAction::DistributeX => ("distribute-x", t("distribute-x"), GpuiIcons::LucideColumns3),
        LayoutAction::DistributeY => ("distribute-y", t("distribute-y"), GpuiIcons::LucideRows3),
    }
}

impl Workspace {
    pub(super) fn arrange_selection(&mut self, action: LayoutAction, cx: &mut Context<Self>) {
        let selection = self.layout_selection();
        if !selection.supports(action) {
            return;
        }
        self.seal_text_edits(cx);
        let before = self.before_geometry();
        selection.apply(action, |id, delta| self.translate_root(id, delta));
        // Explicit alignment preserves parentage; only pointer drops reparent.
        if self.batch_changed(&before, cx) {
            self.history.borrow_mut().record(before, None);
        }
        self.sync_fields(cx);
        cx.notify();
    }
    pub(super) fn alignment_controls(&self, cx: &mut Context<Self>) -> Div {
        let mut row = div().flex().items_center().gap(px(2.)).flex_shrink_0();
        let selection = self.layout_selection();
        for action in LayoutAction::ALL {
            let (id, label, glyph) = action_details(action);
            let enabled = selection.supports(action);
            row = row.child(
                div()
                    .id(id)
                    .debug_selector(move || id.into())
                    .flex_1()
                    .min_w_0()
                    .h(px(28.))
                    .rounded(px(5.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .opacity(if enabled { 1. } else { 0.28 })
                    .when(enabled, |el| {
                        el.cursor_pointer()
                            .hover(|s| s.bg(Color::Accent.color().opacity(0.1333)))
                    })
                    .tooltip(move |_, cx| cx.new(|_| toolbar::ToolTip(label.into())).into())
                    .child(icon(glyph, 15.))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.focus.focus(window, cx);
                        this.arrange_selection(action, cx);
                    })),
            );
        }
        row
    }
}
#[cfg(test)]
pub(super) mod tests;
