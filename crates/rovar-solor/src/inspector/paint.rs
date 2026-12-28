use super::{Field, Source, effects, properties::style};
use crate::{
    canvas::render::color,
    document::{Asset, Canvas},
};
use rovar_core::{
    image_fill::ImageFill,
    paint::{ColorStyle, FillMode, LinearGradient, Rgba, Stroke},
    property::Property::*,
    shape::Shape,
    text::StyleChange,
};

/// A borrowed view of one paint. Reading an extra layer never clones its shape or assets.
pub(super) struct Paint<'a> {
    pub mode: FillMode,
    pub color: Rgba,
    pub gradient: &'a LinearGradient,
    pub image: Option<&'a ImageFill<Asset>>,
    pub opacity: f32,
    pub hidden: bool,
    pub linked: Option<&'a str>,
}

pub(super) fn hex(color: Rgba) -> String {
    let c = color::rgba(color);
    format!("{:02X}{:02X}{:02X}", c.red, c.green, c.blue)
}

impl Paint<'_> {
    pub fn stop(&self, id: Option<usize>) -> Option<usize> {
        match self.mode {
            FillMode::Linear => Some(
                id.filter(|&i| self.gradient.stop(i).is_some())
                    .unwrap_or(self.gradient.stops()[0].id),
            ),
            FillMode::Points(_) => Some(id.unwrap_or_default().min(3)),
            _ => None,
        }
    }

    pub fn sample(&self, stop: Option<usize>) -> Rgba {
        match (self.mode, self.stop(stop)) {
            (FillMode::Linear, Some(id)) => self.gradient.stop(id).unwrap().color,
            (FillMode::Points(points), Some(id)) => points.points[id].color,
            _ => self.color,
        }
    }

    pub fn hex(&self, stop: Option<usize>) -> String {
        hex(self.sample(stop))
    }

    pub fn fill(&self) -> solor::Fill {
        color::fill(self.mode, self.color, self.gradient, self.opacity)
    }

    pub fn number(&self, field: Field) -> Option<f32> {
        let stop = field.stop;
        Some(match field.property {
            Opacity | TextBackgroundOpacity => {
                let alpha = if stop.is_some() {
                    self.sample(stop).a
                } else {
                    self.opacity
                        * match self.mode {
                            FillMode::Solid => self.color.a,
                            FillMode::Image => self.image?.opacity,
                            _ => 1.,
                        }
                };
                alpha * 100.
            }
            GradientAngle => self.gradient.angle,
            GradientSeam => self.gradient.seam_width * 100.,
            GradientPosition => self.gradient.stop(stop?)?.position * 100.,
            PointX | PointY | PointRadius => {
                let FillMode::Points(points) = self.mode else {
                    return None;
                };
                let p = points.points.get(stop?)?;
                let value = match field.property {
                    PointX => p.position.x,
                    PointY => p.position.y,
                    _ => p.radius,
                };
                value * 100.
            }
            _ => return None,
        })
    }

    pub fn as_style(&self) -> Option<ColorStyle> {
        matches!(self.mode, FillMode::Solid | FillMode::Linear).then(|| ColorStyle {
            name: String::new(),
            color: self.color,
            gradient: (self.mode == FillMode::Linear).then(|| self.gradient.clone()),
        })
    }
}

impl Field {
    pub fn owner(e: &Canvas) -> Option<uuid::Uuid> {
        e.selected_text()
            .map(|t| t.uid)
            .or_else(|| e.selected_paint_shape().map(|s| s.uid))
            .or_else(|| e.selected_board().map(|b| b.uid))
    }

    pub fn layer(stroke: bool, index: usize) -> Self {
        Self {
            property: Color,
            stroke,
            index,
            stop: None,
            source: Source::Layer,
        }
    }

    pub fn at(self, stop: usize) -> Self {
        Self {
            stop: Some(stop),
            ..self
        }
    }

    pub fn background(self) -> bool {
        matches!(self.property, TextBackgroundColor | TextBackgroundOpacity)
    }

    pub fn alpha(self) -> Self {
        self.with(if self.background() {
            TextBackgroundOpacity
        } else {
            Opacity
        })
    }

