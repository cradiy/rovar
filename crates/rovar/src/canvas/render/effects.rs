mod cpu;
mod shader;

use super::{Frame, origin, size};
use anyhow::Result;
use rovar_core::{
    effects::{self, Effect, ShadowKind, backdrop::Filter},
    geometry::{Rect, bounds},
};
use solor::{CpuSubtreeFilter, PaintContext};

fn padded(r: Rect, pad: f32) -> Rect {
    Rect {
        x: r.x - pad,
        y: r.y - pad,
        width: r.width + 2. * pad,
        height: r.height + 2. * pad,
    }
}

impl Frame<'_> {
    pub(super) fn effects(
        &self,
        cx: &mut PaintContext<'_>,
        id: usize,
        rect: Rect,
        rotation: f32,
        outset: f32,
        draw: impl Fn(&mut PaintContext<'_>) -> Result<()>,
    ) -> Result<()> {
        let Some(stack) = self.editor.hierarchy.effects.get(&id) else {
            return draw(cx);
        };
        let zoom = self.view.zoom;
        let clip = self
            .scroll
            .nodes
            .get(&id)
            .and_then(|n| n.clip)
            .map_or(self.clip, |rect| {
                self.clip.intersect(super::project(self.view, rect))
            });
        let r = bounds(padded(rect, outset * zoom + 2.), rotation);
        // Each pass captures the artwork alone. A preceding shadow never becomes a caster.
        let shadows = |cx: &mut PaintContext<'_>, kind| -> Result<()> {
            for shadow in stack
                .iter()
                .rev()
                .filter_map(Effect::shadow)
                .filter(|s| s.visible() && s.kind == kind)
            {
                let region = padded(r, shadow.padding() * zoom).intersect(clip);
                if region.is_empty() {
                    continue;
                }
                cx.with_layer(|cx| {
                    draw(cx)?;
                    shader::shadow(shadow, zoom).apply(
                        cx,
                        region,
                        cpu::shadow(shadow.clone(), zoom),
                    )
                })?;
            }
            Ok(())
        };
        let artwork = |cx: &mut PaintContext<'_>| {
            shadows(cx, ShadowKind::Drop)?;
            for effect in stack.iter().rev() {
                if let Effect::Glow(glow) = effect
                    && glow.visible()
                {
                    let region = padded(r, glow.radius * zoom).intersect(clip);
                    if region.is_empty() {
                        continue;
                    }
                    cx.with_layer(|cx| {
                        draw(cx)?;
                        shader::glow(glow, zoom).apply(cx, region, cpu::glow(glow.clone(), zoom))
                    })?;
                }
            }
            draw(cx)?;
            shadows(cx, ShadowKind::Inner)
        };
        let radius = effects::blur_radius(stack) * zoom;
        if radius == 0. {
            return artwork(cx);
        }
        let region = padded(r, effects::padding(stack) * zoom).intersect(clip);
        if region.is_empty() {
            return Ok(());
        }
        cx.with_layer(|cx| {
            artwork(cx)?;
            shader::blur(radius).apply(
                cx,
                region,
                CpuSubtreeFilter::new(move |pixels, area, _| {
                    cpu::blur(pixels, area, radius);
                }),
            )
        })
    }
}

pub(super) fn background(cx: &mut PaintContext<'_>, filter: Filter, clip: Rect) -> Result<()> {
    let region = padded(filter.region.bounds(), filter.radius * 1.5 + 3.);
    let apply = |cx: &mut PaintContext<'_>| {
        shader::background(filter).apply(cx, region, cpu::background(filter, region, clip))
    };
    if let Some(clip) = filter.clip {
        cx.with_clip(origin(clip.origin()), size(clip.width, clip.height), apply)
    } else {
        apply(cx)
    }
}
