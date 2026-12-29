use super::{ManagedImage, Source};
use anyhow::Result;
use gpui::RenderImage;
use std::sync::Arc;

pub(super) fn load(source: &Source) -> Result<Option<Arc<ManagedImage>>> {
    rovar_core::asset::audio_cover(source.open()?, decode)
}

fn decode(bytes: &[u8]) -> Result<Arc<ManagedImage>> {
    use image::ImageDecoder;
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(64 * 1024 * 1024);
    reader.limits(limits);
    let mut decoder = reader.into_decoder()?;
    let orientation = decoder.orientation()?;
    let mut decoded = image::DynamicImage::from_decoder(decoder)?;
    decoded.apply_orientation(orientation);
    let mut pixels = decoded.thumbnail(512, 512).into_rgba8();
    for pixel in pixels.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Ok(ManagedImage::new(Arc::new(RenderImage::new(vec![
        image::Frame::new(pixels),
    ]))))
}
