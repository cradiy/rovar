use crate::Backend;
use anyhow::{Result, ensure};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use rovar_core::{
    effects::{Effect, Glow},
    geometry::Rect,
};

pub(super) fn images<B: Backend>(
    defs: &str,
    source: &str,
    rect: Rect,
    effects: &[Effect],
    scale: f32,
    text: bool,
) -> Result<Vec<(Rect, String)>> {
    let glows: Vec<_> = effects
        .iter()
        .filter_map(|e| match e {
            Effect::Glow(g) if g.visible() => Some(g),
            _ => None,
        })
        .collect();
    if glows.is_empty() {
        return Ok(Vec::new());
    }
    let padding = glows.iter().map(|g| g.radius).fold(0., f32::max) + 2.;
    let width = ((rect.width + padding * 2.) * scale).ceil();
    let height = ((rect.height + padding * 2.) * scale).ceil();
    ensure!(
        scale.is_finite()
            && scale > 0.
            && width > 0.
            && height > 0.
            && width <= 16384.
            && height <= 16384.
            && width * height <= 16_000_000.,
        "Contour glow capture exceeds the export size limit"
    );
    let r = Rect {
        x: rect.x - padding,
        y: rect.y - padding,
        width: width / scale,
        height: height / scale,
    };
    let svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{}\" height=\"{}\" viewBox=\"{} {} {} {}\"><defs>{defs}</defs>{source}</svg>",
        r.width, r.height, r.x, r.y, r.width, r.height
    );
    let options = B::options(text)?;
    let pixels = B::render(&svg, [width as u32, height as u32], scale, false, &options)?;
    let pixels = image::load_from_memory(&pixels)?.to_rgba8();
    let mut images = Vec::new();
    for glow in glows {
        let light = rasterize(&pixels, glow, scale);
        let mut bytes = std::io::Cursor::new(Vec::new());
        light.write_to(&mut bytes, image::ImageFormat::Png)?;
        images.push((
            r,
            format!(
                "data:image/png;base64,{}",
                STANDARD.encode(bytes.into_inner())
            ),
        ));
    }
    Ok(images)
}

pub fn rasterize(source: &image::RgbaImage, glow: &Glow, scale: f32) -> image::RgbaImage {
    let distances = rovar_core::effects::glow::distances(
        source.as_raw().as_chunks::<4>().0,
        source.width(),
        glow.threshold,
    );
    image::RgbaImage::from_fn(source.width(), source.height(), |x, y| {
        let alpha = glow.alpha(
            distances[(y * source.width() + x) as usize] / scale,
            1. / scale,
        );
        image::Rgba(
            [glow.color.r, glow.color.g, glow.color.b, alpha].map(|v| (v * 255.).round() as u8),
        )
    })
}
