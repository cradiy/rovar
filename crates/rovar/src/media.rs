mod clip;
mod playback;
mod tiles;
use clip::Clip;
pub use playback::{Playback, Saved, Status};
use std::{
    cell::{OnceCell, RefCell},
    collections::HashSet,
    sync::{Arc, OnceLock, Weak},
};

use crate::{
    canvas::render::{origin, size},
    document::Asset,
};
use anyhow::{Context as _, Result};
use futures_util::StreamExt;
use image::{ExtendedColorType, ImageEncoder, codecs::png::PngEncoder};
use resvg::usvg;
use rovar_core::{
    asset::FileAsset, geometry::Rect, image_fill::ImageFill, shape::ShapeKind, viewport::Viewport,
};
use rovar_format::BlockHandle;
use rovar_i18n::t;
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
    Vector {
        tree: Arc<usvg::Tree>,
        #[cfg(any(unix, windows))]
        editable: Result<(), String>,
    },
    Media {
        clip: Arc<Clip>,
        // An empty cell awaits a browser frame. A stored None means no artwork.
        poster: OnceLock<Option<ImageAsset>>,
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

pub fn encode_png(mut pixels: Vec<u8>, width: u32, height: u32) -> Result<Vec<u8>> {
    unpremultiply(&mut pixels);
    let mut bytes = Vec::new();
    PngEncoder::new(&mut bytes).write_image(&pixels, width, height, ExtendedColorType::Rgba8)?;
    Ok(bytes)
}

type File = FileAsset<Source, Picture>;

pub async fn choose_image(title: &'static str) -> Result<Option<Asset>> {
    let Some(file) = pick(title, ShapeKind::Image).await? else {
        return Ok(None);
    };
    Ok(Some(import_image(file, false).await?.asset))
}

pub type Import = rovar_core::asset::Import<Asset>;

impl Picture {
    fn bitmap(&self) -> Option<&ImageAsset> {
        match self {
            Self::Bitmap(image) => Some(image),
            Self::Media { poster, .. } => poster.get()?.as_ref(),
            Self::Vector { .. } => None,
        }
    }

    fn vector(tree: usvg::Tree) -> (Self, Vec<rovar_svg::Node>) {
        let editable = rovar_svg::editable(&tree);
        let picture = Self::Vector {
            tree: Arc::new(tree),
            #[cfg(any(unix, windows))]
            editable: editable.as_ref().map(|_| ()).map_err(Clone::clone),
        };
        (picture, editable.unwrap_or_default())
    }
}

pub async fn pick(title: &'static str, kind: ShapeKind) -> Result<Option<solor_io::FileHandle>> {
    let extensions = match kind {
        ShapeKind::Svg => &["svg"][..],
        ShapeKind::Video => rovar_core::asset::VIDEO_EXTENSIONS,
        ShapeKind::Audio => rovar_core::asset::AUDIO_EXTENSIONS,
        _ => &[
            "png", "jpeg", "jpg", "webp", "gif", "bmp", "tif", "tiff", "svg",
        ],
    };
    let options = solor_platform::FilePickerOptions::default()
        .title(title)
        .filter(title, extensions.iter().copied());
    solor_platform::pick_file(options).await
}

pub async fn read(file: solor_io::FileHandle, kind: ShapeKind) -> Result<Import> {
    if !kind.is_playable() {
        return import_image(file, kind == ShapeKind::Svg).await;
    }
    let name = std::path::PathBuf::from(file.name());
    let required = if kind == ShapeKind::Audio {
        "audio-required"
    } else {
        "video-required"
    };
    anyhow::ensure!(rovar_core::asset::kind(&name) == kind, "{}", t(required));
    clip::import(file, name).await.map(Import::material)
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
    from_bytes(name, bytes).await
}

async fn from_bytes(name: std::path::PathBuf, bytes: Vec<u8>) -> Result<Import> {
    #[cfg(target_family = "wasm")]
    if rovar_core::asset::kind(&name) == ShapeKind::Svg && svg_text(&bytes) {
        let (image, size) = browser_svg(&bytes).await?;
        let hash = rovar_core::asset::content_hash(&bytes);
        let asset = File::decoded(name, Arc::new(Source::Imported(bytes.into())), hash, image);
        return Ok(Import {
            asset,
            size,
            nodes: Arc::default(),
        });
    }
    crate::storage::work(move || {
        let bytes: Arc<[u8]> = bytes.into();
        let hash = rovar_core::asset::content_hash(&bytes);
        if rovar_core::asset::kind(&name) == ShapeKind::Svg {
            let svg = parse_svg(&bytes)?;
            let size = svg.size();
            let pixels = size.to_int_size();
            let (picture, nodes) = Picture::vector(svg);
            let asset = File::decoded(
                name,
                Arc::new(Source::Imported(bytes)),
                hash,
                (pixels.width(), pixels.height(), picture),
            );
            Ok(Import {
                asset,
                size: [size.width(), size.height()],
                nodes: nodes.into(),
            })
        } else {
            File::from_cached(name, Arc::new(Source::Imported(bytes)), hash).map(Import::material)
        }
    })
    .await?
}

#[cfg(any(unix, windows))]
pub async fn import(input: rovar_agent::imports::Input) -> Result<Import> {
    use rovar_agent::imports::Input;
    match input {
        Input::Path(path) => {
            let kind = rovar_core::asset::kind(&path);
            let file = solor_io::FileHandle::from_path(path);
            if kind.is_playable() {
                let name = file.name().into();
                clip::import(file, name).await.map(Import::material)
            } else {
                import_image(file, false).await
            }
        }
        Input::Data { name, bytes } => from_bytes(name, bytes).await,
    }
}

#[cfg(any(unix, windows))]
impl rovar_agent::editor::Media for Picture {
    fn svg_editability(&self) -> Option<Result<(), &str>> {
        let Picture::Vector { editable, .. } = self else {
            return None;
        };
        Some(editable.as_ref().copied().map_err(String::as_str))
    }
}

pub fn svg_text(bytes: &[u8]) -> bool {
    bytes.windows(5).any(|w| w == b"<text")
}

#[cfg(target_family = "wasm")]
async fn browser_svg(bytes: &[u8]) -> Result<((u32, u32, Picture), [f32; 2])> {
    // Retain the SVG in the archive. Only the display bitmap needs browser fonts.
    let size = parse_svg(bytes)?.size();
    let pixels = size.to_int_size();
    let (width, height) = (pixels.width(), pixels.height());
    anyhow::ensure!(
        u64::from(width) * u64::from(height) <= 64_000_000,
        "{}",
        t("image-invalid-size")
    );
    let image = solor_platform::rasterize_svg(std::str::from_utf8(bytes)?, width, height).await?;
    Ok((
        (width, height, Picture::Bitmap(image)),
        [size.width(), size.height()],
    ))
}

pub fn parse_svg(bytes: &[u8]) -> Result<usvg::Tree> {
    let mut options = usvg::Options::default();
    options.image_href_resolver.resolve_string = Box::new(|_, _| None);
    #[cfg(not(target_family = "wasm"))]
    if svg_text(bytes) {
        static FONTS: OnceLock<Arc<usvg::fontdb::Database>> = OnceLock::new();
        options.fontdb = FONTS
            .get_or_init(|| {
                let mut fonts = usvg::fontdb::Database::new();
                fonts.load_system_fonts();
                Arc::new(fonts)
            })
            .clone();
    }
    rovar_svg::parse_tree(bytes, &options).map_err(anyhow::Error::msg)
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
            return clip::from_block(name, block, stored_size);
        }
        let raw = source.bytes()?;
        if kind == ShapeKind::Svg {
            let svg = parse_svg(&raw)?;
            let pixels = svg.size().to_int_size();
            let [w, h] = stored_size.unwrap_or([pixels.width(), pixels.height()]);
            Ok((w, h, Picture::vector(svg).0))
        } else {
            let bitmap = ImageAsset::from_bytes(&raw).context(t("media-supported"))?;
            let pixels = bitmap.dimensions();
            anyhow::ensure!(
                pixels.width > 0 && pixels.height > 0,
                "{}",
                t("image-invalid-size")
            );
            Ok((pixels.width, pixels.height, Picture::Bitmap(bitmap)))
        }
    }
}

