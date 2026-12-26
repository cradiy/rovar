use super::TextStyle;
#[cfg(test)]
pub(crate) use rovar_core::text::StyleRun;
pub(crate) use rovar_core::text::{StyleChange, StyledText, paragraph_range};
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
