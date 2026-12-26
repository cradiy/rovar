use super::*;
use crate::editor::inspector::{icon_button, inspector_section};
use crate::i18n::t;
use crate::scene::bezier;
pub(in crate::editor) use rovar_core::drawing::nodes::NodeAction;
use rovar_core::drawing::nodes::{EditablePath, segment_at};

#[cfg(test)]
mod tests;

impl Workspace {
    pub(in crate::editor) fn active_node(&self) -> Option<(usize, usize)> {
        let (id, index) = self.selected_node?;
        let shape = self.selected_shape()?;
        (shape.id == id
            && self.vector_edit == Some(id)
            && index < shape.editable_nodes().len()
            && self.multi_selection.is_empty()
            && self.layer_editable(id))
        .then_some((id, index))
    }
    fn editable_path(&self, shape: &Shape) -> EditablePath {
        let selected = self
            .selected_node
            .filter(|(id, _)| *id == shape.id)
            .map(|(_, i)| i);
        EditablePath::new(shape, selected)
    }
    fn can_edit_path(&self, shape: &Shape) -> bool {
        self.vector_edit == Some(shape.id)
            && self.layer_editable(shape.id)
            && self.gesture.is_none()
            && self.tools.drawing.is_none()
            && self.multi_selection.is_empty()
    }
    pub(in crate::editor) fn selected_editable_path(&self) -> Option<EditablePath> {
        self.selected_shape()
            .filter(|s| self.can_edit_path(s))
            .map(|s| self.editable_path(s))
    }
    fn commit_nodes(&mut self, path: EditablePath, cx: &mut Context<Self>) {
        self.vector_hover = None;
        let Some(index) = self
            .shapes
            .iter()
            .position(|s| Some(s.id) == self.selected_shape)
        else {
            return;
        };
        let before = self.shapes[index].clone();
        if !path.apply(&mut self.shapes[index]) {
            return;
        }
        let node_before = self.selected_node;
        self.selected_node = path.selected().map(|i| (before.id, i));
        if self.shapes[index] != before {
            self.seal_text_edits(cx);
            let mut changes: Vec<_> = self
                .remove_unsupported_background_blur(before.id)
                .into_iter()
                .collect();
            changes.extend([
                Change::NodeSelection { value: node_before },
                Change::Shape {
                    id: before.id,
                    index,
                    value: Some(Box::new(before)),
                },
            ]);
            self.history.borrow_mut().record(changes, None);
        }
        if !path.closed() {
            self.inspector.stroke_editing = true;
        }
        self.sync_fields(cx);
        cx.notify();
    }
    pub(in crate::editor) fn run_node_action(
        &mut self,
        action: NodeAction,
        cx: &mut Context<Self>,
    ) {
        let Some(mut path) = self.selected_editable_path() else {
            return;
        };
        if path.perform(action) {
            self.commit_nodes(path, cx);
        }
    }
    pub(in crate::editor) fn insert_bezier_at(
        &mut self,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let Some(shape) = self
            .selected_shape()
            .filter(|s| self.vector_edit == Some(s.id) && self.layer_editable(s.id))
        else {
            return;
        };
        let p = bezier::local(self.board_point(shape.board, position));
        if let Some((segment, t)) = segment_at(shape, p, self.view.zoom, false) {
            self.insert_bezier_segment(shape.id, segment, t, cx);
        }
    }
    pub(super) fn insert_bezier_segment(
        &mut self,
        id: usize,
        segment: usize,
        t: f32,
        cx: &mut Context<Self>,
    ) {
        let Some(shape) = self
            .selected_shape()
            .filter(|s| s.id == id && self.vector_edit == Some(id) && self.layer_editable(id))
        else {
            return;
        };
        let mut path = self.editable_path(shape);
        if path.split(segment, t) {
            self.commit_nodes(path, cx);
        }
    }
    pub(in crate::editor) fn nudge_node(&mut self, delta: Point<f32>, cx: &mut Context<Self>) {
        let Some(shape) = self.selected_shape().filter(|s| {
            self.vector_edit == Some(s.id)
                && self.multi_selection.is_empty()
                && self.layer_editable(s.id)
        }) else {
            return;
        };
        let mut path = self.editable_path(shape);
        if path.selected().is_some() {
            path.nudge(bezier::local(delta), shape.layer.rotation);
            self.commit_nodes(path, cx);
        }
    }
    pub(in crate::editor) fn node_controls(
        &self,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let shape = self.selected_shape().unwrap();
        let path = self.editable_path(shape);
        let editable = self.can_edit_path(shape);
        let smooth = path.smooth();
        let closed = path.closed();
        inspector_section(t("path-nodes")).child(
            div().flex().gap(px(5.)).children(
                [
                    (
                        NodeAction::Insert,
                        "node-insert",
                        t("insert-node"),
                        GpuiIcons::LucidePlus,
                        false,
                    ),
                    (
                        NodeAction::Delete,
                        "node-delete",
                        t("delete-node-hint"),
                        GpuiIcons::LucideTrash2,
                        false,
                    ),
                    (
                        NodeAction::Corner,
                        "node-corner",
                        t("corner-node-hint"),
                        GpuiIcons::LucideDiamond,
                        path.selected().is_some() && !smooth,
                    ),
                    (
                        NodeAction::Smooth,
                        "node-smooth",
                        t("smooth-node"),
                        GpuiIcons::LucideCircle,
                        smooth,
                    ),
                    (
                        NodeAction::ToggleClosed,
                        "path-closed",
                        if closed {
                            t("open-path")
                        } else {
                            t("close-path")
                        },
                        if closed {
                            GpuiIcons::LucideLink
                        } else {
                            GpuiIcons::LucideUnlink
                        },
                        closed,
                    ),
                ]
                .into_iter()
                .map(|(action, id, label, glyph, active)| {
                    let enabled = editable && path.enabled(action);
                    icon_button(id, label, glyph, active)
                        .opacity(if enabled { 1. } else { 0.35 })
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.run_node_action(action, cx);
                            this.focus.focus(window, cx);
                        }))
                }),
            ),
        )
    }
}