/// Decoded images and SVG trees follow their file assets. Only display textures are cached here.
#[derive(Default)]
pub struct Images {
    loader: Option<async_channel::Sender<Weak<File>>>,
    pending: RefCell<HashSet<usize>>,
    tiles: tiles::Cache,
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
        let kind = asset.kind();
        if !kind.is_playable() {
            return self.images.paint(cx, asset, rect);
        }
        let offset = origin(rect.origin());
        let bounds = size(rect.width, rect.height);
        if let Some(playback) = self.playback
            && let Some(image) = playback.frame(id, cx)?
        {
            return cx.paint_image(offset, bounds, &image, ObjectFit::Fill);
        }
        let poster = self.images.resolve(asset)?.and_then(Picture::bitmap);
        if kind == ShapeKind::Video {
            if let Some(image) = poster {
                cx.fill_rect(offset, bounds, self.colors.workspace)?;
                return cx.paint_image(offset, bounds, image, ObjectFit::Fill);
            }
            return cx.fill_rect(offset, bounds, crate::ui::alpha(self.colors.accent, 18));
        }
        let radius = solor::px(8. * zoom);
        if let Some(cover) = poster {
            return cx.fill_rounded_rect(offset, bounds, radius, cover.clone());
        }
        cx.fill_rounded_rect(offset, bounds, radius, self.colors.selected)?;
        let icon = self.images.note.get_or_init(|| {
            SvgAsset::from_bytes(include_bytes!("../assets/music.svg")).expect("music icon")
        });
        let side = (24. * zoom).min(rect.width).min(rect.height);
        let xy = rovar_core::geometry::center(rect) - rovar_core::geometry::point(side, side) * 0.5;
        cx.paint_svg(origin(xy), size(side, side), icon, self.colors.accent)
    }
}

