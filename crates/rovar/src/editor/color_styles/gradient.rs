use super::*;
use crate::scene::artboard::LinearGradient;

pub(super) use rovar_core::drawing::gradient::Scrub;
use rovar_core::drawing::gradient::Track;

impl Workspace {
    pub(super) fn begin_style_scrub(
        &mut self,
        angle: bool,
        event: &gpui::MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.gesture.is_some() {
            return;
        }
        let Some(original) = self.style_number(angle) else {
            return;
        };
        self.colors.dialog.as_mut().unwrap().scrub = Some(Scrub::new(original));
        self.begin(
            GestureKind::ColorStyleProperty { angle, original },
            event.position,
            event.button,
            window,
            cx,
        );
    }

    fn style_number(&self, angle: bool) -> Option<f32> {
        let dialog = self.colors.dialog.as_ref()?;
        let gradient = dialog.gradient.as_ref()?;
        Some(if angle {
            gradient.angle
        } else {
            gradient.stop(dialog.active_stop)?.position * 100.
        })
    }

    pub(in crate::editor) fn set_style_number(
        &mut self,
        angle: bool,
        value: f32,
        cx: &mut Context<Self>,
    ) {
        let Some(dialog) = &mut self.colors.dialog else {
            return;
        };
        let Some(gradient) = &mut dialog.gradient else {
            return;
        };
        if angle {
            gradient.angle = value;
        } else {
            gradient.set_position(dialog.active_stop, value / 100.);
        }
        let input = if angle {
            &self.colors.angle
        } else {
            &self.colors.position
        };
        input.update(cx, |input, cx| {
            input.set_value(inspector::number(value), cx)
        });
        self.colors.baselines[if angle { 2 } else { 3 }] = input.read(cx).value();
        self.colors.error = None;
        cx.notify();
    }

    pub(in crate::editor) fn scrub_style_number(
        &mut self,
        angle: bool,
        delta: f32,
        shift: bool,
        fine: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(scrub) = self.colors.dialog.as_mut().and_then(|d| d.scrub.as_mut()) else {
            return;
        };
        if let Some(value) = scrub.update(angle, delta, shift, fine) {
            self.set_style_number(angle, value, cx);
        }
    }

    pub(in crate::editor) fn begin_style_stop(
        &mut self,
        id: Option<usize>,
        event: &gpui::MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.gesture.is_some() {
            return;
        }
        let bounds = self.colors.ramp_bounds.get();
        let width = f32::from(bounds.size.width);
        if width <= 0. {
            return;
        }
        let offset = f32::from(event.position.x - bounds.left());
        let Some(dialog) = &mut self.colors.dialog else {
            return;
        };
        let Some(gradient) = &mut dialog.gradient else {
            return;
        };
        let before = (gradient.clone(), dialog.active_stop);
        let Some(press) = Track::Style.press(gradient, id, offset, width) else {
            return;
        };
        dialog.stop_before = Some(before);
        self.select_style_stop(press.id, cx);
        self.begin(
            GestureKind::ColorStyleStop {
                original: press.original,
                width,
            },
            event.position,
            event.button,
            window,
            cx,
        );
    }

    pub(in crate::editor) fn finish_style_stop(&mut self, commit: bool, cx: &mut Context<Self>) {
        if let Some(dialog) = &mut self.colors.dialog
            && let Some((gradient, active)) = dialog.stop_before.take()
            && !commit
        {
            dialog.gradient = Some(gradient);
            dialog.active_stop = active;
            self.sync_gradient_inputs(cx);
        }
    }

    pub(super) fn selected_gradient(&self, stroke: bool, cx: &gpui::App) -> Option<LinearGradient> {
        let shape = self.paint_shape();
        let board = self.paint_board();
        let (mode, gradient) = if let Some(shape) = shape.as_ref() {
            if stroke {
                (shape.stroke.fill_mode, &shape.stroke.gradient)
            } else {
                (shape.fill_mode, &shape.gradient)
            }
        } else if let Some(text) = self.selected_text() {
            let style = text.editor.read(cx).effective_style();
            (style.fill_mode, &style.gradient)
        } else {
            let board = board.as_ref()?;
            (board.fill_mode, &board.gradient)
        };
        (mode == FillMode::Linear).then(|| gradient.clone())
    }

