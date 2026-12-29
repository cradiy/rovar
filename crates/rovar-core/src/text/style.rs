use super::VerticalAlign;
use crate::{
    paint::{ColorStyle, FillMode, LinearGradient, Rgba},
    property::TextProperty,
};
use std::sync::Arc;

pub const SYSTEM_FONT: &str = ".SystemUIFont";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum TextAlign {
    #[default]
    Left,
    Center,
    Right,
}

#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct TextStyle {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color_style: Option<String>,
    pub family: Arc<str>,
    pub weight: f32,
    #[serde(default)]
    pub italic: bool,
    #[serde(default)]
    pub underline: bool,
    #[serde(default)]
    pub strikethrough: bool,
    pub size: f32,
    pub line_height: f32,
    pub spacing: f32,
    pub color: Rgba,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<Rgba>,
    pub align: TextAlign,
    pub vertical_align: VerticalAlign,
    pub fill_mode: FillMode,
    pub gradient: LinearGradient,
}

impl Default for TextStyle {
    fn default() -> Self {
        let mut gradient = LinearGradient::default();
        gradient.stop_mut(0).unwrap().color = crate::paint::rgb(0x20232b);
        Self {
            family: SYSTEM_FONT.into(),
            color_style: None,
            weight: 400.,
            italic: false,
            underline: false,
            strikethrough: false,
            size: 24.,
            line_height: 1.5,
            spacing: 0.,
            color: crate::paint::rgb(0x20232b),
            background: None,
            align: TextAlign::Left,
            vertical_align: VerticalAlign::Baseline,
            fill_mode: FillMode::Solid,
            gradient,
        }
    }
}
impl TextStyle {
    pub fn color_change(&self, color: Rgba, stop: usize, alpha_only: bool) -> StyleChange {
        if self.fill_mode == FillMode::Linear {
            let mut gradient = self.gradient.clone();
            let id = gradient.stop(stop).map_or(gradient.stops()[0].id, |s| s.id);
            let target = &mut gradient.stop_mut(id).unwrap().color;
            if alpha_only {
                target.a = color.a;
            } else {
                *target = Rgba {
                    a: target.a,
                    ..color
                };
            }
            StyleChange::Gradient(gradient)
        } else if alpha_only {
            StyleChange::Opacity(color.a)
        } else {
            StyleChange::Color(color)
        }
    }

    pub fn editable_color(&self, stop: usize) -> Rgba {
        if self.fill_mode == FillMode::Linear {
            self.gradient
                .stop(stop)
                .unwrap_or(&self.gradient.stops()[0])
                .color
        } else {
            self.color
        }
    }
}

#[derive(Clone, Debug)]
pub enum StyleChange {
    ColorStyle(Option<String>, ColorStyle),
    DetachColorStyle,
    Family(Arc<str>),
    Weight(f32),
    Italic(bool),
    Underline(bool),
    Strikethrough(bool),
    Size(f32),
    Color(Rgba),
    Opacity(f32),
    Background(Option<Rgba>),
    BackgroundColor(Rgba),
    BackgroundOpacity(f32),
    LineHeight(f32),
    Spacing(f32),
    Align(TextAlign),
    VerticalAlign(VerticalAlign),
    FillMode(FillMode),
    Gradient(LinearGradient),
}

impl StyleChange {
    pub fn is_paragraph(&self) -> bool {
        matches!(self, Self::LineHeight(_) | Self::Align(_))
    }
    pub fn key(&self) -> TextProperty {
        match self {
            Self::ColorStyle(..) | Self::DetachColorStyle => TextProperty::Color,
            Self::Family(_) => TextProperty::Family,
            Self::Color(_) => TextProperty::Color,
            Self::Opacity(_) => TextProperty::Opacity,
            Self::Background(_) | Self::BackgroundColor(_) => TextProperty::BackgroundColor,
            Self::BackgroundOpacity(_) => TextProperty::BackgroundOpacity,
            Self::Size(_) => TextProperty::Size,
            Self::LineHeight(_) => TextProperty::LineHeight,
            Self::Spacing(_) => TextProperty::Spacing,
            Self::Weight(_) => TextProperty::Weight,
            Self::Italic(_) => TextProperty::Italic,
            Self::Underline(_) => TextProperty::Underline,
            Self::Strikethrough(_) => TextProperty::Strikethrough,
            Self::Align(_) => TextProperty::Align,
            Self::FillMode(_) => TextProperty::FillMode,
            Self::Gradient(_) => TextProperty::Gradient,
            Self::VerticalAlign(_) => TextProperty::VerticalAlign,
        }
    }
}

impl StyleChange {
    pub(super) fn apply(&self, style: &mut TextStyle) {
        if matches!(
            self,
            Self::Color(_) | Self::Opacity(_) | Self::FillMode(_) | Self::Gradient(_)
        ) {
            style.color_style = None;
        }
        match self {
            Self::ColorStyle(id, value) => {
                style.color_style = id.clone();
                value.apply(&mut style.color, &mut style.fill_mode, &mut style.gradient);
            }
            Self::DetachColorStyle => style.color_style = None,
            Self::Family(value) => style.family = value.clone(),
            Self::Weight(value) => style.weight = *value,
            Self::Italic(value) => style.italic = *value,
            Self::Underline(value) => style.underline = *value,
            Self::Strikethrough(value) => style.strikethrough = *value,
            Self::Size(value) => style.size = *value,
            Self::Opacity(value) => style.color.a = *value,
            Self::Background(value) => style.background = *value,
            Self::BackgroundColor(value) => {
                let color = style.background.get_or_insert(*value);
                color.r = value.r;
                color.g = value.g;
                color.b = value.b;
            }
            Self::BackgroundOpacity(value) => {
                if let Some(color) = &mut style.background {
                    color.a = *value;
                }
            }
            Self::Color(value) => {
                style.color.r = value.r;
                style.color.g = value.g;
                style.color.b = value.b;
            }
            Self::LineHeight(value) => style.line_height = *value,
            Self::Spacing(value) => style.spacing = *value,
            Self::Align(value) => style.align = *value,
            Self::VerticalAlign(value) => style.vertical_align = *value,
            Self::FillMode(value) => style.fill_mode = *value,
            Self::Gradient(value) => style.gradient = value.clone(),
        }
    }
}

impl TextStyle {
    pub fn same_property(&self, other: &Self, property: TextProperty) -> bool {
        match property {
            TextProperty::Family => self.family == other.family,
            TextProperty::Color => {
                self.color.r == other.color.r
                    && self.color.g == other.color.g
                    && self.color.b == other.color.b
            }
            TextProperty::Opacity => self.color.a == other.color.a,
            TextProperty::BackgroundColor => {
                self.background.map(|c| (c.r, c.g, c.b))
                    == other.background.map(|c| (c.r, c.g, c.b))
            }
            TextProperty::BackgroundOpacity => {
                self.background.map(|c| c.a) == other.background.map(|c| c.a)
            }
            TextProperty::Size => self.size == other.size,
            TextProperty::LineHeight => self.line_height == other.line_height,
            TextProperty::Spacing => self.spacing == other.spacing,
            TextProperty::Weight => self.weight == other.weight,
            TextProperty::Italic => self.italic == other.italic,
            TextProperty::Underline => self.underline == other.underline,
            TextProperty::Strikethrough => self.strikethrough == other.strikethrough,
            TextProperty::Align => self.align == other.align,
            TextProperty::FillMode => self.fill_mode == other.fill_mode,
            TextProperty::Gradient => self.gradient == other.gradient,
            TextProperty::VerticalAlign => self.vertical_align == other.vertical_align,
        }
    }
}
