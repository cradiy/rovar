use super::*;
use crate::i18n::t;
use crate::ui::theme::Color;
use std::collections::BTreeSet;
mod measurement;
mod snapping;
mod spacing;
pub(super) use snapping::Snapping;
pub(super) use spacing::State as Spacing;

use rovar_core::arrangement::Arrangement;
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
    pub(super) fn layout_selection(&self) -> Arrangement {
        let ids = self.selection_ids();
        let board = if ids.len() == 1 {
            ids.first().and_then(|id| self.alignment_board(*id))
        } else {
            None
        };
        let items = ids
            .into_iter()
            .filter_map(|id| self.world_bounds(id).map(|r| (id, r)))
            .collect();
        Arrangement::new(items, board)
    }

    fn alignment_board(&self, id: usize) -> Option<Rect> {
        let board = self
            .hierarchy
            .groups
            .get(&id)
            .and_then(|g| g.board)
            .or_else(|| self.object_rect(id).and_then(|(p, _)| p))?;
        self.boards.iter().find(|b| b.id == board).map(|b| b.rect)
    }
    // Move each selected root as a unit. Frames already carry their children.
    fn translate_root(&mut self, id: usize, delta: Point<f32>) {
        if self.hierarchy.groups.contains_key(&id)
            && self.hierarchy.layouts.contains_key(&id)
            && let Some((parent, mut rect)) = self.object_rect(id)
        {
            rect.x += delta.x;
            rect.y += delta.y;
            self.set_object_rect(id, parent, rect);
            return;
        }
        let all = self.descendants(&BTreeSet::from([id]));
        let objects: Vec<_> = all
            .iter()
            .filter(|id| !self.hierarchy.groups.contains_key(id))
            .filter(|id| {
                !self
                    .ancestors(**id)
                    .iter()
                    .any(|p| all.contains(p) && self.boards.iter().any(|b| b.id == *p))
            })
            .filter_map(|id| {
                self.object_rect(*id)
                    .map(|(parent, rect)| (*id, parent, rect))
            })
            .collect();
        for (id, parent, mut rect) in objects {
            rect.x += delta.x;
            rect.y += delta.y;
            self.set_object_rect(id, parent, rect);
        }
    }
    pub(super) fn arrange_selection(&mut self, action: LayoutAction, cx: &mut Context<Self>) {
        let selection = self.layout_selection();
        if !selection.supports(action) {
            return;
        }
        self.seal_text_edits(cx);
        let before = self.before_geometry();
        selection.apply(action, |id, delta| {
            self.translate_root(id, crate::scene::bezier::ui(delta))
        });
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
