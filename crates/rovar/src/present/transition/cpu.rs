use super::Mode;
use solor::FilterRegion;
use std::f32::consts::PI;

type Pixel = [u8; 4];

fn mix(a: Pixel, b: Pixel, t: f32) -> Pixel {
    std::array::from_fn(|i| (a[i] as f32 * (1. - t) + b[i] as f32 * t + 0.5) as u8)
}

fn over(a: Pixel, b: Pixel, opacity: f32) -> Pixel {
    let inv = 1. - b[3] as f32 * (opacity / 255.);
    std::array::from_fn(|i| (a[i] as f32 * inv + b[i] as f32 * opacity + 0.5) as u8)
}

fn grain(x: u32, y: u32) -> f32 {
    let h = x
        .wrapping_mul(0x9e3779b9)
        .wrapping_add(y.wrapping_mul(0x85ebca6b));
    let h = (h ^ (h >> 16)).wrapping_mul(0x7feb352d);
    (h ^ (h >> 15)) as f32 / u32::MAX as f32
}

pub(super) fn compose(
    mode: Mode,
    first: &[Pixel],
    second: &[Pixel],
    out: &mut [Pixel],
    region: FilterRegion,
    [t, _, dx, dy]: [f32; 4],
) {
    if t <= 0. || t >= 1. {
        out.copy_from_slice(if t <= 0. { first } else { second });
        return;
    }
    let w = region.extent.width as usize;
    let h = region.extent.height as usize;
    if w == 0 || h == 0 {
        return;
    }
    let sx = region.size.width.get().max(1.);
    let sy = region.size.height.get().max(1.);
    let scale = region.scale.0 as f32;
    let (ox, oy) = (region.offset[0] as f32, region.offset[1] as f32);
    let (width, height) = (sx * scale, sy * scale);
    let sample = |image: &[Pixel], u: f32, v: f32| {
        let x = u * width - ox;
        let y = v * height - oy;
        if x < 0. || x >= w as f32 || y < 0. || y >= h as f32 {
            [0; 4]
        } else {
            image[(y as usize) * w + x as usize]
        }
    };
    let sin = (t * PI).sin();
    let flip = (t * PI).cos().abs().max(0.001);
    let tilt = (t * 2. * PI).sin() * 0.55;
    let blur = (sin * 5. * scale).round() as isize;
    let grid_x = (sx / (1. + sin * 40.)).max(1.);
    let grid_y = (sy / (1. + sin * 40.)).max(1.);
    let from = (-t * 0.25).sin_cos();
    let to = ((1. - t) * 0.25).sin_cos();
    let spin = |pixels: &[Pixel], u: f32, v: f32, (s, c): (f32, f32), zoom: f32| {
        let (x, y) = ((u - 0.5) * sx, (v - 0.5) * sy);
        sample(
            pixels,
            (c * x - s * y) / (sx * zoom) + 0.5,
            (s * x + c * y) / (sy * zoom) + 0.5,
        )
    };
    for (y, row) in out.chunks_exact_mut(w).enumerate() {
        let v = (oy + y as f32 + 0.5) / height;
        for (x, dst) in row.iter_mut().enumerate() {
            let u = (ox + x as f32 + 0.5) / width;
            let i = y * w + x;
            *dst = match mode {
                Mode::Slide | Mode::Push => {
                    let a = if matches!(mode, Mode::Push) {
                        sample(first, u - dx * t, v - dy * t)
                    } else {
                        first[i]
                    };
                    over(a, sample(second, u + dx * (1. - t), v + dy * (1. - t)), 1.)
                }
                Mode::ZoomIn | Mode::ZoomOut => {
                    let (base, top, alpha) = if matches!(mode, Mode::ZoomIn) {
                        (first[i], second, t)
                    } else {
                        (second[i], first, 1. - t)
                    };
                    let zoom = 0.65 + 0.35 * alpha;
                    over(
                        base,
                        sample(top, (u - 0.5) / zoom + 0.5, (v - 0.5) / zoom + 0.5),
                        alpha,
                    )
                }
                Mode::Rotate => mix(
                    spin(first, u, v, from, 1. + t * 0.15),
                    spin(second, u, v, to, 0.85 + t * 0.15),
                    t,
                ),
                Mode::Flip => {
                    let (x, y) = (u - 0.5, v - 0.5);
                    let along = x * dx + y * dy;
                    let d = (flip - tilt * along).max(0.001);
                    let project =
                        |x: f32, axis: f32| (x * flip + axis * along * (1. - flip)) / d + 0.5;
                    let mut pixel = sample(
                        if t < 0.5 { first } else { second },
                        project(x, dx),
                        project(y, dy),
                    );
                    for c in &mut pixel[..3] {
                        *c = (*c as f32 * (0.7 + flip * 0.3) + 0.5) as u8;
                    }
                    pixel
                }
                Mode::Pixelate => {
                    let cell = |v: f32, n: f32| ((v * n).floor() + 0.5) / n;
                    let (x, y) = (cell(u, grid_x), cell(v, grid_y));
                    mix(sample(first, x, y), sample(second, x, y), t)
                }
                Mode::Noise => {
                    let value = grain((u * sx) as u32, (v * sy) as u32);
                    let k = ((1.06 * t - value) / 0.06).clamp(0., 1.);
                    mix(first[i], second[i], k * k * (3. - 2. * k))
                }
                Mode::Blur => {
                    let mut sum = [0u16; 4];
                    for dy in [-blur, 0, blur] {
                        let row = y.saturating_add_signed(dy).min(h - 1) * w;
                        for dx in [-blur, 0, blur] {
                            let i = row + x.saturating_add_signed(dx).min(w - 1);
                            let c = mix(first[i], second[i], t);
                            for k in 0..4 {
                                sum[k] += u16::from(c[k]);
                            }
                        }
                    }
                    sum.map(|v| ((v + 4) / 9) as u8)
                }
            }
        }
    }
}
