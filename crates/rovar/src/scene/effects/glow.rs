use super::{Effect, Glow};
use gpui::{Bounds, EffectShader, EffectUniforms, Pixels, SubtreeEffectPass, Window, px};
pub use rovar_core::effects::glow::padding;
#[cfg(test)]
mod tests;
fn pass(glow: &Glow, scale: f32) -> SubtreeEffectPass {
    SubtreeEffectPass {
        shader: gpui_effects::subtree_identity_shader(),
        uniforms: EffectUniforms::new()
            .with_slot(0, [glow.color.r, glow.color.g, glow.color.b, glow.color.a])
            .with_slot(1, [glow.radius * scale, glow.edge_width * scale, 0., 0.])
            .with_slot(2, [glow.intensity, 0., 0., 0.]),
        distance_field: Some(gpui::SubtreeDistanceFieldPass {
            composite: EffectShader::wgsl_two_images(include_str!("glow.wgsl")),
            threshold: glow.threshold,
        }),
        time: 0.,
        images: Default::default(),
        bloom: None,
        feedback: None,
        particles: None,
        particle_transition: None,
    }
}

pub fn paint(
    bounds: Bounds<Pixels>,
    effects: &[Effect],
    zoom: f32,
    window: &mut Window,
    mut source: impl FnMut(&mut Window),
) {
    if !window.supports_subtree_effects() {
        return;
    }
    for effect in effects.iter().rev() {
        if let Effect::Glow(g) = effect
            && g.visible()
        {
            let pass = pass(g, zoom * window.raster_scale_factor());
            window.with_subtree_effect_chain(
                bounds.dilate(px((g.radius + 2.) * zoom)),
                &[pass],
                1.,
                &mut source,
            );
        }
    }
}
