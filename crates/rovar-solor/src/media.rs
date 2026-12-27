use std::{
    cell::RefCell,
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
}

impl Source {
    pub fn reader(&self) -> Box<dyn std::io::Read> {
        match self {
            Self::Block(block) => Box::new(block.reader()),
            Self::Imported(bytes) => Box::new(std::io::Cursor::new(bytes.clone())),
        }
    }

    fn bytes(&self) -> Result<Arc<[u8]>> {
        match self {
            Self::Block(block) => {
                let mut raw = Vec::new();
                block.copy_verified(&mut raw)?;
                Ok(raw.into())
            }
            Self::Imported(bytes) => Ok(bytes.clone()),
        }
    }
}

pub enum Picture {
    Bitmap(ImageAsset),
    Vector(Arc<[u8]>),
}

type File = FileAsset<Source, Picture>;

pub async fn choose_image(title: &'static str) -> Result<Option<Asset>> {
    let options = solor_platform::FilePickerOptions::default()
        .title(title)
        .filter(
            rovar_i18n::t("shape-image"),
            ["png", "jpeg", "jpg", "webp", "gif", "bmp", "svg"],
        );
    match solor_platform::pick_file(options).await? {
        Some(file) => import_image(file).await.map(Some),
        None => Ok(None),
    }
}

async fn import_image(file: solor_io::FileHandle) -> Result<Asset> {
    let name = std::path::PathBuf::from(file.name());
    let kind = rovar_core::asset::kind(&name);
    anyhow::ensure!(!kind.is_playable(), "{}", rovar_i18n::t("image-required"));
    let bytes = file.read().await?;
    solor_io::run_blocking(move || {
        let bytes: Arc<[u8]> = bytes.into();
        let hash = rovar_core::asset::content_hash(&bytes);
        let decoded = if kind == ShapeKind::Svg {
            let size = SvgAsset::from_bytes(&bytes)?.size();
            (
                size.width.get().ceil() as u32,
                size.height.get().ceil() as u32,
                Picture::Vector(bytes.clone()),
            )
        } else {
            let bitmap = ImageAsset::from_bytes(&bytes)?;
            let size = bitmap.dimensions();
            (size.width, size.height, Picture::Bitmap(bitmap))
        };
        Ok(File::decoded(
            name,
            Arc::new(Source::Imported(bytes)),
            hash,
            decoded,
        ))
    })
    .await?
}

fn decode(file: &File) -> Result<()> {
    if !file.is_pending() {
        return Ok(());
    }
    let load = || -> Result<_> {
        let raw = file.source.bytes()?;
        if file.kind() == ShapeKind::Svg {
            Ok((file.width, file.height, Picture::Vector(raw)))
        } else {
            let bitmap = ImageAsset::from_bytes(&raw)?;
            let pixels = bitmap.dimensions();
            Ok((pixels.width, pixels.height, Picture::Bitmap(bitmap)))
        }
    };
    file.finish_decode(load())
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
                        if let Err(error) = decode(&file) {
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
    }

    pub fn paint_fill(
        &self,
        cx: &mut PaintContext<'_>,
        fill: &ImageFill<Asset>,
        rect: Rect,
        opacity: f32,
    ) -> Result<()> {
        let Some(asset) = &fill.asset else {
            return Ok(());
        };
        let dest = fill
            .placement
            .rect(rect, [asset.width, asset.height], fill.fit);
        cx.with_opacity(opacity * fill.opacity, |cx| self.paint(cx, asset, dest))
    }

    pub fn paint(&self, cx: &mut PaintContext<'_>, asset: &Asset, rect: Rect) -> Result<()> {
        if asset.kind().is_playable() {
            return Ok(());
        }
        if asset.is_pending() {
            if let Some(loader) = &self.loader {
                if self
                    .pending
                    .borrow_mut()
                    .insert(Arc::as_ptr(asset) as usize)
                {
                    loader.try_send(Arc::downgrade(asset))?;
                }
                return Ok(());
            }
            // Document covers already run on an I/O worker.
            decode(asset)?;
        }
        let offset = origin(rect.origin());
        let area = size(rect.width, rect.height);
        match asset.content() {
            Some(Picture::Bitmap(bitmap)) => cx.paint_image(offset, area, bitmap, ObjectFit::Fill),
            Some(Picture::Vector(bytes)) => {
                let mut vectors = self.vectors.borrow_mut();
                let entry = vectors
                    .entry(asset.hash.clone())
                    .or_insert_with(|| VectorImage {
                        source: Arc::downgrade(asset),
                        svg: SvgAsset::from_bytes(bytes)
                            .inspect_err(|error| {
                                log::warn!("Could not parse {}: {error:#}", asset.name())
                            })
                            .ok(),
                    });
                if let Some(image) = &entry.svg {
                    cx.paint_color_svg(offset, area, image)?;
                }
                Ok(())
            }
            None => Ok(()),
        }
    }
}
