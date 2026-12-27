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
use rovar_core::{asset::FileAsset, geometry::Rect, shape::ShapeKind};
use rovar_format::BlockHandle;
use solor::{Context, ImageAsset, PaintContext, Signal, SvgAsset, style::ObjectFit};

pub enum Picture {
    Bitmap(ImageAsset),
    Vector(Vec<u8>),
}

type File = FileAsset<BlockHandle, Picture>;

fn decode(file: &File) -> Result<()> {
    if !file.is_pending() {
        return Ok(());
    }
    let load = || -> Result<_> {
        let mut raw = Vec::new();
        file.source.copy_verified(&mut raw)?;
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
