mod svg;
#[cfg(test)]
mod tests;

use super::{Asset, File, Images, origin, size};
use anyhow::{Context as _, Result};
use resvg::{
    tiny_skia::{FilterQuality, Pixmap, PixmapPaint, PixmapRef, Transform},
    usvg,
};
use rovar_core::geometry::{Point, Rect, around, bounds, center, point};
use rovar_core::viewport::Viewport;
use solor::{Context, ImageAsset, ImageFill, Instant, PaintContext, Signal, style::ObjectFit};
use std::{
    cell::RefCell,
    collections::VecDeque,
    f32::consts::SQRT_2,
    sync::{Arc, Weak},
    time::Duration,
};

const TILE: u32 = 512;
// CPU-side RGBA cache per window. The live frame may reserve 3/4 for SVGs.
const MAX_PIXELS: u32 = 8 * 1024 * 1024;
const MAX_TILES: usize = 512;
const FRAME_PIXELS: u32 = MAX_PIXELS * 3 / 4;
const PREVIEW_PIXELS: u32 = 128 * 1024;
const INLINE_PIXELS: u32 = 96 * 96;
const MOTION_PIXELS: u32 = if cfg!(target_family = "wasm") {
    INLINE_PIXELS
} else {
    512 * 1024
};
const REFINE_AFTER: Duration = Duration::from_millis(48);

pub(super) enum Source<'a> {
    Bitmap(&'a ImageAsset),
    Vector(&'a Arc<usvg::Tree>),
}

impl Source<'_> {
    fn size(&self) -> Point {
        match self {
            Self::Vector(svg) => point(svg.size().width(), svg.size().height()),
            Self::Bitmap(image) => {
                let dims = image.dimensions();
                point(dims.width as f32, dims.height as f32)
            }
        }
    }

    fn level(&self, scale: f32, area: Rect) -> f32 {
        let mut level = scale.log2().ceil().exp2();
        match self {
            Self::Bitmap(_) => level.min(1.),
            Self::Vector(svg) => {
                if area.width.max(area.height) * level <= 128. && level < scale * SQRT_2 {
                    level *= SQRT_2;
                }
                // resvg allocates each repeat cell at the requested resolution,
                // even when only a small portion of it intersects the viewport.
                for pattern in svg.patterns() {
                    let (sx, sy) = pattern.transform().get_scale();
                    let cell = pattern.rect();
                    let side = (cell.width() * sx).max(cell.height() * sy);
                    while level * side > 2048. && level > 1. {
                        level *= 0.5;
                    }
                }
                level
            }
        }
    }
}

// A texture covers a region of the artwork at a fixed resolution. Its placement
// is always projected from the original geometry, including at fractional zoom.
#[derive(Clone, Copy, PartialEq)]
struct Region {
    extent: Point,
    x: u32,
    y: u32,
    width: u32,
    height: u32,
}

impl Region {
    fn whole(area: Rect, level: f32) -> Self {
        let width = (area.width * level).ceil().max(1.) as u32;
        let height = (area.height * level).ceil().max(1.) as u32;
        Self {
            extent: point(width as f32, height as f32),
            x: 0,
            y: 0,
            width,
            height,
        }
    }

    fn crop(self, visible: Rect, edge: u32) -> Self {
        let range = |start: f32, length: f32, extent: u32| {
            let a = ((start * extent as f32) as u32).min(extent - 1) / edge * edge;
            let b = ((start + length) * extent as f32).ceil() as u32;
            (
                a,
                b.max(a + 1).div_ceil(edge).saturating_mul(edge).min(extent) - a,
            )
        };
        let (x, width) = range(visible.x, visible.width, self.width);
        let (y, height) = range(visible.y, visible.height, self.height);
        Self {
            x,
            y,
            width,
            height,
            ..self
        }
    }

    fn pixels(self) -> u32 {
        self.width.saturating_mul(self.height)
    }

    fn fits(self, pixels: u32) -> bool {
        self.pixels() <= pixels && self.width.max(self.height) <= 4096
    }

