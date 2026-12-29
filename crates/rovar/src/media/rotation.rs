use super::{Asset, File, Images, Picture, origin, size};
use anyhow::{Context as _, Result};
use resvg::tiny_skia::{FilterQuality, Pixmap, PixmapPaint, PixmapRef, Transform};
use rovar_core::geometry::{Rect, around, bounds, center, point};
use solor::{ImageAsset, PaintContext};
use std::{
    cell::RefCell,
    collections::VecDeque,
    sync::{Arc, Weak},
};

const TILE: u32 = 512;
const MAX_PIXELS: u32 = 8 * 1024 * 1024;

struct Tile {
    file: Weak<File>,
    angle: f32,
    scale: f32,
    offset: [u32; 2],
    pixels: u32,
    image: solor::ImageFill,
}

#[derive(Default)]
pub(super) struct Cache(RefCell<VecDeque<Tile>>);

impl Cache {
    pub fn prune(&mut self) {
        self.0.get_mut().retain(|t| t.file.strong_count() > 0);
    }
}

impl Images {
    /// The canvas clip is in screen coordinates. Rotate the image about the
    /// frame pivot, keeping its crop offset in the layer's coordinate space.
    pub(super) fn rotated(
        &self,
        cx: &mut PaintContext<'_>,
        asset: &Asset,
        picture: &Picture,
        dest: Rect,
        frame: Rect,
        angle: f32,
    ) -> Result<()> {
        let visible = bounds(frame, angle).intersect(Rect {
            x: 0.,
            y: 0.,
            width: cx.size.width.get(),
            height: cx.size.height.get(),
        });
        if visible.is_empty() {
            return Ok(());
        }
        let scale = dest.width / asset.width as f32;
        if !scale.is_finite() || scale <= 0. {
            return Ok(());
        }
        // Quantize to mip levels so pan and wheel events reuse the same tiles.
        let level = scale.log2().ceil().exp2();
        let mut level = if matches!(picture, Picture::Bitmap(_)) {
            level.min(1.)
        } else {
            level
        };
        let area = bounds(
            Rect {
                x: 0.,
                y: 0.,
                width: asset.width as f32,
                height: asset.height as f32,
            },
            angle,
        );
        // Keep the visible tiles resident even when the viewport covers a 4K image.
        let footprint = |extent: f32, viewport: f32, level: f32| {
            (extent * level).min(viewport * (level / scale) + 2. * TILE as f32)
        };
        while level.is_finite()
            && footprint(area.width, visible.width, level)
                * footprint(area.height, visible.height, level)
                > MAX_PIXELS as f32
        {
            level *= 0.5;
        }
        let step = scale / level;
        let extent = point((area.width * level).ceil(), (area.height * level).ceil());
        let at = around(center(dest), center(frame), angle) - extent * (step * 0.5);
        let start = (visible.origin() - at) / step;
        let end = start + point(visible.width, visible.height) / step;
        let tiles = |from: f32, to: f32, limit: f32| {
            (from as u32 / TILE..(to.min(limit).ceil() as u32).div_ceil(TILE)).map(|i| i * TILE)
        };
        let file = Arc::downgrade(asset);
        let mut cache = self.rotated.0.borrow_mut();
        for y in tiles(start.y, end.y, extent.y) {
            for x in tiles(start.x, end.x, extent.x) {
                let width = TILE.min(extent.x as u32 - x);
                let height = TILE.min(extent.y as u32 - y);
                let tile = if let Some(i) = cache.iter().position(|t| {
                    t.offset == [x, y]
                        && t.angle == angle
                        && t.scale == level
                        && t.file.ptr_eq(&file)
                }) {
                    cache.remove(i).unwrap()
                } else {
                    let transform = Transform::from_translate(
                        -0.5 * asset.width as f32,
                        -0.5 * asset.height as f32,
                    )
                    .post_rotate(angle)
                    .post_scale(level, level)
                    .post_translate(extent.x * 0.5 - x as f32, extent.y * 0.5 - y as f32);
                    let mut output = Pixmap::new(width, height).context("Invalid image tile")?;
                    match picture {
                        Picture::Bitmap(image) => {
                            let source = PixmapRef::from_bytes(
                                image.pixels().as_flattened(),
                                asset.width,
                                asset.height,
                            )
                            .context("Invalid image pixels")?;
                            let paint = PixmapPaint {
                                quality: FilterQuality::Bilinear,
                                ..Default::default()
                            };
                            output.draw_pixmap(0, 0, source, &paint, transform, None);
                        }
                        Picture::Vector { source, .. } => {
                            let Some(svg) = self.vector(asset, source.as_bytes()) else {
                                return Ok(());
                            };
                            let size = svg.size();
                            let transform = transform.pre_scale(
                                asset.width as f32 / size.width.get(),
                                asset.height as f32 / size.height.get(),
                            );
                            resvg::render(svg.tree(), transform, &mut output.as_mut());
                        }
                        Picture::Media { .. } => return Ok(()),
                    }
                    let image = ImageAsset::from_premultiplied_rgba8(width, height, output.take())?;
                    let pixels = width * height;
                    let mut total = pixels + cache.iter().map(|t| t.pixels).sum::<u32>();
                    while total > MAX_PIXELS || cache.len() >= 128 {
                        total -= cache.pop_front().unwrap().pixels;
                    }
                    Tile {
                        file: file.clone(),
                        angle,
                        scale: level,
                        offset: [x, y],
                        pixels,
                        image: image.into(),
                    }
                };
                cx.paint_tile(
                    origin(at + point(x as f32, y as f32) * step),
                    size(width as f32 * step, height as f32 * step),
                    &tile.image,
                )?;
                cache.push_back(tile);
            }
        }
        Ok(())
    }
}
