use crate::document::AssetSource;
#[cfg(not(target_family = "wasm"))]
use anyhow::ensure;
use anyhow::{Context, Result};
pub(crate) use rovar_export::Output;
#[cfg(test)]
pub(crate) use rovar_export::glow;
pub(crate) type Scene<'a> = rovar_export::Scene<'a, Host>;
pub(crate) struct Host;
impl rovar_export::Backend for Host {
    type Source = crate::asset::Source;
    type Content = crate::asset::AssetContent;
    type Options = super::raster::Options;
    type Run = String;
    fn glyphs(
        fragment: &rovar_core::text::layout::TextFragment,
    ) -> Result<rovar_export::Glyphs<'_>> {
        Ok(rovar_export::Glyphs::Text {
            family: crate::platform::render_font_family(&fragment.style.family.clone().into())
                .to_string(),
            text: &fragment.text,
        })
    }
    fn options(with_text: bool) -> Result<Self::Options> {
        render_options(with_text)
    }
    fn render(
        svg: &str,
        size: [u32; 2],
        scale: f32,
        vector: bool,
        options: &Self::Options,
    ) -> Result<Vec<u8>> {
        super::raster::render(svg, size, scale, false, vector, options)
    }
    fn image_uri(source: &AssetSource, output: Output) -> Result<String> {
        let asset = crate::asset::FileAsset::from_cached(
            source.name.clone().into(),
            source.path.clone(),
            source.hash.clone(),
        )?;
        if let Some(crate::asset::AssetContent::Svg(svg)) = asset.content() {
            return Ok(svg.uri.clone());
        }
        let Some(crate::asset::AssetContent::Image(image)) = asset.content() else {
            anyhow::bail!("Expected an image");
        };
        let mut rgba = image.as_bytes(0).context("Missing image pixels")?.to_vec();
        for pixel in rgba.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
        output.bitmap_uri(asset.width, asset.height, rgba)
    }
}
#[cfg(target_family = "wasm")]
pub(crate) fn render_options(_: bool) -> Result<crate::render::raster::Options> {
    Ok(crate::render::raster::Options)
}

#[cfg(not(target_family = "wasm"))]
pub(crate) fn render_options(with_text: bool) -> Result<crate::render::raster::Options> {
    let mut options = resvg::usvg::Options::default();
    if with_text {
        let db = options.fontdb_mut();
        db.load_system_fonts();
        // Resolve the platform's fallback instead of usvg's hard-coded Times New Roman.
        let fallback = font_kit::source::SystemSource::new()
            .select_best_match(
                &[font_kit::family_name::FamilyName::SansSerif],
                &font_kit::properties::Properties::new(),
            )?
            .load()?
            .family_name();
        db.set_serif_family(fallback.clone());
        db.set_sans_serif_family(fallback);
        ensure!(
            db.query(&resvg::usvg::fontdb::Query {
                families: &[resvg::usvg::fontdb::Family::SansSerif],
                ..Default::default()
            })
            .is_some(),
            "No export font available"
        );
    }
    Ok(options)
}