    fn covers(self, visible: Rect) -> bool {
        self.x as f32 <= visible.x * self.extent.x
            && self.y as f32 <= visible.y * self.extent.y
            && (self.x + self.width) as f32 >= (visible.x + visible.width).min(1.) * self.extent.x
            && (self.y + self.height) as f32 >= (visible.y + visible.height).min(1.) * self.extent.y
    }
}

#[derive(Clone)]
struct Key {
    file: Weak<File>,
    angle: f32,
    region: Region,
}

impl PartialEq for Key {
    fn eq(&self, other: &Self) -> bool {
        self.region == other.region && self.angle == other.angle && self.file.ptr_eq(&other.file)
    }
}

impl Key {
    // Crops at the same level share the source pixel grid, including after a pan.
    fn contains(&self, other: &Self) -> bool {
        let (a, b) = (self.region, other.region);
        self.file.ptr_eq(&other.file)
            && self.angle == other.angle
            && a.extent == b.extent
            && a.x <= b.x
            && a.y <= b.y
            && a.x + a.width >= b.x + b.width
            && a.y + a.height >= b.y + b.height
    }
}

struct Projection {
    file: Weak<File>,
    angle: f32,
    area: Rect,
    visible: Rect,
    transform: Transform,
}

impl Projection {
    fn key(&self, region: Region) -> Key {
        Key {
            file: self.file.clone(),
            angle: self.angle,
            region,
        }
    }

    fn transform(&self, r: Region) -> Transform {
        self.transform
            .post_scale(r.extent.x / self.area.width, r.extent.y / self.area.height)
            .post_translate(r.extent.x * 0.5 - r.x as f32, r.extent.y * 0.5 - r.y as f32)
    }
}

#[derive(Clone)]
struct Request {
    key: Key,
    svg: Arc<usvg::Tree>,
    transform: Transform,
}

#[derive(Default)]
struct Demand {
    view: Option<Viewport>,
    moved: Option<Instant>,
    // Live textures and pending requests share one budget, counted once each.
    visible: Vec<Key>,
    pending: VecDeque<Request>,
    pixels: u32,
}

impl Demand {
    fn begin(&mut self, view: Viewport) {
        if self.view.replace(view).is_some_and(|old| old != view) {
            self.moved = Some(Instant::now());
        }
        self.visible.clear();
        self.pixels = 0;
        self.pending.clear();
    }

    fn fits(&self, key: &Key) -> bool {
        self.pixels + key.region.pixels() <= FRAME_PIXELS
            && self.visible.len() + self.pending.len() < MAX_TILES / 2
    }

    fn reserve(&mut self, key: &Key) -> bool {
        if self.visible.contains(key) {
            return true;
        }
        if !self.fits(key) {
            return false;
        }
        self.pixels += key.region.pixels();
        self.visible.push(key.clone());
        true
    }

    // A larger crop can replace smaller requests, including those made while
    // it was rendering. Keep the requests intact if the replacement won't fit.
    fn take_covered(&mut self, key: &Key) -> bool {
        let covered = |job: &Request| key.contains(&job.key);
        let released = self
            .pending
            .iter()
            .filter(|job| covered(job))
            .map(|job| job.key.region.pixels())
            .sum::<u32>();
        if released == 0 || self.pixels - released + key.region.pixels() > FRAME_PIXELS {
            return false;
        }
        self.pending.retain(|job| !covered(job));
        self.pixels -= released;
        true
    }

    fn request(
        &mut self,
        key: Key,
        projection: &Projection,
        svg: &Arc<usvg::Tree>,
        wake: &async_channel::Sender<()>,
    ) -> bool {
        if self.pending.iter().any(|job| job.key.contains(&key)) {
            return true;
        }
        if !self.take_covered(&key) && !self.fits(&key) {
            return false;
        }
        let region = key.region;
        self.pixels += region.pixels();
        let job = Request {
            key,
            svg: svg.clone(),
            transform: projection.transform(region),
        };
        if region.pixels() <= MOTION_PIXELS {
            self.pending.push_front(job);
        } else {
            self.pending.push_back(job);
        }
        let _ = wake.try_send(());
        true
    }