impl Images {
    // A one-shot cover cannot repaint when a browser decoder finishes. Resolve
    // just its video layers before rendering, using the same posters as the canvas.
    #[cfg(target_family = "wasm")]
    pub(crate) async fn prepare_posters(
        page: &rovar_core::document::Page<Asset>,
        boards: Option<&std::collections::BTreeSet<usize>>,
    ) {
        for shape in &page.shapes {
            if shape.kind == ShapeKind::Video
                && !shape.layer.hidden
                && boards.is_none_or(|ids| shape.board.is_some_and(|id| ids.contains(&id)))
                && let Some(asset) = &shape.asset
                && let Err(error) = Self::decode(Arc::downgrade(asset)).await
            {
                log::warn!("Could not prepare video cover: {error:#}");
            }
        }
    }

    async fn decode(asset: Weak<File>) -> std::io::Result<Weak<File>> {
        #[cfg(target_family = "wasm")]
        if let Some(file) = asset.upgrade()
            && file.kind() == ShapeKind::Svg
        {
            let result = async {
                let bytes = file.source.bytes()?;
                if svg_text(&bytes) {
                    return browser_svg(&bytes).await.map(|(image, _)| image);
                }
                Ok((
                    file.width,
                    file.height,
                    Picture::vector(parse_svg(&bytes)?).0,
                ))
            }
            .await;
            if let Err(error) = file.finish_decode(result) {
                log::warn!("Could not decode {}: {error:#}", file.name());
            }
            return Ok(asset);
        }

        #[cfg(target_family = "wasm")]
        use crate::storage::work;
        #[cfg(not(target_family = "wasm"))]
        use solor_io::run_blocking_when_ready as work;

        let asset = work(move || {
            if let Some(file) = asset.upgrade()
                && let Err(error) = file.ensure_decoded()
            {
                log::warn!("Could not decode {}: {error:#}", file.name());
            }
            asset
        })
        .await?;
        #[cfg(target_family = "wasm")]
        if let Some(file) = asset.upgrade()
            && let Some(Picture::Media { clip, poster }) = file.content()
            && poster.get().is_none()
        {
            let frame = clip::video_frame(clip).await.inspect_err(|error| {
                log::warn!(
                    "Could not extract video preview for {}: {error:#}",
                    file.name()
                );
            });
            let _ = poster.set(frame.ok());
        }
        Ok(asset)
    }

    pub fn attach(cx: &mut Context<'_>) -> Signal<Self> {
        let (tx, rx) = async_channel::unbounded::<Weak<File>>();
        let (tiles, requests) = tiles::Cache::live();
        let images = cx.signal(Self {
            loader: Some(tx),
            tiles,
            ..Default::default()
        });
        tiles::Cache::serve(cx, images, requests);
        cx.spawn(move |cx| async move {
            // Bound concurrent full-size decodes while keeping queued files weak.
            let decoded = rx.map(Self::decode).buffer_unordered(3);
            futures_util::pin_mut!(decoded);
            while let Some(asset) = decoded.next().await {
                let asset = asset?;
                cx.update_in_place(images, |store| {
                    store.pending.get_mut().remove(&(asset.as_ptr() as usize));
                })?;
            }
            Ok(())
        });
        images
    }

    pub fn begin_frame(&self, view: Viewport) {
        self.tiles.begin_frame(view);
    }

    pub fn prune(&mut self) {
        self.tiles.prune();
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
            self.paint_asset(cx, asset, dest, rect, angle)
        })
    }

    fn resolve<'a>(&self, asset: &'a Asset) -> Result<Option<&'a Picture>> {
        let pending = asset.is_pending();
        #[cfg(target_family = "wasm")]
        let pending = pending
            || matches!(asset.content(), Some(Picture::Media { poster, .. }) if poster.get().is_none());
        if pending {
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

    pub fn paint(&self, cx: &mut PaintContext<'_>, asset: &Asset, rect: Rect) -> Result<()> {
        self.paint_asset(cx, asset, rect, rect, 0.)
    }

    fn paint_asset(
        &self,
        cx: &mut PaintContext<'_>,
        asset: &Asset,
        dest: Rect,
        frame: Rect,
        angle: f32,
    ) -> Result<()> {
        let Some(picture) = self.resolve(asset)? else {
            return Ok(());
        };
        let source = if let Picture::Vector { tree, .. } = picture {
            tiles::Source::Vector(tree)
        } else if let Some(bitmap) = picture.bitmap() {
            if angle == 0. {
                return cx.paint_image(
                    origin(dest.origin()),
                    size(dest.width, dest.height),
                    bitmap,
                    ObjectFit::Fill,
                );
            }
            tiles::Source::Bitmap(bitmap)
        } else {
            return Ok(());
        };
        self.tiles.paint(cx, asset, source, dest, frame, angle)
    }
}
