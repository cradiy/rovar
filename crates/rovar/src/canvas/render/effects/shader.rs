use super::{origin, size};
use rovar_core::{
    effects::{Glow, Shadow, ShadowKind, backdrop::Filter},
    geometry::Rect,
};
use solor::{CpuSubtreeFilter, LayerShader, PaintContext};
use std::sync::Arc;

#[derive(Default)]
pub(super) struct Chain {
    shader: Option<LayerShader>,
    params: [f32; 4],
}

impl Chain {
    fn pass(&mut self, source: impl Into<Arc<str>>, params: [f32; 4]) {
        self.shader = Some(match self.shader.take() {
            Some(shader) => shader.then_with_params(source, params),
            None => {
                self.params = params;
                LayerShader::new(source)
            }
        });
    }

    fn blur(&mut self, diameter: f32) {
        if diameter <= 0. {
            return;
        }
        let sigma = diameter * 0.5;
        let pass: Arc<str> = include_str!("blur.wgsl").into();
        self.pass(pass.clone(), [1., 0., sigma, 0.]);
        let factor = ((sigma / 8.) as u32).clamp(1, 8);
        if factor > 1 {
            self.shader = self.shader.take().map(|s| s.at_downsample(factor));
        }
        self.pass(pass, [0., 1., sigma, 0.]);
    }

    pub(super) fn apply(
        self,
        cx: &mut PaintContext<'_>,
        r: Rect,
        cpu: CpuSubtreeFilter,
    ) -> anyhow::Result<()> {
        cx.backdrop_effect_in_with_cpu(
            origin(r.origin()),
            size(r.width, r.height),
            self.shader.expect("at least one effect pass"),
            self.params,
            cpu,
        )
    }
}

const TINT: &str = "fn compose(uv: vec2f, color: vec4f, size: vec2f) -> vec4f {
    let a = sample_previous(uv).a * color.a;
    return vec4f(color.rgb * a, a);
}";

pub(super) fn blur(radius: f32) -> Chain {
    let mut chain = Chain::default();
    chain.blur(radius);
    chain
}

pub(super) fn shadow(s: &Shadow, zoom: f32) -> Chain {
    let mut chain = Chain::default();
    let inner = s.kind == ShadowKind::Inner;
    if s.spread != 0. {
        let spread = s.spread * zoom * if inner { -1. } else { 1. };
        let pass: Arc<str> = include_str!("spread.wgsl").into();
        chain.pass(pass.clone(), [1., 0., spread, 0.]);
        chain.pass(pass, [0., 1., spread, 0.]);
    }
    chain.blur(s.blur * zoom);
    chain.pass(
        "fn compose(uv: vec2f, p: vec4f, size: vec2f) -> vec4f {
            let a = sample_previous_linear(uv - p.xy / size).a;
            return vec4f(select(a, sample_backdrop(uv).a * (1. - a), p.z > 0.));
        }",
        [s.x * zoom, s.y * zoom, f32::from(inner), 0.],
    );
    chain.pass(TINT, s.color.into());
    chain
}

pub(super) fn glow(g: &Glow, zoom: f32) -> Chain {
    let mut chain = Chain::default();
    let radius = g.radius * zoom;
    let pass: Arc<str> = include_str!("distance.wgsl").into();
    chain.pass(pass.clone(), [0., radius, g.threshold, 0.]);
    // Strides are measured in logical pixels. Step down to a device pixel at high DPI.
    let mut step = (radius.ceil() as u32).next_power_of_two() as f32;
    while step >= 0.25 {
        chain.pass(pass.clone(), [step, radius, 0., 0.]);
        step *= 0.5;
    }
    chain.pass(pass, [-1., radius, g.edge_width * zoom, g.intensity]);
    chain.pass(TINT, g.color.into());
    chain
}

pub(super) fn background(filter: Filter) -> Chain {
    let mut chain = blur(filter.radius);
    let r = filter.region;
    let (w, h) = (r.rect.width, r.rect.height);
    let angle = r.rotation.to_radians();
    let mask: Arc<str> = include_str!("region.wgsl").into();
    if r.ellipse || r.corners.iter().all(|&v| v == r.corners[0]) {
        chain.pass(
            mask,
            [w, h, angle, if r.ellipse { -1. } else { r.corners[0] }],
        );
    } else {
        // Rotate each corner into the upper-left quadrant for the same mask pass.
        for (i, radius) in r.corners.into_iter().enumerate() {
            let (w, h) = if i % 2 == 0 { (w, h) } else { (h, w) };
            chain.pass(
                mask.clone(),
                [
                    -w,
                    h,
                    angle + i as f32 * std::f32::consts::FRAC_PI_2,
                    radius,
                ],
            );
        }
    }
    if filter.opacity < 1. {
        chain.pass(
            "fn compose(uv: vec2f, p: vec4f, size: vec2f) -> vec4f {
            return mix(sample_backdrop(uv), sample_previous(uv), p.x);
        }",
            [filter.opacity, 0., 0., 0.],
        );
    }
    chain
}
