use super::{Effect, MAX_RADIUS};
use crate::paint::Rgba;
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(any(unix, windows), derive(schemars::JsonSchema))]
pub struct Glow {
    pub enabled: bool,
    #[cfg_attr(any(unix, windows), schemars(with = "[f32; 4]"))]
    pub color: Rgba,
    pub radius: f32,
    pub edge_width: f32,
    pub intensity: f32,
    pub threshold: f32,
}

impl Default for Glow {
    fn default() -> Self {
        Self {
            enabled: true,
            color: crate::paint::rgb(0x76deff),
            radius: 18.,
            edge_width: 1.5,
            intensity: 1.3,
            threshold: 0.5,
        }
    }
}

impl Glow {
    pub fn visible(&self) -> bool {
        self.enabled && self.radius > 0. && self.intensity > 0. && self.color.a > 0.
    }

    pub fn validate(&self) -> anyhow::Result<()> {
        anyhow::ensure!(
            (0. ..=MAX_RADIUS).contains(&self.radius)
                && (0. ..=self.radius).contains(&self.edge_width)
                && (0. ..=4.).contains(&self.intensity)
                && (0.001..=0.999).contains(&self.threshold)
                && [self.color.r, self.color.g, self.color.b, self.color.a]
                    .into_iter()
                    .all(|v| (0. ..=1.).contains(&v)),
            "Invalid contour glow"
        );
        Ok(())
    }

    /// Contour-light falloff, evaluated in document units for export.
    pub fn alpha(&self, distance: f32, pixel_size: f32) -> f32 {
        if !self.visible() || distance >= self.radius {
            return 0.;
        }
        let smooth = |a: f32, b: f32, v: f32| {
            let t = ((v - a) / (b - a)).clamp(0., 1.);
            t * t * (3. - 2. * t)
        };
        let core = 1. - smooth(0., self.edge_width.max(pixel_size * 0.5), distance);
        let spread = distance / self.radius;
        let halo = (-4. * spread * spread).exp() * (1. - smooth(0.7, 1., spread));
        (1. - (-self.intensity * (core * 1.8 + halo * 0.45)).exp()) * self.color.a
    }
}

pub fn padding(effects: &[Effect]) -> f32 {
    effects
        .iter()
        .filter_map(|e| match e {
            Effect::Glow(g) if g.visible() => Some(g.radius),
            _ => None,
        })
        .fold(0., f32::max)
}

/// Subpixel alpha crossings followed by jump flooding. Used by both SVG export
/// and software composition, including contours around interior holes.
pub fn distances(pixels: &[[u8; 4]], width: u32, threshold: f32) -> Vec<f32> {
    if pixels.is_empty() || width == 0 {
        return Vec::new();
    }
    let height = (pixels.len() / width as usize) as u32;
    let (w, h) = (width as i32, height as i32);
    let alpha = |x: i32, y: i32| {
        if x < 0 || y < 0 || x >= w || y >= h {
            0.
        } else {
            pixels[(y * w + x) as usize][3] as f32 / 255.
        }
    };
    let mut seeds = vec![[f32::INFINITY; 2]; (width * height) as usize];
    for y in 0..h {
        for x in 0..w {
            let a = alpha(x, y);
            let mut best = f32::INFINITY;
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let b = alpha(x + dx, y + dy);
                if (a >= threshold) != (b >= threshold) {
                    let t = ((threshold - a) / (b - a)).clamp(0., 1.);
                    if t < best {
                        best = t;
                        seeds[(y * w + x) as usize] =
                            [x as f32 + dx as f32 * t, y as f32 + dy as f32 * t];
                    }
                }
            }
        }
    }
    let mut output = seeds.clone();
    let mut step = width.max(height).next_power_of_two() / 2;
    while step > 0 {
        for y in 0..h {
            for x in 0..w {
                let index = (y * w + x) as usize;
                let mut best = f32::INFINITY;
                let mut nearest = [f32::INFINITY; 2];
                for dy in [-1, 0, 1] {
                    for dx in [-1, 0, 1] {
                        let (nx, ny) = (x + dx * step as i32, y + dy * step as i32);
                        if nx < 0 || ny < 0 || nx >= w || ny >= h {
                            continue;
                        }
                        let p = seeds[(ny * w + nx) as usize];
                        let d = (p[0] - x as f32).powi(2) + (p[1] - y as f32).powi(2);
                        if d < best {
                            best = d;
                            nearest = p;
                        }
                    }
                }
                output[index] = nearest;
            }
        }
        std::mem::swap(&mut seeds, &mut output);
        step /= 2;
    }
    seeds
        .into_iter()
        .enumerate()
        .map(|(i, p)| {
            let x = (i % width as usize) as f32;
            let y = (i / width as usize) as f32;
            (p[0] - x).hypot(p[1] - y)
        })
        .collect()
}
