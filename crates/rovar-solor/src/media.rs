mod clip;
mod playback;
mod rotation;
use clip::Clip;
pub use playback::{Playback, Saved, Status};
use std::{
    cell::{OnceCell, RefCell},
    collections::{HashMap, HashSet},
    sync::{Arc, Weak},
};

use crate::{
    canvas::render::{origin, size},
    document::Asset,
};
use anyhow::Result;
use rovar_core::{asset::FileAsset, geometry::Rect, image_fill::ImageFill, shape::ShapeKind};
use rovar_format::BlockHandle;
use solor::{Context, ImageAsset, PaintContext, Signal, SvgAsset, style::ObjectFit};

pub enum Source {
    Block(BlockHandle),
    Imported(Arc<[u8]>),
    #[cfg(not(target_family = "wasm"))]
    Cached(Arc<Clip>),
}

impl Source {
    pub fn reader(&self) -> Result<Box<dyn std::io::Read>> {
        Ok(match self {
            Self::Block(block) => Box::new(block.reader()),
            Self::Imported(bytes) => Box::new(std::io::Cursor::new(bytes.clone())),
            #[cfg(not(target_family = "wasm"))]
            Self::Cached(clip) => Box::new(clip.open()?),
        })
    }

    pub(crate) fn bytes(&self) -> Result<Arc<[u8]>> {
        match self {
            Self::Block(block) => {
                let mut raw = Vec::new();
                block.copy_verified(&mut raw)?;
                Ok(raw.into())
            }
            Self::Imported(bytes) => Ok(bytes.clone()),
            #[cfg(not(target_family = "wasm"))]
            Self::Cached(_) => anyhow::bail!("Playable media is not a bitmap"),
        }
    }
}

pub enum Picture {
    Bitmap(ImageAsset),
    Vector(Arc<[u8]>),
    Media {
        clip: Arc<Clip>,
        poster: Option<ImageAsset>,
    },
}

pub fn unpremultiply(pixels: &mut [u8]) {
    // Solor stores premultiplied RGBA. PNG uses unassociated alpha.
    for pixel in pixels.as_chunks_mut::<4>().0 {
        let alpha = u16::from(pixel[3]);
        if (1..255).contains(&alpha) {
            for channel in &mut pixel[..3] {
                *channel = ((255 * u16::from(*channel) + alpha / 2) / alpha).min(255) as u8;
            }
        }
    }
}

type File = FileAsset<Source, Picture>;

pub async fn choose_image(title: &'static str) -> Result<Option<Asset>> {
    Ok(choose(title, ShapeKind::Image).await?.map(|i| i.asset))
}

pub struct Import {
    pub asset: Asset,
    pub size: [f32; 2],
    pub nodes: Vec<rovar_svg::Node>,
}

impl Import {
    fn material(asset: Asset) -> Self {
        Self {
            size: [asset.width as f32, asset.height as f32],
            asset,
            nodes: Vec::new(),
        }
    }
}

pub async fn choose(title: &'static str, kind: ShapeKind) -> Result<Option<Import>> {
    let extensions = match kind {
        ShapeKind::Svg => &["svg"][..],
        ShapeKind::Video => rovar_core::asset::VIDEO_EXTENSIONS,
        ShapeKind::Audio => rovar_core::asset::AUDIO_EXTENSIONS,
        _ => &["png", "jpeg", "jpg", "webp", "gif", "bmp", "svg"],
    };
    let options = solor_platform::FilePickerOptions::default()
        .title(title)
        .filter(title, extensions.iter().copied());
    match solor_platform::pick_file(options).await? {
        Some(file) if kind.is_playable() => {
            let name = std::path::PathBuf::from(file.name());
            let required = if kind == ShapeKind::Audio {
                "audio-required"
            } else {
                "video-required"
            };
            anyhow::ensure!(
                rovar_core::asset::kind(&name) == kind,
                "{}",
                rovar_i18n::t(required)
            );
            clip::import(file, name)
                .await
                .map(|a| Some(Import::material(a)))
        }
        Some(file) => import_image(file, kind == ShapeKind::Svg).await.map(Some),
        None => Ok(None),
    }
}

