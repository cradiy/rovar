use crate::{geometry::Rect, paint::Rgba};
pub mod backdrop;
mod edit;
pub use edit::EffectKind;
pub mod glow;
pub use glow::Glow;
pub const MAX_EFFECTS: usize = 8;
pub const MAX_RADIUS: f32 = 256.;
pub const MAX_OFFSET: f32 = 4096.;

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
#[cfg_attr(any(unix, windows), derive(schemars::JsonSchema))]
pub enum Effect {
    Shadow(Shadow),
    LayerBlur { enabled: bool, radius: f32 },
    BackgroundBlur { enabled: bool, radius: f32 },
    Glow(Glow),
}

impl Default for Effect {
    fn default() -> Self {
        Self::Shadow(Shadow::default())
    }
}

impl Effect {
    pub fn shadow(&self) -> Option<&Shadow> {
        match self {
            Self::Shadow(shadow) => Some(shadow),
            Self::LayerBlur { .. } | Self::BackgroundBlur { .. } | Self::Glow(_) => None,
        }
    }

    pub fn shadow_mut(&mut self) -> Option<&mut Shadow> {
        match self {
            Self::Shadow(shadow) => Some(shadow),
            Self::LayerBlur { .. } | Self::BackgroundBlur { .. } | Self::Glow(_) => None,
        }
    }

    pub fn enabled(&self) -> bool {
        match self {
            Self::Shadow(shadow) => shadow.enabled,
            Self::Glow(g) => g.enabled,
            Self::LayerBlur { enabled, .. } | Self::BackgroundBlur { enabled, .. } => *enabled,
        }
    }

    pub fn toggle(&mut self) {
        let enabled = match self {
            Self::Shadow(shadow) => &mut shadow.enabled,
            Self::Glow(g) => &mut g.enabled,
            Self::LayerBlur { enabled, .. } | Self::BackgroundBlur { enabled, .. } => enabled,
        };
        *enabled = !*enabled;
    }

    pub fn visible(&self) -> bool {
        match self {
            Self::Shadow(shadow) => shadow.visible(),
            Self::Glow(g) => g.visible(),
            Self::LayerBlur { enabled, radius } | Self::BackgroundBlur { enabled, radius } => {
                *enabled && *radius > 0.
            }
        }
    }

    pub fn validate(&self) -> anyhow::Result<()> {
        match self {
            Self::Shadow(shadow) => shadow.validate(),
            Self::Glow(g) => g.validate(),
            Self::LayerBlur { radius, .. } | Self::BackgroundBlur { radius, .. } => {
                anyhow::ensure!(
                    radius.is_finite() && (0. ..=MAX_RADIUS).contains(radius),
                    "Invalid blur radius"
                );
                Ok(())
            }
        }
    }
}

/// Independent Gaussian layer blurs compose by adding their variances.
pub fn blur_radius(effects: &[Effect]) -> f32 {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::LayerBlur {
                enabled: true,
                radius,
            } => Some(radius * radius),
            _ => None,
        })
        .sum::<f32>()
        .sqrt()
}

pub fn padding(effects: &[Effect]) -> f32 {
    effects
        .iter()
        .filter_map(Effect::shadow)
        .filter(|s| s.visible() && s.kind == ShadowKind::Drop)
        .map(Shadow::padding)
        .fold(0., f32::max)
        .max(glow::padding(effects))
        + blur_radius(effects) * 1.5
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(any(unix, windows), derive(schemars::JsonSchema))]
pub enum ShadowKind {
    #[default]
    Drop,
    Inner,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(any(unix, windows), derive(schemars::JsonSchema))]
pub struct Shadow {
    pub kind: ShadowKind,
    pub enabled: bool,
    pub x: f32,
    pub y: f32,
    /// Blur diameter; Gaussian standard deviation is half this value.
    pub blur: f32,
    pub spread: f32,
    #[cfg_attr(any(unix, windows), schemars(with = "[f32; 4]"))]
    pub color: Rgba,
}

impl Default for Shadow {
    fn default() -> Self {
        Self {
            kind: ShadowKind::Drop,
            enabled: true,
            x: 0.,
            y: 4.,
            blur: 8.,
            spread: 0.,
            color: crate::paint::rgba(0x00000040),
        }
    }
}

impl Shadow {
    pub fn visible(&self) -> bool {
        self.enabled && self.color.a > 0.
    }

    pub fn validate(&self) -> anyhow::Result<()> {
        anyhow::ensure!(
            [self.x, self.y]
                .into_iter()
                .all(|v| v.is_finite() && v.abs() <= MAX_OFFSET)
                && self.blur.is_finite()
                && (0. ..=MAX_RADIUS).contains(&self.blur)
                && self.spread.is_finite()
                && self.spread.abs() <= MAX_RADIUS
                && [self.color.r, self.color.g, self.color.b, self.color.a]
                    .into_iter()
                    .all(|v| v.is_finite() && (0. ..=1.).contains(&v)),
            "Invalid shadow"
        );
        Ok(())
    }

    pub fn padding(&self) -> f32 {
        let spread = match self.kind {
            ShadowKind::Drop => self.spread,
            ShadowKind::Inner => -self.spread,
        };
        self.x.abs().max(self.y.abs()) + spread.max(0.) + self.blur * 1.5 + 2.
    }
}

pub fn bounds(rect: Rect, effects: &[Effect]) -> Rect {
    let glow = glow::padding(effects);
    let (mut l, mut t, mut r, mut b) = (
        rect.x - glow,
        rect.y - glow,
        rect.x + rect.width + glow,
        rect.y + rect.height + glow,
    );
    for shadow in effects
        .iter()
        .filter_map(Effect::shadow)
        .filter(|s| s.visible() && s.kind == ShadowKind::Drop)
    {
        let pad = shadow.spread.max(0.) + shadow.blur * 1.5 + 1.;
        l = l.min(rect.x + shadow.x - pad);
        t = t.min(rect.y + shadow.y - pad);
        r = r.max(rect.x + rect.width + shadow.x + pad);
        b = b.max(rect.y + rect.height + shadow.y + pad);
    }
    let blur = blur_radius(effects) * 1.5;
    Rect {
        x: l - blur,
        y: t - blur,
        width: r - l + 2. * blur,
        height: b - t + 2. * blur,
    }
}

pub fn supports_backdrop<A>(shape: &crate::shape::Shape<A>) -> bool {
    use crate::shape::ShapeKind;
    matches!(
        shape.kind,
        ShapeKind::Rectangle | ShapeKind::Ellipse | ShapeKind::Image
    )
}