    pub(super) fn stroke_layer(self, s: &Shape<Asset>) -> Option<&Stroke> {
        if self.index == 0 {
            Some(&s.stroke)
        } else {
            s.stroke_layers.get(self.index - 1)
        }
    }

    pub(super) fn paint(self, e: &Canvas) -> Option<Paint<'_>> {
        if matches!(self.source, Source::Effect | Source::Batch) {
            static GRADIENT: std::sync::LazyLock<LinearGradient> =
                std::sync::LazyLock::new(LinearGradient::default);
            let (color, hidden) = if self.source == Source::Batch {
                (super::Batch::read(e)?.fill?.color, false)
            } else {
                let effect = effects::get(e, self.index)?;
                (effect.color()?, !effect.enabled())
            };
            return Some(Paint {
                mode: FillMode::Solid,
                color,
                gradient: &GRADIENT,
                image: None,
                opacity: 1.,
                hidden,
                linked: None,
            });
        }
        if let Some(action) = self.action() {
            let p = action.property(e)?.1.paint()?;
            return Some(Paint {
                mode: p.mode,
                color: rovar_core::presentation::property::color(&p.color)?,
                gradient: &p.gradient,
                image: Some(&p.image),
                opacity: 1.,
                hidden: false,
                linked: None,
            });
        }
        if self.source != Source::BatchStroke
            && let Some(t) = e.selected_text()
        {
            if self.stroke || self.index != 0 {
                return None;
            }
            let style = t.editor.effective_style();
            let bg = self.background();
            return Some(Paint {
                mode: if bg { FillMode::Solid } else { style.fill_mode },
                color: if bg {
                    style.background.or_else(|| {
                        t.editor
                            .styles
                            .in_range(t.editor.style_range())
                            .find_map(|s| s.background)
                    })?
                } else {
                    style.color
                },
                gradient: &style.gradient,
                image: None,
                opacity: 1.,
                hidden: false,
                linked: if bg {
                    None
                } else {
                    style.color_style.as_deref()
                },
            });
        }
        if self.background() {
            return None;
        }
        if self.stroke {
            let s = if self.source == Source::BatchStroke {
                effects::stroke(e)?
            } else {
                self.stroke_layer(e.selected_paint_shape()?)?
            };
            return s.enabled.then_some(Paint {
                mode: s.fill_mode,
                color: s.color,
                gradient: &s.gradient,
                image: None,
                opacity: s.opacity,
                hidden: s.hidden,
                linked: s.color_style.as_deref(),
            });
        }
        let layer = if let Some(s) = e.selected_paint_shape() {
            if self.index == 0 {
                return s.fill_enabled.then_some(Paint {
                    mode: s.fill_mode,
                    color: s.color,
                    gradient: &s.gradient,
                    image: Some(&s.image_fill),
                    opacity: s.fill_opacity,
                    hidden: s.fill_hidden,
                    linked: s.color_style.as_deref(),
                });
            }
            s.fill_layers.get(self.index - 1)?
        } else {
            let b = e.selected_board()?;
            if self.index == 0 {
                return b.fill_enabled.then_some(Paint {
                    mode: b.fill_mode,
                    color: b.color,
                    gradient: &b.gradient,
                    image: Some(&b.image_fill),
                    opacity: b.fill_opacity,
                    hidden: b.fill_hidden,
                    linked: b.color_style.as_deref(),
                });
            }
            b.fill_layers.get(self.index - 1)?
        };
        Some(Paint {
            mode: layer.fill_mode,
            color: layer.color,
            gradient: &layer.gradient,
            image: Some(&layer.image_fill),
            opacity: layer.opacity,
            hidden: layer.hidden,
            linked: layer.color_style.as_deref(),
        })
    }

    pub fn set_color(self, e: &mut Canvas, color: Rgba) {
        if self.source == Source::Batch {
            super::batch::set_color(e, color);
            return;
        }
        let Some(paint) = self.paint(e) else { return };
        let stop = paint.stop(self.stop).unwrap_or_default();
        let current = paint.sample(self.stop);
        let next = Rgba {
            a: current.a,
            ..color
        };
        if current == next && !self.mixed_text(e) {
            return;
        }
        if self.source == Source::Effect {
            effects::edit(e, self.index, |effect| {
                if let Some(c) = effect.color_mut() {
                    *c = next;
                }
            });
        } else if self.source == Source::BatchStroke {
            effects::edit_stroke(e, |stroke| {
                stroke.color = next;
                stroke.color_style = None;
            });
        } else if self.source == Source::Layer && e.selected_text.is_some() {
            self.set_run_color(e, next);
        } else {
            self.edit(
                e,
                |s| {
                    if let Some(c) = s.paint_color_mut(stop, self.stroke) {
                        *c = next
                    }
                },
                |b| {
                    if let Some(c) = b.editable_color_mut(stop) {
                        *c = next
                    }
                },
            )
        }
    }

    pub(super) fn stop_alpha(self, e: &mut Canvas, alpha: f32) {
        let Some(id) = self.stop else { return };
        self.edit(
            e,
            |s| {
                if let Some(c) = s.paint_color_mut(id, self.stroke) {
                    c.a = alpha
                }
            },
            |b| {
                if let Some(c) = b.editable_color_mut(id) {
                    c.a = alpha
                }
            },
        )
    }

    pub fn set_mode(self, e: &mut Canvas, mode: FillMode) {
        if self.source == Source::Layer && e.selected_text.is_some() {
            style(e, StyleChange::FillMode(mode))
        } else {
            self.edit(
                e,
                |s| {
                    if self.stroke {
                        s.stroke.fill_mode = mode
                    } else {
                        s.fill_mode = mode
                    }
                },
                |b| b.fill_mode = mode,
            )
        }
    }

    pub fn apply_style(self, e: &mut Canvas, reference: Option<String>, value: Option<ColorStyle>) {
        if e.selected_text.is_some() {
            style(
                e,
                match value {
                    Some(v) => StyleChange::ColorStyle(reference, v),
                    None => StyleChange::DetachColorStyle,
                },
            );
            return;
        }
        let apply = |link: &mut Option<String>,
                     color: &mut Rgba,
                     mode: &mut FillMode,
                     gradient: &mut LinearGradient| {
            if let Some(style) = &value {
                style.apply(color, mode, gradient);
            }
            *link = reference.clone();
        };
        self.edit(
            e,
            |s| {
                if self.stroke {
                    let p = &mut s.stroke;
                    p.enabled |= value.is_some();
                    apply(
                        &mut p.color_style,
                        &mut p.color,
                        &mut p.fill_mode,
                        &mut p.gradient,
                    );
                } else {
                    s.fill_enabled |= value.is_some();
                    apply(
                        &mut s.color_style,
                        &mut s.color,
                        &mut s.fill_mode,
                        &mut s.gradient,
                    );
                }
            },
            |b| {
                b.fill_enabled |= value.is_some();
                apply(
                    &mut b.color_style,
                    &mut b.color,
                    &mut b.fill_mode,
                    &mut b.gradient,
                )
            },
        );
    }

    pub fn save_style(self, e: &mut Canvas, id: String, value: ColorStyle) {
        e.seal_text_edits();
        let before = e
            .pages
            .checkpoint(std::slice::from_ref(&e.pages.active), || {
                e.page_state(e.capture_page(|text| text))
            });
        e.pages.colors.insert(id.clone(), value.clone());
        {
            let _pause = e.history.borrow().pause_recording();
            self.apply_style(e, Some(id), Some(value));
        }
        e.record_page_edit(before);
    }

    pub fn gradient(self, e: &mut Canvas, f: impl FnOnce(&mut LinearGradient)) {
        let Some(p) = self.paint(e).filter(|p| p.mode == FillMode::Linear) else {
            return;
        };
        let mut g = p.gradient.clone();
        f(&mut g);
        if g == *p.gradient {
            return;
        }
        if self.source == Source::Layer && e.selected_text.is_some() {
            style(e, StyleChange::Gradient(g))
        } else {
            self.edit(
                e,
                |s| *s.paint_gradient_mut(self.stroke) = g.clone(),
                |b| b.gradient = g.clone(),
            )
        }
    }
}