    pub(super) fn update_gradient_color(&mut self, color: rovar_core::paint::Rgba) {
        if let Some(dialog) = &mut self.colors.dialog {
            if let Some(gradient) = &mut dialog.gradient {
                if let Some(stop) = gradient.stop_mut(dialog.active_stop) {
                    stop.color = color;
                }
            } else {
                dialog.solid = color;
            }
        }
    }

    pub(super) fn valid_gradient_inputs(&self, cx: &gpui::App) -> bool {
        self.colors
            .angle
            .read(cx)
            .value()
            .parse::<f32>()
            .is_ok_and(|value| value.is_finite() && (0. ..=360.).contains(&value))
            && self
                .colors
                .position
                .read(cx)
                .value()
                .parse::<f32>()
                .is_ok_and(|value| value.is_finite() && (0. ..=100.).contains(&value))
    }

    pub(in crate::editor) fn sync_gradient_inputs(&mut self, cx: &mut Context<Self>) {
        let Some(dialog) = &self.colors.dialog else {
            return;
        };
        let Some(gradient) = &dialog.gradient else {
            return;
        };
        let Some(stop) = gradient.stop(dialog.active_stop) else {
            return;
        };
        let (color, position, angle) = (stop.color, stop.position, gradient.angle);
        self.colors
            .value
            .update(cx, |input, cx| input.set_value(color_hex(color), cx));
        self.colors.picker.update(cx, |picker, cx| {
            picker.set_value(crate::scene::paint::color(color), cx)
        });
        self.colors.angle.update(cx, |input, cx| {
            input.set_value(inspector::number(angle), cx)
        });
        self.colors.position.update(cx, |input, cx| {
            input.set_value(inspector::number(position * 100.), cx)
        });
        for index in 1..4 {
            self.colors.baselines[index] = self.style_inputs()[index].read(cx).value();
        }
        self.colors.error = None;
        cx.notify();
    }

    pub(super) fn set_style_gradient(&mut self, enabled: bool, cx: &mut Context<Self>) {
        let color = parse_color(&self.colors.value.read(cx).value())
            .unwrap_or_else(|| crate::scene::paint::from_color(ACCENT.color()));
        let Some(dialog) = &mut self.colors.dialog else {
            return;
        };
        if enabled == dialog.gradient.is_some() {
            return;
        }
        if enabled {
            dialog.solid = color;
            dialog.gradient = Some(dialog.saved_gradient.take().unwrap_or_else(|| {
                let mut gradient = LinearGradient::default();
                gradient.stop_mut(0).unwrap().color = color;
                gradient.stop_mut(1).unwrap().color = rovar_core::paint::Rgba { a: 0., ..color };
                gradient
            }));
            if !dialog
                .gradient
                .as_ref()
                .unwrap()
                .stops()
                .iter()
                .any(|s| s.id == dialog.active_stop)
            {
                dialog.active_stop = dialog.gradient.as_ref().unwrap().stops()[0].id;
            }
            self.sync_gradient_inputs(cx);
        } else {
            dialog.saved_gradient = dialog.gradient.take();
            let color = dialog.solid;
            self.colors
                .value
                .update(cx, |i, cx| i.set_value(color_hex(color), cx));
            self.colors.picker.update(cx, |p, cx| {
                p.set_value(crate::scene::paint::color(color), cx)
            });
        }
        cx.notify();
    }

    pub(super) fn select_style_stop(&mut self, id: usize, cx: &mut Context<Self>) {
        if let Some(dialog) = &mut self.colors.dialog {
            dialog.active_stop = id;
        }
        self.sync_gradient_inputs(cx);
    }

    pub(super) fn change_style_stops(&mut self, add: bool, cx: &mut Context<Self>) {
        let Some(dialog) = &mut self.colors.dialog else {
            return;
        };
        let Some(gradient) = &mut dialog.gradient else {
            return;
        };
        if add {
            if let Some(id) = gradient.add_stop() {
                dialog.active_stop = id;
            }
        } else if gradient.remove_stop(dialog.active_stop) {
            dialog.active_stop = gradient.stops()[0].id;
        }
        self.sync_gradient_inputs(cx);
    }
}
