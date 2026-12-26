use super::*;
use crate::i18n::t;
use crate::ui::theme::Color;

pub(super) use rovar_core::geometry::set_dimension;
impl Workspace {
    pub(super) fn can_flip(&self) -> bool {
        let ids = self.operation_ids();
        !ids.is_empty()
            && ids.iter().all(|id| {
                self.shapes
                    .iter()
                    .any(|s| s.id == *id && !s.kind.is_asset())
            })
    }
    pub(super) fn flip_selection(&mut self, horizontal: bool, cx: &mut Context<Self>) {
        if !self.can_flip() {
            return;
        }
        self.seal_text_edits(cx);
        let ids = self.operation_ids();
        let Some(bounds) = ids
            .iter()
            .filter_map(|id| self.world_bounds(*id))
            .reduce(layout::union)
        else {
            return;
        };
        let before = self.before_geometry();
        let positions: Vec<_> = ids
            .iter()
            .filter_map(|id| self.world_rect(*id).map(|r| (*id, r)))
            .collect();
        for (id, rect) in positions {
            let board = self.shapes.iter().find(|s| s.id == id).unwrap().board;
            let origin = self.parent_origin(board);
            let shape = self.shapes.iter_mut().find(|s| s.id == id).unwrap();
            shape.flip(
                rect,
                bounds,
                crate::scene::bezier::local(origin),
                horizontal,
            );
        }
        if self.batch_changed(&before, cx) {
            self.history.borrow_mut().record(before, None);
        }
        self.sync_fields(cx);
        cx.notify();
    }
    fn aspect_target(&self) -> Option<usize> {
        let ids = self.selection_ids();
        if ids.len() != 1 {
            return None;
        }
        let id = *ids.first()?;
        let (_, r) = self.object_rect(id)?;
        (r.width > 0.
            && r.height > 0.
            && !self.shapes.iter().any(|s| s.id == id && s.kind.is_line()))
        .then_some(id)
    }
    pub(super) fn aspect_button(&self, cx: &mut Context<Self>) -> Div {
        let Some(id) = self.aspect_target() else {
            return div();
        };
        let locked = self.layer_info(id).unwrap().0.aspect_locked;
        div().flex().items_center().child(
            div()
                .id("aspect-lock")
                .debug_selector(|| "aspect-lock".into())
                .w(px(26.))
                .h(px(30.))
                .flex_shrink_0()
                .rounded(px(5.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .when(locked, |el| el.bg(Color::Accent.color().opacity(0.1569)))
                .hover(|s| s.bg(Color::Accent.color().opacity(0.2000)))
                .tooltip(move |_, cx| {
                    cx.new(|_| {
                        toolbar::ToolTip(
                            if locked {
                                t("unlock-aspect")
                            } else {
                                t("lock-aspect")
                            }
                            .into(),
                        )
                    })
                    .into()
                })
                .child(icon(
                    if locked {
                        GpuiIcons::LucideLink
                    } else {
                        GpuiIcons::LucideUnlink
                    },
                    15.,
                ))
                .on_click(cx.listener(move |this, _, window, cx| {
                    if !this.layer_editable(id) {
                        return;
                    }
                    this.seal_text_edits(cx);
                    if let Some(layer) = this.layer_state_mut(id) {
                        let before = *layer;
                        layer.aspect_locked = !layer.aspect_locked;
                        this.history
                            .borrow_mut()
                            .record(vec![Change::Layer { id, value: before }], None);
                    }
                    this.focus.focus(window, cx);
                    cx.notify();
                })),
        )
    }
}
#[cfg(test)]
mod tests;