    fn next(&self) -> Option<(Request, Duration)> {
        let job = self.pending.front()?;
        let delay = if job.key.region.pixels() > MOTION_PIXELS {
            self.moved
                .map(|at| REFINE_AFTER.saturating_sub(at.elapsed()))
                .unwrap_or_default()
        } else {
            Duration::ZERO
        };
        Some((job.clone(), delay))
    }

    fn complete(&mut self, key: &Key, rendered: bool) -> bool {
        if rendered {
            return self.take_covered(key) && self.reserve(key);
        }
        let Some(i) = self.pending.iter().position(|job| job.key == *key) else {
            return false;
        };
        self.pending.remove(i);
        self.pixels -= key.region.pixels();
        true
    }
}

struct Tile {
    key: Key,
    image: ImageFill,
}

#[derive(Default)]
pub(super) struct Cache {
    tiles: RefCell<VecDeque<Tile>>,
    demand: RefCell<Demand>,
    wake: Option<async_channel::Sender<()>>,
}

impl Cache {
    pub(super) fn live() -> (Self, async_channel::Receiver<()>) {
        let (wake, rx) = async_channel::bounded(1);
        (
            Self {
                wake: Some(wake),
                ..Self::default()
            },
            rx,
        )
    }

    pub(super) fn begin_frame(&self, view: Viewport) {
        self.demand.borrow_mut().begin(view);
    }

    pub(super) fn serve(
        cx: &mut Context<'_>,
        images: Signal<Images>,
        rx: async_channel::Receiver<()>,
    ) {
        #[cfg(target_family = "wasm")]
        use crate::storage::work;
        #[cfg(not(target_family = "wasm"))]
        use solor_io::run_blocking_when_ready as work;

        cx.spawn(move |cx| async move {
            while rx.recv().await.is_ok() {
                // Re-read demand after every job. A zoom gesture can replace the
                // entire visible set while one SVG is being rasterized.
                while let Some((job, wait)) = cx.read(images, |s| s.tiles.demand.borrow().next())? {
                    let region = job.key.region;
                    // Refine large regions once the viewport settles. Keep small
                    // previews flowing while the user pans and pinches.
                    if !wait.is_zero() {
                        solor::sleep(wait).await?;
                        continue;
                    }
                    let tree = job.svg;
                    let transform = job.transform;
                    let result = work(move || svg::rasterize(&tree, region, transform)).await?;
                    if let Some((key, image)) =
                        cx.read(images, |s| s.tiles.complete(job.key, result))?
                    {
                        cx.update_in_place(images, |s| s.tiles.insert(key, image))?;
                    }
                    // Browser rasterization shares the event loop with input.
                    #[cfg(target_family = "wasm")]
                    solor::sleep(Duration::from_millis(1)).await?;
                }
            }
            Ok(())
        });
    }

    pub(super) fn prune(&mut self) {
        self.tiles
            .get_mut()
            .retain(|t| t.key.file.strong_count() > 0);
        let demand = self.demand.get_mut();
        demand.pending.retain(|r| r.key.file.strong_count() > 0);
        demand.visible.retain(|k| k.file.strong_count() > 0);
        demand.pixels = demand
            .visible
            .iter()
            .chain(demand.pending.iter().map(|job| &job.key))
            .map(|key| key.region.pixels())
            .sum();
    }