async fn import_image(file: solor_io::FileHandle, svg_only: bool) -> Result<Import> {
    let name = std::path::PathBuf::from(file.name());
    let kind = rovar_core::asset::kind(&name);
    anyhow::ensure!(!kind.is_playable(), "{}", rovar_i18n::t("image-required"));
    anyhow::ensure!(
        !svg_only || kind == ShapeKind::Svg,
        "{}",
        rovar_i18n::t("svg-import")
    );
    let bytes = if kind == ShapeKind::Svg {
        file.read_limited(rovar_svg::IMPORT_LIMIT).await?
    } else {
        file.read().await?
    };
    solor_io::run_blocking(move || {
        let bytes: Arc<[u8]> = bytes.into();
        let hash = rovar_core::asset::content_hash(&bytes);
        if kind == ShapeKind::Svg {
            let svg = parse_svg(&bytes)?;
            let asset = File::decoded(
                name,
                Arc::new(Source::Imported(bytes)),
                hash,
                (
                    svg.width,
                    svg.height,
                    Picture::Vector(svg.source.into_bytes().into()),
                ),
            );
            Ok(Import {
                asset,
                size: svg.size,
                nodes: svg.editable.unwrap_or_default(),
            })
        } else {
            File::from_cached(name, Arc::new(Source::Imported(bytes)), hash).map(Import::material)
        }
    })
    .await?
}

pub fn parse_svg(bytes: &[u8]) -> Result<rovar_svg::Svg> {
    let mut options = resvg::usvg::Options::default();
    options.image_href_resolver.resolve_string = Box::new(|_, _| None);
    #[cfg(not(target_family = "wasm"))]
    if bytes.windows(5).any(|w| w == b"<text") {
        options.fontdb_mut().load_system_fonts();
    }
    rovar_svg::parse(bytes, &options).map_err(anyhow::Error::msg)
}

impl rovar_core::asset::Decode<Source> for Picture {
    fn decode(
        name: &std::path::Path,
        source: &Source,
        stored_size: Option<[u32; 2]>,
    ) -> Result<(u32, u32, Self)> {
        let kind = rovar_core::asset::kind(name);
        if kind.is_playable()
            && let Source::Block(block) = source
        {
            let clip = Clip::from_block(name, block)?;
            return clip::decode(name, clip, stored_size);
        }
        let raw = source.bytes()?;
        if kind == ShapeKind::Svg {
            let svg = parse_svg(&raw)?;
            let [w, h] = stored_size.unwrap_or([svg.width, svg.height]);
            Ok((w, h, Picture::Vector(svg.source.into_bytes().into())))
        } else {
            let bitmap = ImageAsset::from_bytes(&raw)?;
            let pixels = bitmap.dimensions();
            Ok((pixels.width, pixels.height, Picture::Bitmap(bitmap)))
        }
    }
}

struct VectorImage {
    source: Weak<File>,
    svg: Option<SvgAsset>,
}

/// Bitmaps follow the file asset. Parsed vector trees belong to the rendering thread.
#[derive(Default)]
pub struct Images {
    loader: Option<async_channel::Sender<Weak<File>>>,
    pending: RefCell<HashSet<usize>>,
    vectors: RefCell<HashMap<String, VectorImage>>,
    rotated: rotation::Cache,
    note: OnceCell<SvgAsset>,
}

#[derive(Clone, Copy)]
pub struct Surface<'a> {
    pub images: &'a Images,
    pub playback: Option<&'a Playback>,
    pub colors: crate::ui::Palette,
}

impl Surface<'_> {
    pub fn paint(
        &self,
        cx: &mut PaintContext<'_>,
        id: usize,
        asset: &Asset,
        rect: Rect,
        zoom: f32,
    ) -> Result<()> {
        if asset.kind().is_playable() {
            let offset = origin(rect.origin());
            let bounds = size(rect.width, rect.height);
            if let Some(playback) = self.playback
                && let Some(image) = playback.frame(id, cx)?
            {
                return cx.paint_image(offset, bounds, &image, ObjectFit::Fill);
            }
            if asset.kind() == ShapeKind::Audio {
                cx.fill_rounded_rect(offset, bounds, solor::px(8. * zoom), self.colors.selected)?;
                let icon = self.images.note.get_or_init(|| {
                    SvgAsset::from_bytes(include_bytes!("../assets/music.svg")).expect("music icon")
                });
                let side = (24. * zoom).min(rect.width).min(rect.height);
                let xy = rovar_core::geometry::center(rect)
                    - rovar_core::geometry::point(side, side) * 0.5;
                cx.paint_svg(origin(xy), size(side, side), icon, self.colors.accent)?;
            } else {
                cx.fill_rect(offset, bounds, self.colors.workspace)?;
            }
        }
        self.images.paint(cx, asset, rect)
    }
}

