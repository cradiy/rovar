use crate::{
    document::Page,
    scene::artboard::{FillMode, LinearGradient},
};
use rovar_core::paint::Rgba;

pub(crate) use rovar_core::paint::{ColorStyle, DEFAULT_STYLE_COLOR, Palette};
/// Materialize referenced colors so renderers and exports use the same values.
/// Removing a definition detaches its uses without changing their appearance.
pub(crate) fn resolve(page: &mut Page, palette: &Palette) {
    visit(page, |reference, color, mode, gradient| {
        if let Some(id) = reference.as_ref() {
            if let Some(style) = palette.get(id) {
                style.apply(color, mode, gradient);
            } else {
                *reference = None;
            }
        }
    });
}

pub(crate) fn resolve_with_baselines(page: &mut Page, palette: &Palette) {
    resolve(page, palette);
    for binding in page.hierarchy.components.values_mut() {
        if let Ok(mut baseline) = serde_json::from_value::<Page>(binding.baseline.clone()) {
            resolve(&mut baseline, palette);
            binding.baseline = serde_json::to_value(baseline).unwrap();
        }
    }
}

pub(crate) fn visit(
    page: &mut Page,
    mut f: impl FnMut(&mut Option<String>, &mut Rgba, &mut FillMode, &mut LinearGradient),
) {
    for board in &mut page.boards {
        for fill in &mut board.fill_layers {
            f(
                &mut fill.color_style,
                &mut fill.color,
                &mut fill.fill_mode,
                &mut fill.gradient,
            );
        }
        f(
            &mut board.color_style,
            &mut board.color,
            &mut board.fill_mode,
            &mut board.gradient,
        );
    }
    for shape in &mut page.shapes {
        for fill in &mut shape.fill_layers {
            f(
                &mut fill.color_style,
                &mut fill.color,
                &mut fill.fill_mode,
                &mut fill.gradient,
            );
        }
        for stroke in &mut shape.stroke_layers {
            f(
                &mut stroke.color_style,
                &mut stroke.color,
                &mut stroke.fill_mode,
                &mut stroke.gradient,
            );
        }
        f(
            &mut shape.color_style,
            &mut shape.color,
            &mut shape.fill_mode,
            &mut shape.gradient,
        );
        f(
            &mut shape.stroke.color_style,
            &mut shape.stroke.color,
            &mut shape.stroke.fill_mode,
            &mut shape.stroke.gradient,
        );
    }
    for text in &mut page.texts {
        for style in std::iter::once(&mut text.styles.default)
            .chain(text.styles.runs.iter_mut().map(|r| &mut r.style))
        {
            f(
                &mut style.color_style,
                &mut style.color,
                &mut style.fill_mode,
                &mut style.gradient,
            );
        }
    }
}