    fn complete(&self, key: Key, result: Result<ImageAsset>) -> Option<(Key, ImageAsset)> {
        let wanted = self.demand.borrow_mut().complete(&key, result.is_ok());
        if key.file.strong_count() == 0 {
            return None;
        }
        let image = result
            .inspect_err(|error| {
                if wanted {
                    log::warn!("Could not render SVG region: {error:#}");
                }
            })
            .ok()?;
        if wanted {
            return Some((key, image));
        }

        // Zoom can reverse before the next frame. Keep a completed region cold
        // without evicting anything or waking subscribers for an offscreen job.
        let mut cache = self.tiles.borrow_mut();
        if cache.len() < MAX_TILES
            && cache.iter().map(|t| t.key.region.pixels()).sum::<u32>() + key.region.pixels()
                <= MAX_PIXELS
        {
            cache.push_front(Tile {
                key,
                image: image.into(),
            });
        }
        None
    }

    fn insert(&self, key: Key, image: ImageAsset) {
        let mut cache = self.tiles.borrow_mut();
        let demand = self.demand.borrow();
        let mut total = key.region.pixels();
        let mut previews = 0;
        for tile in cache.iter() {
            let pixels = tile.key.region.pixels();
            total += pixels;
            if pixels <= PREVIEW_PIXELS {
                previews += pixels;
            }
        }
        while total > MAX_PIXELS || cache.len() >= MAX_TILES {
            let keep_small = previews <= MAX_PIXELS / 4 && total > MAX_PIXELS;
            let i = cache
                .iter()
                .position(|t| {
                    (!keep_small || t.key.region.pixels() > PREVIEW_PIXELS)
                        && !demand.visible.contains(&t.key)
                })
                .or_else(|| cache.iter().position(|t| !demand.visible.contains(&t.key)))
                .unwrap();
            let pixels = cache.remove(i).unwrap().key.region.pixels();
            if pixels <= PREVIEW_PIXELS {
                previews -= pixels;
            }
            total -= pixels;
        }
        cache.push_back(Tile {
            key,
            image: image.into(),
        });
    }

    fn find(&self, matches: impl Fn(&Key) -> bool) -> Option<(Region, ImageFill)> {
        let mut cache = self.tiles.borrow_mut();
        let i = cache.iter().rposition(|t| matches(&t.key))?;
        let tile = cache.remove(i)?;
        let hit = (tile.key.region, tile.image.clone());
        cache.push_back(tile);
        Some(hit)
    }

    fn vector(
        &self,
        projection: &Projection,
        svg: &Arc<usvg::Tree>,
        mut level: f32,
    ) -> Result<(Region, ImageFill)> {
        // One region per visible SVG. Splitting it into tiles would replay every
        // pattern, mask and filter for each tile.
        let mut region = loop {
            let whole = Region::whole(projection.area, level);
            let region = if whole.fits(PREVIEW_PIXELS) {
                whole
            } else {
                whole.crop(projection.visible, 128)
            };
            if region.fits(MAX_PIXELS / 2) {
                let key = projection.key(region);
                if let Some(hit) = self.find(|k| {
                    k.contains(&key)
                        && (self.wake.is_none()
                            || k.region.pixels() <= INLINE_PIXELS
                            || self.demand.borrow_mut().reserve(k))
                }) {
                    return Ok(hit);
                }
                if region.pixels() <= INLINE_PIXELS
                    || self.wake.as_ref().is_none_or(|wake| {
                        self.demand.borrow_mut().request(key, projection, svg, wake)
                    })
                {
                    break region;
                }
            }
            level *= 0.5;
        };
        if region.pixels() > INLINE_PIXELS && self.wake.is_some() {
            if let Some(hit) = self.find(|k| {
                k.angle == projection.angle
                    && k.file.ptr_eq(&projection.file)
                    && k.region.covers(projection.visible)
            }) {
                return Ok(hit);
            }
            // A first view needs an immediately usable picture, even if a
            // previous background job is still running.
            while !Region::whole(projection.area, level).fits(INLINE_PIXELS) {
                level *= 0.5;
            }
            region = Region::whole(projection.area, level);
        }
        let image = svg::rasterize(svg, region, projection.transform(region))?;
        self.insert(projection.key(region), image.clone());
        Ok((region, image.into()))
    }

