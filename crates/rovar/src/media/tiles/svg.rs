use super::{PREVIEW_PIXELS, Region};
use anyhow::{Context as _, Result};
use resvg::{
    tiny_skia::{Color, Paint, PathBuilder, Pixmap, PixmapPaint, Rect, Transform},
    usvg,
};
use solor::ImageAsset;

pub(super) fn rasterize(
    tree: &usvg::Tree,
    region: Region,
    transform: Transform,
) -> Result<ImageAsset> {
    let mut output = Pixmap::new(region.width, region.height).context("Invalid SVG region")?;
    let large = region.extent.x * region.extent.y > PREVIEW_PIXELS as f32;
    if !large || !tree.filters().is_empty() {
        resvg::render(tree, transform, &mut output.as_mut());
    } else if draw_group(tree.root(), transform, &mut output, true).is_none() {
        // render_node cannot address nodes with a zero-width or zero-height
        // bounding box, including some stroked lines. Render the intact tree.
        output.fill(Color::TRANSPARENT);
        resvg::render(tree, transform, &mut output.as_mut());
    }
    let mut pixels = output.take();
    // Bicubic pattern sampling can overshoot alpha at translucent edges.
    if !tree.patterns().is_empty() {
        for p in pixels.as_chunks_mut::<4>().0 {
            let alpha = p[3];
            *p = p.map(|v| v.min(alpha));
        }
    }
    ImageAsset::from_premultiplied_rgba8(region.width, region.height, pixels)
}

// Let resvg shade one period of an axis-aligned background. A vertical
// gradient only needs a single column, even for a very large viewport.
fn repeated_fill(
    node: &usvg::Node,
    transform: Transform,
    at: Transform,
    output: &mut Pixmap,
    blank: bool,
) -> Option<()> {
    let usvg::Node::Path(path) = node else {
        return None;
    };
    if !path.is_visible() || transform.has_skew() || path.stroke().is_some() {
        return None;
    }
    let (width, height) = (output.width(), output.height());
    let (w, h) = match path.fill()?.paint() {
        usvg::Paint::LinearGradient(g) if g.x1() == g.x2() && !g.transform().has_skew() => {
            (1, height)
        }
        usvg::Paint::Pattern(p) if blank => {
            let cell = p.rect();
            let t = transform
                .pre_concat(p.transform())
                .pre_translate(cell.x(), cell.y());
            let (w, h) = (cell.width() * t.sx, cell.height() * t.sy);
            if t.has_skew() || [w, h, t.tx, t.ty].iter().any(|v| v.fract() != 0.) {
                return None;
            }
            (w as u32, h as u32)
        }
        _ => return None,
    };
    if w == 0 || h == 0 || w > width || h > height || w * h > width * height / 2 {
        return None;
    }
    let data = path.data();
    let rect = PathBuilder::from_rect(data.bounds());
    let bounds = data.bounds().transform(transform)?;
    if data.points() != rect.points()
        || data.verbs() != rect.verbs()
        || bounds.left() > 0.
        || bounds.right() < width as f32
        || (h < height && (bounds.top() > 0. || bounds.bottom() < height as f32))
    {
        return None;
    }
    let mut cell = Pixmap::new(w, h)?;
    resvg::render_node(node, at, &mut cell.as_mut())?;
    // With an existing backdrop, a partial alpha requires resvg's source-over
    // compositing. Transparent gradient rows simply leave that backdrop alone.
    if !blank && cell.pixels().iter().any(|p| !matches!(p.alpha(), 0 | 255)) {
        return None;
    }
    let width = width as usize;
    let pixels = output.pixels_mut();
    for (row, src) in pixels
        .chunks_exact_mut(width)
        .zip(cell.pixels().chunks_exact(w as usize))
    {
        if let [pixel] = src {
            if pixel.alpha() != 0 {
                row.fill(*pixel);
            }
        } else {
            for dst in row.chunks_mut(src.len()) {
                dst.copy_from_slice(&src[..dst.len()]);
            }
        }
    }
    // The first band already includes the horizontal repeats.
    let mut done = width * h as usize;
    while done < pixels.len() {
        pixels.copy_within(..done.min(pixels.len() - done), done);
        done *= 2;
    }
    Some(())
}

// A single solid stroke has no overlapping fills to composite. Apply its
// group opacity directly, keeping hairlines and complex paints in resvg.
fn draw_stroke(layer: &usvg::Group, local: Transform, output: &mut Pixmap) -> bool {
    let (sx, sy) = local.get_scale();
    if let [usvg::Node::Path(path)] = layer.children()
        && path.is_visible()
        && path.fill().is_none()
        && let Some(stroke) = path.stroke()
        && stroke.opacity().get() == 1.
        && stroke.width().get() * sx.min(sy) >= 1.
        && let usvg::Paint::Color(color) = stroke.paint()
    {
        let mut paint = Paint {
            anti_alias: path.rendering_mode().use_shape_antialiasing(),
            ..Default::default()
        };
        paint.set_color_rgba8(color.red, color.green, color.blue, layer.opacity().to_u8());
        output.stroke_path(path.data(), &paint, &stroke.to_tiny_skia(), local, None);
        true
    } else {
        false
    }
}

// resvg allows isolated layers up to five times the output size on each
// axis. For plain opacity groups only the visible pixels can contribute.
fn draw_group(
    group: &usvg::Group,
    transform: Transform,
    output: &mut Pixmap,
    blank: bool,
) -> Option<()> {
    let viewport = Rect::from_xywh(0., 0., output.width() as f32, output.height() as f32)?;
    for (i, node) in group.children().iter().enumerate() {
        let blank = blank && i == 0;
        if let usvg::Node::Group(layer) = node {
            let local = transform.pre_concat(layer.transform());
            if !layer.should_isolate() {
                draw_group(layer, local, output, blank)?;
                continue;
            }
            if layer.mask().is_none()
                && layer.clip_path().is_none()
                && layer.blend_mode() == usvg::BlendMode::Normal
            {
                let bounds = layer
                    .layer_bounding_box()
                    .transform(local)?
                    .to_rect()
                    .outset(2., 2.)?;
                if bounds.intersect(&viewport).is_none() || draw_stroke(layer, local, output) {
                    continue;
                }
                if bounds.width() * bounds.height() > 2. * viewport.width() * viewport.height() {
                    let mut buffer = Pixmap::new(output.width(), output.height())?;
                    draw_group(layer, local, &mut buffer, true)?;
                    let paint = PixmapPaint {
                        opacity: layer.opacity().get(),
                        ..Default::default()
                    };
                    output.draw_pixmap(0, 0, buffer.as_ref(), &paint, Transform::identity(), None);
                    continue;
                }
            }
        }
        // render_node places the node at (0, 0) relative to its layer bounds.
        let b = node.abs_layer_bounding_box()?;
        let at = transform.pre_translate(b.x(), b.y());
        if repeated_fill(node, transform, at, output, blank).is_some() {
            continue;
        }
        resvg::render_node(node, at, &mut output.as_mut())?;
    }
    Some(())
}
