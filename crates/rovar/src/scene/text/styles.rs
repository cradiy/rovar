#[cfg(test)]
pub(crate) use rovar_core::text::StyleRun;
use rovar_core::text::TextFormat;
pub(crate) use rovar_core::text::{StyleChange, StyledText};
pub fn for_keystroke(key: &gpui::Keystroke) -> Option<TextFormat> {
    if !key.modifiers.secondary() || key.modifiers.shift || key.modifiers.alt {
        return None;
    }
    match key.key.as_str() {
        "b" => Some(TextFormat::Bold),
        "i" => Some(TextFormat::Italic),
        "u" => Some(TextFormat::Underline),
        _ => None,
    }
}
