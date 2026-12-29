use super::*;
use crate::scene::image_fill::{ImageFill, Placement};
#[cfg(test)]
mod tests;
mod view;

use rovar_core::image_fill::crop::{self, Target};
type Asset = std::sync::Arc<crate::asset::FileAsset>;
pub(super) type State = crop::Crop<Asset>;

impl Workspace {
    fn crop_source(&self, id: usize) -> Option<State> {
        if self.action_property_target() == Some(id) {
            let (source, trigger, _) = self.inspector_action()?;
            return self.action_crop(
                source,
                trigger,
                self.prototype_action_index(source, trigger),
            );
        }
        let layer = if self.selected_shape.or(self.selected) == Some(id) {
            self.paint_layer_index(false)
        } else {
            0
        };
        self.layer_crop(id, layer)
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
        let Some(crop) = self.crop_source(id) else {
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
        let active = match &crop.target {
            Target::Action {
                source,
                trigger,
                step,
                ..
            } => {
                self.action_property_target() == Some(crop.id)
                    && self.presentation.trigger == *trigger
                    && self.prototype_action_index(*source, *trigger) == *step
            }
            Target::Fill(layer) if *layer > 0 => {
                self.selected_shape.or(self.selected) == Some(crop.id)
                    && self.paint_layer_index(false) == *layer
            }
            _ => true,
        };
        if commit && active {
            self.commit_crop(&crop);
            if matches!(crop.target, Target::Action { .. }) {
                self.sync_fields(cx);
            }
        }
        self.focus.focus(window, cx);
        cx.notify();
    }
}
