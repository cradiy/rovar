use super::{Effect, Glow, MAX_OFFSET, MAX_RADIUS, Shadow, ShadowKind};
use crate::paint::{Rgba, rgb};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EffectKind {
    Drop,
    Inner,
    Blur,
    Background,
    Glow,
}

impl EffectKind {
    pub fn of(effect: &Effect) -> Self {
        match effect {
            Effect::Shadow(s) => match s.kind {
                ShadowKind::Drop => Self::Drop,
                ShadowKind::Inner => Self::Inner,
            },
            Effect::LayerBlur { .. } => Self::Blur,
            Effect::BackgroundBlur { .. } => Self::Background,
            Effect::Glow(_) => Self::Glow,
        }
    }

    pub fn convert(self, effect: &Effect) -> Effect {
        let enabled = effect.enabled();
        match self {
            Self::Glow => Effect::Glow(Glow {
                enabled,
                ..Default::default()
            }),
            Self::Blur => Effect::LayerBlur {
                enabled,
                radius: 8.,
            },
            Self::Background => Effect::BackgroundBlur {
                enabled,
                radius: 8.,
            },
            Self::Drop | Self::Inner => Effect::Shadow(Shadow {
                enabled,
                kind: if self == Self::Drop {
                    ShadowKind::Drop
                } else {
                    ShadowKind::Inner
                },
                ..effect.shadow().cloned().unwrap_or_default()
            }),
        }
    }
}

impl Effect {
    pub fn color(&self) -> Option<Rgba> {
        match self {
            Effect::Shadow(s) => Some(s.color),
            Effect::Glow(g) => Some(g.color),
            _ => None,
        }
    }

    pub fn color_mut(&mut self) -> Option<&mut Rgba> {
        match self {
            Effect::Shadow(s) => Some(&mut s.color),
            Effect::Glow(g) => Some(&mut g.color),
            _ => None,
        }
    }

    pub fn number(&self, field: usize) -> Option<f32> {
        if field == 5 {
            return Some(self.color()?.a * 100.);
        }
        match self {
            Self::LayerBlur { radius, .. } | Self::BackgroundBlur { radius, .. } => {
                (field == 2).then_some(*radius)
            }
            Self::Shadow(s) => [s.x, s.y, s.blur, s.spread].get(field).copied(),
            Self::Glow(g) => [
                g.intensity * 100.,
                g.edge_width,
                g.radius,
                g.threshold * 100.,
            ]
            .get(field)
            .copied(),
        }
    }

    /// Fields 0–3 are effect parameters, 4 is RGB, and 5 is opacity in percent.
    pub fn set_field(&mut self, field: usize, value: &str) {
        let value = value.trim();
        if field == 4 {
            let hex = value.trim_start_matches('#');
            if hex.len() == 6
                && let Ok(value) = u32::from_str_radix(hex, 16)
                && let Some(color) = self.color_mut()
            {
                *color = Rgba {
                    a: color.a,
                    ..rgb(value)
                };
            }
            return;
        }
        if let Ok(value) = value.parse() {
            self.set_number(field, value);
        }
    }

    pub fn set_number(&mut self, field: usize, value: f32) {
        if !value.is_finite() {
            return;
        }
        match self {
            Self::LayerBlur { radius, .. } | Self::BackgroundBlur { radius, .. } => {
                if field == 2 {
                    *radius = value.clamp(0., MAX_RADIUS);
                }
            }
            Self::Glow(g) => match field {
                0 => g.intensity = (value / 100.).clamp(0., 4.),
                1 => g.edge_width = value.clamp(0., g.radius),
                2 => {
                    g.radius = value.clamp(0., MAX_RADIUS);
                    g.edge_width = g.edge_width.min(g.radius);
                }
                3 => g.threshold = (value / 100.).clamp(0.001, 0.999),
                5 => g.color.a = (value / 100.).clamp(0., 1.),
                _ => {}
            },
            Self::Shadow(shadow) => match field {
                0 => shadow.x = value.clamp(-MAX_OFFSET, MAX_OFFSET),
                1 => shadow.y = value.clamp(-MAX_OFFSET, MAX_OFFSET),
                2 => shadow.blur = value.clamp(0., MAX_RADIUS),
                3 => shadow.spread = value.clamp(-MAX_RADIUS, MAX_RADIUS),
                5 => shadow.color.a = (value / 100.).clamp(0., 1.),
                _ => {}
            },
        }
    }
}
