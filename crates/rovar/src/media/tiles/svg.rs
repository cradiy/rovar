use super::{PREVIEW_PIXELS, Region};
use anyhow::{Context as _, Result};
use resvg::{
    tiny_skia::{Color, Paint, Pixmap, PixmapPaint, Rect, Transform},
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
    } else if draw_group(tree.root(), transform, &mut output).is_none() {
        // render_node cannot address nodes with a zero-width or zero-height
        // bounding box, including some stroked lines. Render the intact tree.
        output.fill(Color::TRANSPARENT);
        resvg::render(tree, transform, &mut output.as_mut());
    }
    ImageAsset::from_premultiplied_rgba8(region.width, region.height, output.take())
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
fn draw_group(group: &usvg::Group, transform: Transform, output: &mut Pixmap) -> Option<()> {
    let viewport = Rect::from_xywh(0., 0., output.width() as f32, output.height() as f32)?;
    for node in group.children() {
        if let usvg::Node::Group(layer) = node {
            let local = transform.pre_concat(layer.transform());
            if !layer.should_isolate() {
                draw_group(layer, local, output)?;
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
                    draw_group(layer, local, &mut buffer)?;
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
        resvg::render_node(node, at, &mut output.as_mut())?;
    }
    Some(())
}
