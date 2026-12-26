use super::*;
use crate::scene::property::Property::*;

impl Workspace {
    // Slots belong to persistent UI inputs, not to document properties. Resolve
    // their meaning once at the inspector boundary before editing any object.
    pub(in crate::editor) fn field_property(&self, slot: usize) -> Option<Property> {
        if slot == 18 && self.inspector_action().is_some() {
            return self.action_numeric_property();
        }
        if self.action_paint().is_some() {
            return match slot {
                5 => Some(Color),
                6 => Some(Opacity),
                7 => Some(GradientAngle),
                8 => Some(GradientPosition),
                19 => Some(PointX),
                20 => Some(PointY),
                21 => Some(PointRadius),
                _ => None,
            };
        }
        if slot == 18 {
            return Some(LayerOpacity);
        }
        if !self.multi_selection.is_empty() {
            return match slot {
                1 => Some(X),
                2 => Some(Y),
                3 => Some(Width),
                4 => Some(Height),
                5 => Some(Color),
                6 => Some(Opacity),
                _ => None,
            };
        }
        if self.selected_text.is_none()
            && (self.selected_shape.is_none() || !self.inspector.stroke_editing)
        {
            match slot {
                19 => return Some(PointX),
                20 => return Some(PointY),
                21 => return Some(PointRadius),
                _ => {}
            }
        }
        if self.selected_text.is_some() {
            return match slot {
                1 => Some(X),
                2 => Some(Y),
                3 => Some(Width),
                4 => Some(Height),
                5 => Some(Color),
                6 => Some(Opacity),
                7 => Some(FontSize),
                8 => Some(LineHeight),
                9 => Some(LetterSpacing),
                10 => Some(Property::FontWeight),
                12 => Some(GradientAngle),
                13 => Some(GradientPosition),
                15 => Some(Rotation),
                22 => Some(TextBackgroundColor),
                23 => Some(TextBackgroundOpacity),
                _ => None,
            };
        }
        if let Some(shape) = self.paint_shape() {
            if shape.kind.is_line() {
                match slot {
                    1 => return Some(StartX),
                    2 => return Some(StartY),
                    3 => return Some(EndX),
                    4 => return Some(EndY),
                    _ => {}
                }
            }
            if shape.kind.supports_corners() {
                match slot {
                    9 => return Some(Radius),
                    10 => return Some(Corner(crate::scene::property::Corner::TopLeft)),
                    11 => return Some(Corner(crate::scene::property::Corner::TopRight)),
                    12 => return Some(Corner(crate::scene::property::Corner::BottomRight)),
                    13 => return Some(Corner(crate::scene::property::Corner::BottomLeft)),
                    _ => {}
                }
            }
            match slot {
                9 if shape.kind.is_polygon() => return Some(Vertices),
                10 if shape.kind == ShapeKind::Star => return Some(InnerRadius),
                14 => return Some(StrokeWidth),
                15 => return Some(Rotation),
                16 => return Some(Color),
                17 => return Some(Opacity),
                _ => {}
            }
        }
        match slot {
            0 => Some(Name),
            1 => Some(X),
            2 => Some(Y),
            3 => Some(Width),
            4 => Some(Height),
            5 => Some(Color),
            6 => Some(Opacity),
            7 => Some(GradientAngle),
            8 => Some(GradientPosition),
            15 => Some(Rotation),
            _ => None,
        }
    }
}

pub(super) use rovar_core::property::{apply_board_field as apply_field, apply_shape_field};

pub(super) fn apply_text_field(
    text: &mut TextBox,
    property: Property,
    value: &str,
    stop: usize,
    cx: &mut Context<Workspace>,
) -> bool {
    if matches!(property, Color | TextBackgroundColor) {
        let hex = value.trim().trim_start_matches('#');
        if hex.len() != 6 || !hex.bytes().all(|c| c.is_ascii_hexdigit()) {
            return false;
        }
        let Ok(color) = u32::from_str_radix(hex, 16) else {
            return false;
        };
        text.editor.update(cx, |editor, cx| {
            if property == TextBackgroundColor {
                editor.apply_style(
                    StyleChange::BackgroundColor(rovar_core::paint::rgb(color)),
                    cx,
                );
            } else {
                editor.apply_color(rovar_core::paint::rgb(color), stop, false, cx);
            }
        });
        return true;
    }
    let Ok(value) = value.trim().parse::<f32>() else {
        return false;
    };
    if !value.is_finite() {
        return false;
    }
    match property {
        X if value.abs() <= 1_000_000. => text.rect.x = value,
        Y if value.abs() <= 1_000_000. => text.rect.y = value,
        Width | Height => {
            return editing::set_dimension(
                &mut text.rect,
                property,
                value,
                text.layer.aspect_locked,
            );
        }
        Opacity if (0. ..=100.).contains(&value) => text.editor.update(cx, |editor, cx| {
            let mut color = editor.effective_style().editable_color(stop);
            color.a = value / 100.;
            editor.apply_color(color, stop, true, cx);
        }),
        TextBackgroundOpacity if property.accepts_number(value) => {
            text.editor.update(cx, |editor, cx| {
                editor.apply_style(StyleChange::BackgroundOpacity(value / 100.), cx);
            })
        }
        FontSize if property.accepts_number(value) => text
            .editor
            .update(cx, |e, cx| e.apply_style(StyleChange::Size(value), cx)),
        LineHeight if property.accepts_number(value) => text.editor.update(cx, |e, cx| {
            e.apply_style(StyleChange::LineHeight(value), cx)
        }),
        LetterSpacing if property.accepts_number(value) => text
            .editor
            .update(cx, |e, cx| e.apply_style(StyleChange::Spacing(value), cx)),
        Property::FontWeight if property.accepts_number(value) => text
            .editor
            .update(cx, |e, cx| e.apply_style(StyleChange::Weight(value), cx)),
        GradientAngle if (0. ..=360.).contains(&value) => text.editor.update(cx, |e, cx| {
            let mut gradient = e.effective_style().gradient.clone();
            gradient.angle = value;
            e.apply_style(StyleChange::Gradient(gradient), cx);
        }),
        GradientPosition if (0. ..=100.).contains(&value) => text.editor.update(cx, |e, cx| {
            let mut gradient = e.effective_style().gradient.clone();
            gradient.set_position(stop, value / 100.);
            e.apply_style(StyleChange::Gradient(gradient), cx);
        }),
        _ => return false,
    }
    true
}