    pub(super) fn paint(
        &self,
        cx: &mut PaintContext<'_>,
        asset: &Asset,
        picture: Source<'_>,
        dest: Rect,
        frame: Rect,
        angle: f32,
    ) -> Result<()> {
        let viewport = bounds(frame, angle).intersect(Rect {
            x: 0.,
            y: 0.,
            width: cx.size.width.get(),
            height: cx.size.height.get(),
        });
        if viewport.is_empty() {
            return Ok(());
        }
        let intrinsic = picture.size();
        let source = if angle == 0. {
            intrinsic
        } else {
            point(asset.width as f32, asset.height as f32)
        };
        let scale = if angle == 0. {
            (dest.width / source.x).min(dest.height / source.y)
        } else {
            dest.width / source.x
        };
        if !scale.is_finite() || scale <= 0. {
            return Ok(());
        }
        let area = bounds(
            Rect {
                x: 0.,
                y: 0.,
                width: source.x,
                height: source.y,
            },
            angle,
        );
        let display = point(area.width, area.height) * scale;
        let at = around(center(dest), center(frame), angle) - display * 0.5;
        let clip = viewport.intersect(Rect {
            x: at.x,
            y: at.y,
            width: display.x,
            height: display.y,
        });
        if clip.is_empty() {
            return Ok(());
        }
        let visible = Rect {
            x: (clip.x - at.x) / display.x,
            y: (clip.y - at.y) / display.y,
            width: clip.width / display.x,
            height: clip.height / display.y,
        };
        let projection = Projection {
            file: Arc::downgrade(asset),
            angle,
            area,
            visible,
            transform: Transform::from_translate(-0.5 * source.x, -0.5 * source.y)
                .post_rotate(angle)
                .pre_scale(source.x / intrinsic.x, source.y / intrinsic.y),
        };
        let draw = |cx: &mut PaintContext<'_>, r: Region, image: &ImageFill| {
            let step = point(display.x / r.extent.x, display.y / r.extent.y);
            let offset = origin(at + point(r.x as f32 * step.x, r.y as f32 * step.y));
            let size = size(r.width as f32 * step.x, r.height as f32 * step.y);
            match picture {
                Source::Vector(_) => cx.paint_image(offset, size, image, ObjectFit::Fill),
                Source::Bitmap(_) => cx.paint_tile(offset, size, image),
            }
        };

        let mut level = picture.level(scale, area);
        match &picture {
            Source::Vector(svg) => {
                let (region, image) = self.vector(&projection, svg, level)?;
                draw(cx, region, &image)
            }
            Source::Bitmap(image) => {
                let mut region = Region::whole(area, level).crop(visible, TILE);
                while region.pixels() > MAX_PIXELS / 2 {
                    level *= 0.5;
                    region = Region::whole(area, level).crop(visible, TILE);
                }
                let dims = image.dimensions();
                let input =
                    PixmapRef::from_bytes(image.pixels().as_flattened(), dims.width, dims.height)
                        .context("Invalid image pixels")?;
                let paint = PixmapPaint {
                    quality: FilterQuality::Bilinear,
                    ..Default::default()
                };
                for y in (region.y..region.y + region.height).step_by(TILE as usize) {
                    for x in (region.x..region.x + region.width).step_by(TILE as usize) {
                        let r = Region {
                            x,
                            y,
                            width: TILE.min(region.x + region.width - x),
                            height: TILE.min(region.y + region.height - y),
                            ..region
                        };
                        let key = projection.key(r);
                        if let Some((_, tile)) = self.find(|k| *k == key) {
                            draw(cx, r, &tile)?;
                        } else {
                            let mut output =
                                Pixmap::new(r.width, r.height).context("Invalid image tile")?;
                            output.draw_pixmap(0, 0, input, &paint, projection.transform(r), None);
                            let image = ImageAsset::from_premultiplied_rgba8(
                                r.width,
                                r.height,
                                output.take(),
                            )?;
                            self.insert(key, image.clone());
                            draw(cx, r, &image.into())?;
                        }
                    }
                }
                Ok(())
            }
        }
    }
}
