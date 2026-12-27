use crate::i18n::t;
use crate::svg;
use anyhow::{Context, Result, bail};
use gpui::{RenderImage, SurfaceFrame};
use gpui_media::{MediaSource, VideoFrameExtractor, VideoSurface};
#[cfg(target_family = "wasm")]
use rovar_core::asset::CacheSource;
use rovar_core::asset::{Decode, kind};
use rovar_core::shape::ShapeKind;
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

mod audio_cover;
mod managed_image;
mod source;
pub(crate) use managed_image::ManagedImage;
pub(crate) use source::Source;

pub(crate) enum AssetContent {
    Image(Arc<ManagedImage>),
    Svg(svg::SvgAsset),
    Video(Arc<SurfaceFrame>),
    Audio(Option<Arc<ManagedImage>>),
}

pub(crate) type FileAsset = rovar_core::asset::FileAsset<Source, AssetContent>;
pub(crate) async fn load_async(
    path: PathBuf,
    executor: &gpui::BackgroundExecutor,
) -> Result<Arc<FileAsset>> {
    #[cfg(not(target_family = "wasm"))]
    {
        executor.spawn(async move { FileAsset::load(path) }).await
    }
    #[cfg(target_family = "wasm")]
    {
        let _ = executor;
        let kind = kind(&path);
        if kind != ShapeKind::Video {
            if kind == ShapeKind::Svg {
                crate::render::raster::prepare().await?;
            }
            return FileAsset::load(path);
        }
        let (source, hash) = Source::cache(&path)?;
        let decoded = decode_video(&source).await?;
        Ok(FileAsset::decoded(path, source, hash, decoded))
    }
}
pub(crate) async fn ensure_decoded_async(
    asset: Arc<FileAsset>,
    executor: &gpui::BackgroundExecutor,
) -> Result<()> {
    #[cfg(not(target_family = "wasm"))]
    {
        executor.spawn(async move { asset.ensure_decoded() }).await
    }
    #[cfg(target_family = "wasm")]
    {
        let _ = executor;
        let kind = asset.kind();
        if kind != ShapeKind::Video {
            if kind == ShapeKind::Svg {
                crate::render::raster::prepare().await?;
            }
            return asset.ensure_decoded();
        }
        if asset.is_pending() {
            return asset.finish_decode(decode_video(&asset.source).await);
        }
        asset.ensure_decoded()
    }
}
#[cfg(target_family = "wasm")]
async fn decode_video(source: &Source) -> Result<(u32, u32, AssetContent)> {
    gpui_media_backend::SystemBackend::initialize()?;
    let frame = VideoFrameExtractor::new(
        source.media_source()?,
        Arc::new(gpui_media_backend::SystemBackend),
    )?
    .initial_frame()
    .await?;
    let size = frame.display_size();
    Ok((
        size.width.try_into()?,
        size.height.try_into()?,
        AssetContent::Video(VideoSurface::new().set_frame(&frame)?),
    ))
}

impl Decode<Source> for AssetContent {
    fn decode(
        path: &Path,
        source: &Source,
        _stored_size: Option<[u32; 2]>,
    ) -> Result<(u32, u32, AssetContent)> {
        let kind = kind(path);
        if kind == ShapeKind::Audio {
            source.verify()?;
            return Ok((
                64,
                64,
                AssetContent::Audio(audio_cover::load(source).ok().flatten()),
            ));
        }
        if kind == ShapeKind::Video {
            gpui_media_backend::SystemBackend::initialize()?;
            let cache = source.cached_path()?;
            let frame = VideoFrameExtractor::new(
                MediaSource::from_path(&*cache)?,
                Arc::new(gpui_media_backend::SystemBackend),
            )?
            .initial_frame_blocking()?;
            let size = frame.display_size();
            let poster = VideoSurface::new().set_frame(&frame)?;
            return Ok((
                size.width.try_into()?,
                size.height.try_into()?,
                AssetContent::Video(poster),
            ));
        }
        source.verify()?;
        if kind == ShapeKind::Svg {
            return svg::decode(source);
        }
        let mut reader = image::ImageReader::new(std::io::BufReader::new(source.open()?))
            .with_guessed_format()?;
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(16_384);
        limits.max_image_height = Some(16_384);
        limits.max_alloc = Some(256 * 1024 * 1024);
        reader.limits(limits);
        let mut decoder = reader.into_decoder().context(t("media-supported"))?;
        use image::ImageDecoder;
        let orientation = decoder.orientation()?;
        let mut decoded = image::DynamicImage::from_decoder(decoder)?;
        decoded.apply_orientation(orientation);
        let mut pixels = decoded.into_rgba8();
        let (width, height) = pixels.dimensions();
        if width == 0 || height == 0 {
            bail!("{}", t("image-invalid-size"));
        }
        for p in pixels.pixels_mut() {
            p.0.swap(0, 2);
        }
        Ok((
            width,
            height,
            AssetContent::Image(ManagedImage::new(Arc::new(RenderImage::new(vec![
                image::Frame::new(pixels),
            ])))),
        ))
    }
}