impl Images {
    pub fn attach(cx: &mut Context<'_>) -> Signal<Self> {
        let (tx, rx) = async_channel::unbounded::<Weak<File>>();
        let images = cx.signal(Self {
            loader: Some(tx),
            ..Default::default()
        });
        cx.spawn(move |cx| async move {
            while let Ok(asset) = rx.recv().await {
                let id = asset.as_ptr() as usize;
                if let Some(file) = asset.upgrade() {
                    solor_io::run_blocking(move || {
                        if let Err(error) = file.ensure_decoded() {
                            log::warn!("Could not decode {}: {error:#}", file.name());
                        }
                    })
                    .await?;
                }
                cx.update_in_place(images, |store| {
                    store.pending.get_mut().remove(&id);
                })?;
            }
            Ok(())
        });
        images
    }

    pub fn prune(&mut self) {
        self.vectors
            .get_mut()
            .retain(|_, entry| entry.source.strong_count() != 0);
        self.rotated.prune();
    }

    pub fn paint_fill(
        &self,
        cx: &mut PaintContext<'_>,
        fill: &ImageFill<Asset>,
        rect: Rect,
        opacity: f32,
    ) -> Result<()> {
        self.paint_placed(cx, fill, rect, opacity, 0.)
    }

    pub fn paint_placed(
        &self,
        cx: &mut PaintContext<'_>,
        fill: &ImageFill<Asset>,
        rect: Rect,
        opacity: f32,
        angle: f32,
    ) -> Result<()> {
        let Some(asset) = &fill.asset else {
            return Ok(());
        };
        let dest = fill
            .placement
            .rect(rect, [asset.width, asset.height], fill.fit);
        cx.with_opacity(opacity * fill.opacity, |cx| {
            if angle == 0. {
                self.paint(cx, asset, dest)
            } else if let Some(picture) = self.resolve(asset)? {
                self.rotated(cx, asset, picture, dest, rect, angle)
            } else {
                Ok(())
            }
        })
    }

    fn resolve<'a>(&self, asset: &'a Asset) -> Result<Option<&'a Picture>> {
        if asset.is_pending() {
            if let Some(loader) = &self.loader {
                if self
                    .pending
                    .borrow_mut()
                    .insert(Arc::as_ptr(asset) as usize)
                {
                    loader.try_send(Arc::downgrade(asset))?;
                }
                return Ok(None);
            }
            // Document covers already run on an I/O worker.
            asset.ensure_decoded()?;
        }
        Ok(asset.content())
    }

    fn vector(&self, asset: &Asset, bytes: &[u8]) -> Option<SvgAsset> {
        let mut vectors = self.vectors.borrow_mut();
        let entry = vectors
            .entry(asset.hash.clone())
            .or_insert_with(|| VectorImage {
                source: Arc::downgrade(asset),
                svg: SvgAsset::from_bytes(bytes)
                    .inspect_err(|error| log::warn!("Could not parse {}: {error:#}", asset.name()))
                    .ok(),
            });
        entry.svg.clone()
    }

    pub fn paint(&self, cx: &mut PaintContext<'_>, asset: &Asset, rect: Rect) -> Result<()> {
        let offset = origin(rect.origin());
        let area = size(rect.width, rect.height);
        match self.resolve(asset)? {
            Some(Picture::Media {
                poster: Some(poster),
                ..
            }) => cx.paint_image(offset, area, poster, ObjectFit::Fill),
            Some(Picture::Bitmap(bitmap)) => cx.paint_image(offset, area, bitmap, ObjectFit::Fill),
            Some(Picture::Vector(bytes)) => {
                if let Some(image) = self.vector(asset, bytes) {
                    cx.paint_color_svg(offset, area, &image)?;
                }
                Ok(())
            }
            Some(Picture::Media { .. }) | None => Ok(()),
        }
    }
}
