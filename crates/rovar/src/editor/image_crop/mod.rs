use super::*;
use crate::scene::image_fill::{ImageFill, Placement};
#[cfg(test)]
mod tests;
mod view;

use rovar_core::image_fill::crop::{self, Target};
type Asset = std::sync::Arc<crate::asset::FileAsset>;
pub(super) type State = crop::Crop<Asset>;

impl Workspace {
    fn crop_source(&self, id: usize) -> Option<(ImageFill, Target<Asset>)> {
        if self.action_property_target() == Some(id) {
            let (source, trigger, property) = self.inspector_action()?;
            let paint = self.action_paint().filter(|p| p.mode == FillMode::Image)?;
            return Some((
                paint.image.clone(),
                Target::Action {
                    generation: self.pages.generation,
                    source,
                    trigger,
                    property: Box::new(property.clone()),
                },
            ));
        }
        let layer = self.paint_layer_index(false);
        if self.selected_shape.or(self.selected) == Some(id) && layer > 0 {
            return self
                .current_image_fill()
                .map(|f| (f.clone(), Target::Fill(layer)));
        }
        crop::primary(id, &self.shapes, &self.boards)
    }

    pub(super) fn start_image_crop(
        &mut self,
        id: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.preview_read_only() || self.gesture.is_some() {
            return false;
        }
        let Some((image, target)) = self.crop_source(id) else {
            return false;
        };
        let owner = match &target {
            Target::Action { source, .. } => *source,
            _ => id,
        };
        if !self.layer_editable(owner) {
            return false;
        }
        let Some(frame) = self.world_rect(id) else {
            return false;
        };
        let Some(crop) = State::new(id, target, frame, self.object_rotation(id), image) else {
            return false;
        };
        self.finish_bezier(cx);
        self.exit_vector_edit(cx);
        if matches!(crop.target, Target::Action { .. }) {
            self.seal_text_edits(cx);
        } else if self.shapes.iter().any(|s| s.id == id) {
            self.select_shape(id, cx);
        } else {
            self.select(Some(id), cx);
        }
        self.tools.drawing = None;
        self.tools.hand = false;
        self.corner_editor.clear_hover();
        self.measure_target = None;
        for popover in &self.inspector.paint_popovers {
            popover.update(cx, |p, cx| p.close(window, cx));
        }
        self.image_crop = Some(crop);
        self.focus.focus(window, cx);
        cx.notify();
        true
    }

    pub(super) fn cropped_fill(&self, id: usize, fill: &ImageFill) -> ImageFill {
        self.cropped_fill_layer(id, 0, fill)
    }
    pub(super) fn cropped_fill_layer(
        &self,
        id: usize,
        layer: usize,
        fill: &ImageFill,
    ) -> ImageFill {
        self.image_crop
            .as_ref()
            .filter(|c| c.id == id && matches!(c.target, Target::Fill(i) if i == layer))
            .map_or_else(|| fill.clone(), |c| c.image.clone())
    }

    pub(super) fn cropped_media(&self, shape: &Shape) -> ImageFill {
        self.image_crop
            .as_ref()
            .filter(|c| c.id == shape.id && matches!(c.target, Target::Media))
            .map_or_else(|| ImageFill::media(shape), |c| c.image.clone())
    }

    fn crop_world_point(&self, position: Point<Pixels>) -> rovar_core::geometry::Point {
        crate::scene::bezier::local(
            self.view
                .world((position - self.bounds.get().origin).map(f32::from)),
        )
    }

    fn begin_image_crop_drag(
        &mut self,
        event: &gpui::MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let position = window.raw_mouse_position();
        let Some(crop) = self.image_crop.as_ref() else {
            return;
        };
        if crop.contains(self.crop_world_point(position)) {
            self.begin(
                GestureKind::ImageCrop {
                    original: crop.image.placement,
                },
                position,
                event.button,
                window,
                cx,
            );
        }
        cx.stop_propagation();
    }

    pub(super) fn move_image_crop(&mut self, original: Placement, delta: Point<f32>) {
        if let Some(crop) = &mut self.image_crop {
            crop.pan(original, crate::scene::bezier::local(delta));
        }
    }

    pub(super) fn zoom_image_crop(
        &mut self,
        factor: f32,
        position: Option<Point<Pixels>>,
        cx: &mut Context<Self>,
    ) {
        if self.gesture.is_some() {
            return;
        }
        let anchor = position.map(|p| self.crop_world_point(p));
        if let Some(crop) = &mut self.image_crop {
            crop.zoom(factor, anchor);
            cx.notify();
        }
    }

    pub(super) fn finish_image_crop(
        &mut self,
        commit: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if matches!(
            self.gesture,
            Some(Gesture {
                kind: GestureKind::ImageCrop { .. },
                ..
            })
        ) {
            if commit {
                self.finish_gesture(window, cx);
            } else {
                self.cancel_gesture(window, cx);
            }
        }
        let Some(crop) = self.image_crop.take() else {
            return;
        };
        if let Target::Action {
            generation,
            source,
            trigger,
            ref property,
        } = crop.target
        {
            if commit
                && self.pages.generation == generation
                && self.action_property_target() == Some(crop.id)
                && self.inspector_action() == Some((source, trigger, property.as_ref()))
            {
                self.history.borrow_mut().break_group();
                self.edit_action_paint(|b| b.image_fill.placement = crop.image.placement, cx);
                self.sync_fields(cx);
            }
            self.focus.focus(window, cx);
            cx.notify();
            return;
        }
        if let Target::Fill(layer) = crop.target
            && layer > 0
        {
            if commit
                && self.selected_shape.or(self.selected) == Some(crop.id)
                && self.paint_layer_index(false) == layer
                && self.layer_editable(crop.id)
                && self
                    .current_image_fill()
                    .is_some_and(|f| f.asset == crop.image.asset)
            {
                self.history.borrow_mut().break_group();
                if self.selected_shape.is_some() {
                    self.edit_shape_paint(|s| s.image_fill.placement = crop.image.placement);
                } else {
                    self.edit_board_paint(None, |b| b.image_fill.placement = crop.image.placement);
                }
            }
            self.focus.focus(window, cx);
            cx.notify();
            return;
        }
        if commit
            && self.layer_editable(crop.id)
            && let Some(change) =
                crop.commit_primary(&mut self.model.shapes, &mut self.model.boards)
        {
            self.history.borrow_mut().record(vec![change], None);
        }
        self.focus.focus(window, cx);
        cx.notify();
    }
}
