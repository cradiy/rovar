use super::super::{Canvas, Field, Source, batch};
use rovar_core::{
    paint::{FillMode, Rgba},
    property::Property::*,
    text::{StyleChange, StyledText, TextBuffer, TextStyle},
};

impl Field {
    pub(in crate::inspector) fn mixed_text(self, e: &Canvas) -> bool {
        if self.source != Source::Layer {
            return false;
        }
        let Some(text) = e.selected_text() else {
            return false;
        };
        let buffer = &text.editor;
        let Some(key) = self.property.text_style() else {
            return false;
        };
        let first = buffer.effective_style();
        match self.property {
            Color => {
                let rgb = |s: &TextStyle| {
                    let c = s.editable_color(self.stop.unwrap_or_default());
                    (c.r, c.g, c.b)
                };
                let value = rgb(first);
                buffer
                    .styles
                    .in_range(buffer.style_range())
                    .any(|s| s.fill_mode != first.fill_mode || rgb(s) != value)
            }
            Opacity | GradientAngle | GradientPosition | GradientSeam => {
                let value = self.run_number(first);
                buffer
                    .styles
                    .in_range(buffer.style_range())
                    .any(|s| self.run_number(s) != value)
            }
            _ => buffer.mixed(key),
        }
    }

    fn run_number(self, s: &TextStyle) -> Option<f32> {
        let stop = self.stop.unwrap_or_default();
        Some(match self.property {
            FontSize => s.size,
            FontWeight => s.weight,
            LineHeight => s.line_height,
            LetterSpacing => s.spacing,
            Opacity => s.editable_color(stop).a * 100.,
            TextBackgroundOpacity => s.background?.a * 100.,
            GradientAngle if s.fill_mode == FillMode::Linear => s.gradient.angle,
            GradientSeam if s.fill_mode == FillMode::Linear => s.gradient.seam_width * 100.,
            GradientPosition if s.fill_mode == FillMode::Linear => {
                s.gradient.stop(stop)?.position * 100.
            }
            _ => return None,
        })
    }

    pub(in crate::inspector) fn set_run_color(self, e: &mut Canvas, color: Rgba) {
        batch::edit(e, self.property, |e| {
            if let Some(text) = e.selected_text_mut() {
                text.editor.edit_runs(None, false, |s| {
                    Some(if self.background() {
                        StyleChange::BackgroundColor(color)
                    } else {
                        s.color_change(color, self.stop.unwrap_or_default(), false)
                    })
                });
            }
        });
    }

    pub(in crate::inspector) fn edit_run_numbers(
        self,
        buffer: &mut TextBuffer,
        original: Option<&StyledText>,
        next: impl Fn(f32) -> f32,
    ) {
        let stop = self.stop.unwrap_or_default();
        buffer.edit_runs(original, self.property == LineHeight, |s| {
            let old = self.run_number(s)?;
            let value = next(old);
            if value == old {
                return None;
            }
            Some(match self.property {
                FontSize => StyleChange::Size(value),
                LineHeight => StyleChange::LineHeight(value),
                LetterSpacing => StyleChange::Spacing(value),
                FontWeight => StyleChange::Weight(value),
                Opacity => s.color_change(
                    Rgba {
                        a: value / 100.,
                        ..Default::default()
                    },
                    stop,
                    true,
                ),
                TextBackgroundOpacity => StyleChange::BackgroundOpacity(value / 100.),
                GradientAngle | GradientPosition | GradientSeam => {
                    let mut g = s.gradient.clone();
                    g.set_number(stop, self.property, value);
                    StyleChange::Gradient(g)
                }
                _ => return None,
            })
        });
    }
}
