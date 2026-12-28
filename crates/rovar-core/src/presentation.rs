//! Prototype triggers and destinations. Frame handles are page-local; variant IDs are stable.
mod actions;
pub use actions::SceneChanges;
pub mod connections;
pub mod paint;
pub mod property;
pub mod scroll;

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub enum Trigger {
    #[default]
    Click,
    Hover,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
#[serde(bound(serialize = "", deserialize = ""))]
pub enum Action<A> {
    Multiple {
        actions: Vec<Action<A>>,
    },
    SetProperty {
        target: usize,
        property: property::Property<A>,
    },
    Navigate {
        target: usize,
    },
    OpenOverlay {
        target: usize,
        #[serde(default)]
        settings: OverlaySettings,
    },
    CloseOverlay,
    Back,
    ScrollTo {
        target: usize,
    },
    ChangeVariant {
        target: uuid::Uuid,
    },
    Media {
        target: usize,
        command: MediaCommand,
    },
}

impl<A: Clone> Action<A> {
    pub fn steps(&self) -> &[Self] {
        match self {
            Self::Multiple { actions } => actions,
            _ => std::slice::from_ref(self),
        }
    }

    pub fn steps_mut(&mut self) -> &mut [Self] {
        match self {
            Self::Multiple { actions } => actions,
            _ => std::slice::from_mut(self),
        }
    }

    pub fn into_steps(self) -> Vec<Self> {
        match self {
            Self::Multiple { actions } => actions,
            action => vec![action],
        }
    }

    pub fn from_steps(mut actions: Vec<Self>) -> Option<Self> {
        match actions.len() {
            0 => None,
            1 => actions.pop(),
            _ => Some(Self::Multiple { actions }),
        }
    }

    pub fn remap(&self, mut map: impl FnMut(usize) -> Option<usize>) -> Option<Self> {
        self.remap_inner(&mut map)
    }

    fn remap_inner(&self, map: &mut dyn FnMut(usize) -> Option<usize>) -> Option<Self> {
        match self.clone() {
            Self::Multiple { actions } => Self::from_steps(
                actions
                    .iter()
                    .filter_map(|action| action.remap_inner(map))
                    .collect(),
            ),
            Self::SetProperty { target, property } => property
                .valid()
                .then_some(())
                .and_then(|_| map(target))
                .map(|target| Self::SetProperty { target, property }),
            Self::Navigate { target } => map(target).map(|target| Self::Navigate { target }),
            Self::ScrollTo { target } => map(target).map(|target| Self::ScrollTo { target }),
            Self::OpenOverlay { target, settings } => {
                map(target).map(|target| Self::OpenOverlay { target, settings })
            }
            Self::CloseOverlay => Some(self.clone()),
            Self::Back => Some(Self::Back),
            Self::ChangeVariant { target } => (!target.is_nil()).then(|| self.clone()),
            Self::Media { target, command } => command
                .valid()
                .then_some(())
                .and_then(|_| map(target))
                .map(|target| Self::Media { target, command }),
        }
    }
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(any(unix, windows), derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum ScrollAxis {
    #[default]
    None,
    Vertical,
    Horizontal,
    Both,
}

impl ScrollAxis {
    pub fn is_none(&self) -> bool {
        *self == Self::None
    }
    pub fn horizontal(self) -> bool {
        matches!(self, Self::Horizontal | Self::Both)
    }
    pub fn vertical(self) -> bool {
        matches!(self, Self::Vertical | Self::Both)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum MediaCommand {
    Play,
    Pause,
    Toggle,
    Restart,
    SeekBy { seconds: i32 },
    SeekTo { seconds: u32 },
    Rate { percent: u16 },
    Volume { percent: u8 },
    Mute,
    Unmute,
}

impl MediaCommand {
    pub const CHOICES: [Self; 11] = [
        Self::Play,
        Self::Pause,
        Self::Toggle,
        Self::Restart,
        Self::SeekBy { seconds: 10 },
        Self::SeekBy { seconds: -10 },
        Self::SeekTo { seconds: 0 },
        Self::Rate { percent: 150 },
        Self::Volume { percent: 50 },
        Self::Mute,
        Self::Unmute,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Play => "prototype-media-play",
            Self::Pause => "prototype-media-pause",
            Self::Toggle => "prototype-media-toggle",
            Self::Restart => "prototype-media-restart",
            Self::SeekBy { seconds } if seconds < 0 => "prototype-media-rewind",
            Self::SeekBy { .. } => "prototype-media-forward",
            Self::SeekTo { .. } => "prototype-media-seek",
            Self::Rate { .. } => "prototype-media-rate",
            Self::Volume { .. } => "prototype-media-volume",
            Self::Mute => "prototype-media-mute",
            Self::Unmute => "prototype-media-unmute",
        }
    }

    pub fn parameter(self) -> Option<MediaParameter> {
        let (label, value, min, max, step) = match self {
            Self::SeekBy { seconds } => (
                "prototype-media-seconds",
                f64::from(seconds).abs(),
                1.,
                86400.,
                1.,
            ),
            Self::SeekTo { seconds } => {
                ("prototype-media-time", f64::from(seconds), 0., 86400., 1.)
            }
            Self::Rate { percent } => (
                "prototype-media-speed",
                f64::from(percent) / 100.,
                0.25,
                4.,
                0.01,
            ),
            Self::Volume { percent } => ("prototype-media-level", f64::from(percent), 0., 100., 1.),
            _ => return None,
        };
        Some(MediaParameter {
            label,
            value,
            min,
            max,
            step,
        })
    }

    pub fn with_parameter(self, value: f64) -> Option<Self> {
        let parameter = self.parameter()?;
        if !(parameter.min..=parameter.max).contains(&value) {
            return None;
        }
        Some(match self {
            Self::SeekBy { seconds } => Self::SeekBy {
                seconds: value.round() as i32 * if seconds < 0 { -1 } else { 1 },
            },
            Self::SeekTo { .. } => Self::SeekTo {
                seconds: value.round() as u32,
            },
            Self::Rate { .. } => Self::Rate {
                percent: (value * 100.).round() as u16,
            },
            Self::Volume { .. } => Self::Volume {
                percent: value.round() as u8,
            },
            _ => return None,
        })
    }

    pub fn supports(self, kind: super::shape::ShapeKind) -> bool {
        self.valid()
            && kind.is_playable()
            && !(kind == super::shape::ShapeKind::Audio && matches!(self, Self::Rate { .. }))
    }
    pub fn valid(self) -> bool {
        match self {
            Self::Rate { percent } => (25..=400).contains(&percent),
            Self::Volume { percent } => percent <= 100,
            _ => true,
        }
    }
}

pub struct MediaParameter {
    pub label: &'static str,
    pub value: f64,
    pub min: f64,
    pub max: f64,
    pub step: f64,
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OverlayPosition {
    #[default]
    Center,
    Bottom,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct OverlaySettings {
    pub position: OverlayPosition,
    pub backdrop: bool,
    pub dismiss_outside: bool,
}

impl Default for OverlaySettings {
    fn default() -> Self {
        Self {
            position: OverlayPosition::Center,
            backdrop: true,
            dismiss_outside: true,
        }
    }
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum HoverExit {
    #[default]
    Restore,
    Keep,
    ChangeVariant {
        target: uuid::Uuid,
    },
}

impl HoverExit {
    pub fn is_default(&self) -> bool {
        *self == Self::Restore
    }
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(any(unix, windows), derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum WipeDirection {
    Left,
    #[default]
    Right,
    Up,
    Down,
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(any(unix, windows), derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum Easing {
    Linear,
    EaseIn,
    EaseOut,
    #[default]
    EaseInOut,
}

impl Easing {
    pub fn is_default(&self) -> bool {
        *self == Self::EaseInOut
    }
    pub fn sample(self, progress: f32) -> f32 {
        let t = progress.clamp(0., 1.);
        match self {
            Self::Linear => t,
            Self::EaseIn => t * t * t,
            Self::EaseOut => 1. - (1. - t).powi(3),
            Self::EaseInOut => t * t * (3. - 2. * t),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(any(unix, windows), derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum TransitionEffect {
    Slide,
    Push,
    ZoomIn,
    ZoomOut,
    Rotate,
    Flip,
    Iris,
    Blinds,
    Pixelate,
    Noise,
}

impl TransitionEffect {
    pub fn directional(self) -> bool {
        matches!(self, Self::Slide | Self::Push | Self::Flip | Self::Blinds)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Slide => "prototype-slide",
            Self::Push => "prototype-push",
            Self::ZoomIn => "prototype-zoom-in",
            Self::ZoomOut => "prototype-zoom-out",
            Self::Rotate => "prototype-rotate",
            Self::Flip => "prototype-flip",
            Self::Iris => "prototype-iris",
            Self::Blinds => "prototype-blinds",
            Self::Pixelate => "prototype-pixelate",
            Self::Noise => "prototype-noise",
        }
    }
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Transition {
    #[default]
    Instant,
    Dissolve {
        duration_ms: u16,
        #[serde(default, skip_serializing_if = "Easing::is_default")]
        easing: Easing,
    },
    Blur {
        duration_ms: u16,
        #[serde(default, skip_serializing_if = "Easing::is_default")]
        easing: Easing,
    },
    Wipe {
        direction: WipeDirection,
        duration_ms: u16,
        #[serde(default, skip_serializing_if = "Easing::is_default")]
        easing: Easing,
    },
    Effect {
        effect: TransitionEffect,
        #[serde(default)]
        direction: WipeDirection,
        duration_ms: u16,
        #[serde(default, skip_serializing_if = "Easing::is_default")]
        easing: Easing,
    },
}

impl Transition {
    pub const DURATION_MS: std::ops::RangeInclusive<u16> = 50..=2000;

    pub fn effect(effect: TransitionEffect, duration_ms: u16) -> Self {
        Self::Effect {
            effect,
            direction: WipeDirection::default(),
            duration_ms,
            easing: Easing::default(),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Instant => "prototype-instant",
            Self::Dissolve { .. } => "prototype-dissolve",
            Self::Blur { .. } => "prototype-blur",
            Self::Wipe { .. } => "prototype-wipe",
            Self::Effect { effect, .. } => effect.label(),
        }
    }

    pub fn direction(self) -> Option<WipeDirection> {
        match self {
            Self::Wipe { direction, .. } => Some(direction),
            Self::Effect {
                effect, direction, ..
            } if effect.directional() => Some(direction),
            _ => None,
        }
    }

    pub fn with_direction(mut self, value: WipeDirection) -> Self {
        match &mut self {
            Self::Wipe { direction, .. } | Self::Effect { direction, .. } => *direction = value,
            _ => (),
        }
        self
    }
    pub fn dissolve(duration_ms: u16) -> Self {
        Self::Dissolve {
            duration_ms,
            easing: Easing::default(),
        }
    }
    pub fn blur(duration_ms: u16) -> Self {
        Self::Blur {
            duration_ms,
            easing: Easing::default(),
        }
    }
    pub fn wipe(direction: WipeDirection, duration_ms: u16) -> Self {
        Self::Wipe {
            direction,
            duration_ms,
            easing: Easing::default(),
        }
    }

    pub fn easing(self) -> Easing {
        match self {
            Self::Instant => Easing::default(),
            Self::Dissolve { easing, .. }
            | Self::Blur { easing, .. }
            | Self::Wipe { easing, .. }
            | Self::Effect { easing, .. } => easing,
        }
    }

    pub fn with_easing(mut self, value: Easing) -> Self {
        match &mut self {
            Self::Instant => (),
            Self::Dissolve { easing, .. }
            | Self::Blur { easing, .. }
            | Self::Wipe { easing, .. }
            | Self::Effect { easing, .. } => *easing = value,
        }
        self
    }
    pub fn is_default(&self) -> bool {
        *self == Self::Instant
    }

    pub fn valid(self) -> bool {
        self.duration_ms()
            .is_none_or(|duration| Self::DURATION_MS.contains(&duration))
    }

    pub fn duration_ms(self) -> Option<u16> {
        match self {
            Self::Instant => None,
            Self::Dissolve { duration_ms, .. }
            | Self::Blur { duration_ms, .. }
            | Self::Wipe { duration_ms, .. }
            | Self::Effect { duration_ms, .. } => Some(duration_ms),
        }
    }

    pub fn with_duration(self, duration_ms: u16) -> Self {
        match self {
            Self::Instant => Self::Instant,
            Self::Dissolve { easing, .. } => Self::Dissolve {
                duration_ms,
                easing,
            },
            Self::Blur { easing, .. } => Self::Blur {
                duration_ms,
                easing,
            },
            Self::Wipe {
                direction, easing, ..
            } => Self::Wipe {
                direction,
                duration_ms,
                easing,
            },
            Self::Effect {
                effect,
                direction,
                easing,
                ..
            } => Self::Effect {
                effect,
                direction,
                duration_ms,
                easing,
            },
        }
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(bound(serialize = "", deserialize = ""))]
pub struct Interaction<A> {
    #[serde(default, skip_serializing_if = "ScrollAxis::is_none")]
    pub scroll: ScrollAxis,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fixed: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pass_through: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub click: Option<Action<A>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hover: Option<Action<A>>,
    #[serde(default, skip_serializing_if = "HoverExit::is_default")]
    pub hover_exit: HoverExit,
    #[serde(default, skip_serializing_if = "Transition::is_default")]
    pub click_transition: Transition,
    #[serde(default, skip_serializing_if = "Transition::is_default")]
    pub hover_transition: Transition,
}
impl<A> Default for Interaction<A> {
    fn default() -> Self {
        Self {
            scroll: Default::default(),
            fixed: Default::default(),
            pass_through: Default::default(),
            click: Default::default(),
            hover: Default::default(),
            hover_exit: Default::default(),
            click_transition: Default::default(),
            hover_transition: Default::default(),
        }
    }
}

impl<A: Clone> Interaction<A> {
    pub fn action(&self, trigger: Trigger) -> Option<&Action<A>> {
        match trigger {
            Trigger::Click => self.click.as_ref(),
            Trigger::Hover => self.hover.as_ref(),
        }
    }
    pub fn get(&self, trigger: Trigger) -> Option<Action<A>> {
        self.action(trigger).cloned()
    }
    pub fn set(&mut self, trigger: Trigger, action: Option<Action<A>>) {
        let empty = action.is_none();
        match trigger {
            Trigger::Click => self.click = action,
            Trigger::Hover => self.hover = action,
        }
        if empty {
            self.set_transition(trigger, Transition::Instant);
        }
    }
    pub fn transition(&self, trigger: Trigger) -> Transition {
        match trigger {
            Trigger::Click => self.click_transition,
            Trigger::Hover => self.hover_transition,
        }
    }
    pub fn set_transition(&mut self, trigger: Trigger, transition: Transition) {
        match trigger {
            Trigger::Click => self.click_transition = transition,
            Trigger::Hover => self.hover_transition = transition,
        }
    }
    pub fn is_empty(&self) -> bool {
        self.click.is_none()
            && self.hover.is_none()
            && self.scroll.is_none()
            && !self.fixed
            && !self.pass_through
    }
    pub fn remap(&self, mut map: impl FnMut(usize) -> Option<usize>) -> Option<Self> {
        let value = Self {
            click: self.click.as_ref().and_then(|a| a.remap(&mut map)),
            hover: self.hover.as_ref().and_then(|a| a.remap(&mut map)),
            ..self.clone()
        };
        (!value.is_empty()).then_some(value)
    }
}
