use super::{TextStyle, VerticalAlign};
use crate::scene::artboard::{FillMode, LinearGradient};
use crate::scene::property::TextProperty;
use gpui::{SharedString, TextAlign};
use rovar_core::paint::Rgba;
pub(crate) use rovar_core::text::paragraph_range;

#[derive(Clone, Debug)]
pub(crate) enum StyleChange {
    ColorStyle(Option<String>, crate::scene::color_styles::ColorStyle),
    DetachColorStyle,
    Family(SharedString),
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

impl rovar_core::text::StyleChange<TextStyle> for StyleChange {
    fn apply(&self, style: &mut TextStyle) {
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

#[derive(Clone, Copy)]
pub(crate) enum TextFormat {
    Bold,
    Italic,
    Underline,
    Strikethrough,
}

impl TextFormat {
    pub fn for_keystroke(key: &gpui::Keystroke) -> Option<Self> {
        if !key.modifiers.secondary() || key.modifiers.shift || key.modifiers.alt {
            return None;
        }
        match key.key.as_str() {
            "b" => Some(Self::Bold),
            "i" => Some(Self::Italic),
            "u" => Some(Self::Underline),
            _ => None,
        }
    }

    pub fn enabled(self, style: &TextStyle) -> bool {
        match self {
            Self::Bold => style.weight >= 700.,
            Self::Italic => style.italic,
            Self::Underline => style.underline,
            Self::Strikethrough => style.strikethrough,
        }
    }

    pub fn change(self, enabled: bool) -> StyleChange {
        match self {
            Self::Bold => StyleChange::Weight(if enabled { 700. } else { 400. }),
            Self::Italic => StyleChange::Italic(enabled),
            Self::Underline => StyleChange::Underline(enabled),
            Self::Strikethrough => StyleChange::Strikethrough(enabled),
        }
    }
}

pub(crate) type StyledText = rovar_core::text::StyledText<TextStyle>;
#[cfg(test)]
pub(crate) type StyleRun = rovar_core::text::StyleRun<TextStyle>;
