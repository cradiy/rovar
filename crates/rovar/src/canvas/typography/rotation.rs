use super::{StyledParagraph, origin};
use crate::canvas::render::rasterize;
use anyhow::Result;
use rovar_core::geometry::{Rect, around, bounds, center, point};
use solor::{
    ImageAsset, ImageFill, Ink, PaintContext, Styled, component, div, px, raster::DeviceSize,
};
use std::{
    cell::RefCell,
    collections::VecDeque,
    rc::{Rc, Weak},
};

const TILE: u32 = 512;
const MAX_PIXELS: u32 = 8 * 1024 * 1024;

struct Tile {
    source: Weak<StyledParagraph>,
    height: f32,
    angle: f32,
    offset: [u32; 2],
    pixels: u32,
    image: ImageFill,
}

fn render_tile(
    paragraph: Rc<StyledParagraph>,
    frame: Rect,
    angle: f32,
    ink: Ink,
    tile: DeviceSize,
) -> Result<ImageFill> {
    let view = component(move |_| {
        div().w_full().h_full().child(
            div()
                .absolute()
                .left(px(frame.x))
                .top(px(frame.y))
                .w(px(frame.width))
                .h(px(frame.height))
                .transform(super::rotation(angle))
                .paint(move |cx| paragraph.paint(cx, cx.size, ink.clone())),
        )
    });
    let pixels = rasterize(view, tile.at_unit_scale())?;
    Ok(ImageAsset::from_premultiplied_rgba8(tile.width, tile.height, pixels)?.into())
}

#[derive(Default)]
pub(super) struct Tiles(RefCell<VecDeque<Tile>>);

impl Tiles {
    pub(super) fn prune(&self) {
        self.0.borrow_mut().retain(|t| t.source.strong_count() > 0);
    }

    // PaintContext only translates. Use the same Solor transform as the live input,
    // rasterizing visible tiles so a highly zoomed text box never needs a full bitmap.
    pub(super) fn paint(
        &self,
        cx: &mut PaintContext<'_>,
        paragraph: &Rc<StyledParagraph>,
        rect: Rect,
        angle: f32,
        color: Ink,
    ) -> Result<()> {
        let frame = Rect {
            x: 0.,
            y: 0.,
            ..rect
        };
        // Exclude empty rows below the last line without moving the rotation pivot.
        let content = Rect {
            height: frame
                .height
                .min(paragraph.paragraph().content.height.get() + 2.),
            ..frame
        };
        let shift = around(center(content), center(frame), angle) - center(content);
        let mut area = bounds(content, angle);
        area.x += shift.x;
        area.y += shift.y;
        let at = rect.origin() + area.origin();
        let visible = area.intersect(Rect {
            x: -rect.x,
            y: -rect.y,
            width: cx.size.width.get(),
            height: cx.size.height.get(),
        });
        if visible.is_empty() {
            return Ok(());
        }
        let start = visible.origin() - area.origin();
        let offsets = |p: f32, len: f32, limit: f32| {
            let end = (p + len).min(limit).ceil() as u32;
            (p as u32 / TILE..end.div_ceil(TILE)).map(|i| i * TILE)
        };
        let source = Rc::downgrade(paragraph);
        let mut cache = self.0.borrow_mut();
        for y in offsets(start.y, visible.height, area.height) {
            for x in offsets(start.x, visible.width, area.width) {
                let offset = point(x as f32, y as f32);
                let extent = DeviceSize {
                    width: TILE.min(area.width.ceil() as u32 - x),
                    height: TILE.min(area.height.ceil() as u32 - y),
                };
                let tile = if let Some(i) = cache.iter().position(|t| {
                    t.source.ptr_eq(&source)
                        && t.height == rect.height
                        && t.angle == angle
                        && t.offset == [x, y]
                }) {
                    cache.remove(i).unwrap()
                } else {
                    let frame = Rect {
                        x: -area.x - offset.x,
                        y: -area.y - offset.y,
                        ..frame
                    };
                    let image =
                        render_tile(paragraph.clone(), frame, angle, color.clone(), extent)?;
                    let pixels = extent.width * extent.height;
                    cache.retain(|t| t.source.strong_count() > 0);
                    let mut total = pixels + cache.iter().map(|t| t.pixels).sum::<u32>();
                    while total > MAX_PIXELS || cache.len() >= 256 {
                        total -= cache.pop_front().unwrap().pixels;
                    }
                    Tile {
                        source: source.clone(),
                        height: rect.height,
                        angle,
                        offset: [x, y],
                        pixels,
                        image,
                    }
                };
                cx.paint_tile(origin(at + offset), extent.at_unit_scale(), &tile.image)?;
                cache.push_back(tile);
            }
        }
        Ok(())
    }
}
