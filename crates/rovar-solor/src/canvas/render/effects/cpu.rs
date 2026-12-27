use image::{GrayImage, RgbaImage, imageops::fast_blur};
use rovar_core::{
    effects::{Glow, Shadow, ShadowKind, backdrop::Filter, glow::distances},
    geometry::Rect,
    paint::Rgba,
};
use solor::{CpuSubtreeFilter, FilterRegion};
use std::collections::VecDeque;

type Pixel = [u8; 4];

pub(super) fn blur(pixels: &mut [Pixel], area: FilterRegion, radius: f32) {
    let width = area.extent.width;
    let height = area.extent.height;
    let image = RgbaImage::from_raw(width, height, pixels.as_flattened().to_vec())
        .expect("tightly packed RGBA filter region");
    let blurred = fast_blur(&image, radius * 0.5 * area.scale.0 as f32);
    pixels.as_flattened_mut().copy_from_slice(blurred.as_raw());
}

fn tint(color: Rgba, alpha: f32) -> Pixel {
    let a = (alpha * 255.).round() as u8;
    [color.r, color.g, color.b, 1.].map(|v| (v * a as f32).round() as u8)
}

pub(super) fn glow(g: Glow, zoom: f32) -> CpuSubtreeFilter {
    CpuSubtreeFilter::new(move |pixels, area, _| {
        let pixel = 1. / (zoom * area.scale.0 as f32);
        let field = distances(pixels, area.extent.width, g.threshold);
        for (out, d) in pixels.iter_mut().zip(field) {
            *out = tint(g.color, g.alpha(d * pixel, pixel));
        }
    })
}

// A sliding extremum on each axis keeps spread independent of the zoomed radius.
fn spread(alpha: &mut [u8], w: usize, h: usize, amount: f32) {
    let radius = amount.abs().round() as usize;
    if radius == 0 {
        return;
    }
    let dilate = amount > 0.;
    let mut queue = VecDeque::<(usize, u8)>::new();
    for (rows, cols, step, stride) in [(h, w, 1, w), (w, h, w, 1)] {
        for i in 0..rows {
            queue.clear();
            let mut right = 0;
            for x in 0..cols {
                while right < (x + radius + 1).min(cols) {
                    let value = alpha[i * stride + right * step];
                    while queue
                        .back()
                        .is_some_and(|&(_, a)| if dilate { a <= value } else { a >= value })
                    {
                        queue.pop_back();
                    }
                    queue.push_back((right, value));
                    right += 1;
                }
                while queue.front().is_some_and(|&(p, _)| p + radius < x) {
                    queue.pop_front();
                }
                alpha[i * stride + x * step] = if !dilate && (x < radius || x + radius >= cols) {
                    0
                } else {
                    queue[0].1
                };
            }
        }
    }
}

pub(super) fn shadow(shadow: Shadow, zoom: f32) -> CpuSubtreeFilter {
    CpuSubtreeFilter::new(move |pixels, area, _| {
        let scale = zoom * area.scale.0 as f32;
        let (w, h) = (area.extent.width, area.extent.height);
        let inner = shadow.kind == ShadowKind::Inner;
        let mut alpha: Vec<_> = pixels.iter().map(|p| p[3]).collect();
        spread(
            &mut alpha,
            w as usize,
            h as usize,
            shadow.spread * scale * if inner { -1. } else { 1. },
        );
        if shadow.blur > 0. {
            let mask = GrayImage::from_raw(w, h, alpha).expect("one alpha per pixel");
            alpha = fast_blur(&mask, shadow.blur * 0.5 * scale).into_raw();
        }
        let sample = |x: i32, y: i32| {
            if (0..w as i32).contains(&x) && (0..h as i32).contains(&y) {
                alpha[y as usize * w as usize + x as usize] as f32 / 255.
            } else {
                0.
            }
        };
        let dx = -shadow.x * scale;
        let dy = -shadow.y * scale;
        let (fx, fy) = (dx - dx.floor(), dy - dy.floor());
        for (i, out) in pixels.iter_mut().enumerate() {
            let x = (i % w as usize) as i32 + dx.floor() as i32;
            let y = (i / w as usize) as i32 + dy.floor() as i32;
            let row = |y| sample(x, y) * (1. - fx) + sample(x + 1, y) * fx;
            let alpha = row(y) * (1. - fy) + row(y + 1) * fy;
            let alpha = if inner {
                out[3] as f32 / 255. * (1. - alpha)
            } else {
                alpha
            };
            *out = tint(shadow.color, alpha * shadow.color.a);
        }
    })
}

pub(super) fn background(filter: Filter, region: Rect, clip: Rect) -> CpuSubtreeFilter {
    CpuSubtreeFilter::new(move |pixels, area, _| {
        // The software renderer reuses the parent surface outside a clipped group.
        // Keep the centered sampling domain, but never read the surrounding UI.
        let scale = area.scale.0 as f32;
        if region.intersect(clip) != region {
            let range = |start: f32, length: f32, offset: f64, limit: u32| {
                let edge =
                    |v: f32| ((v * scale - offset as f32).round() as usize).min(limit as usize);
                edge(start)..edge(start + length)
            };
            let xs = range(
                clip.x - region.x,
                clip.width,
                area.offset[0],
                area.extent.width,
            );
            let ys = range(
                clip.y - region.y,
                clip.height,
                area.offset[1],
                area.extent.height,
            );
            for (y, row) in pixels.chunks_mut(area.extent.width as usize).enumerate() {
                if ys.contains(&y) {
                    row[..xs.start].fill([0; 4]);
                    row[xs.end..].fill([0; 4]);
                } else {
                    row.fill([0; 4]);
                }
            }
        }
        let original = pixels.to_vec();
        blur(pixels, area, filter.radius);
        let r = filter.region;
        let (s, c) = r.rotation.to_radians().sin_cos();
        let half = [r.rect.width * 0.5, r.rect.height * 0.5].map(|v| v.max(0.00001));
        let [w, h] = half;
        let left = (area.offset[0] as f32 + 0.5) / scale - area.size.width.get() * 0.5;
        let top = (area.offset[1] as f32 + 0.5) / scale - area.size.height.get() * 0.5;
        for (i, (out, src)) in pixels.iter_mut().zip(original).enumerate() {
            let dx = left + (i % area.extent.width as usize) as f32 / scale;
            let dy = top + (i / area.extent.width as usize) as f32 / scale;
            let (x, y) = (c * dx + s * dy, c * dy - s * dx);
            let distance = if r.ellipse {
                let a = (x / w).hypot(y / h);
                let b = (x / (w * w)).hypot(y / (h * h));
                if b < 0.00001 {
                    -w.min(h)
                } else {
                    a * (a - 1.) / b
                }
            } else {
                let corner = if y < 0. {
                    usize::from(x >= 0.)
                } else {
                    2 + usize::from(x < 0.)
                };
                let radius = r.corners[corner];
                let (qx, qy) = (x.abs() - w + radius, y.abs() - h + radius);
                qx.max(0.).hypot(qy.max(0.)) + qx.max(qy).min(0.) - radius
            };
            let t = (0.5 - distance * scale).clamp(0., 1.);
            let coverage = t * t * (3. - 2. * t) * filter.opacity;
            for (channel, value) in out.iter_mut().zip(src) {
                *channel =
                    (value as f32 + (*channel as f32 - value as f32) * coverage).round() as u8;
            }
        }
    })
}
