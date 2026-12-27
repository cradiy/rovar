pub mod layers;
pub mod styles;
use crate::{
    geometry::{Point, point},
    shape::StrokeAlign,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "[f32;4]", into = "[f32;4]")]
pub struct Rgba {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Rgba {
    pub fn opacity(mut self, factor: f32) -> Self {
        self.a *= factor.clamp(0., 1.);
        self
    }
}

impl TryFrom<[f32; 4]> for Rgba {
    type Error = &'static str;
    fn try_from(channels: [f32; 4]) -> Result<Self, Self::Error> {
        if !channels.iter().all(|v| (0. ..=1.).contains(v)) {
            return Err("Invalid color");
        }
        let [r, g, b, a] = channels;
        Ok(Self { r, g, b, a })
    }
}

impl From<Rgba> for [f32; 4] {
    fn from(c: Rgba) -> Self {
        [c.r, c.g, c.b, c.a]
    }
}
impl From<Rgba> for u32 {
    fn from(c: Rgba) -> Self {
        u32::from_be_bytes(<[f32; 4]>::from(c).map(|v| (v * 255.) as u8))
    }
}
pub fn parse_hex(hex: &str) -> Option<Rgba> {
    if !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let value = u32::from_str_radix(hex, 16).ok()?;
    match hex.len() {
        6 => Some(rgb(value)),
        8 => Some(rgba(value)),
        _ => None,
    }
}

pub fn hex(color: Rgba) -> String {
    format!(
        "#{:02X}{:02X}{:02X}{:02X}",
        (color.r * 255.).round() as u8,
        (color.g * 255.).round() as u8,
        (color.b * 255.).round() as u8,
        (color.a * 255.).round() as u8
    )
}

pub fn rgb(hex: u32) -> Rgba {
    rgba((hex << 8) | 255)
}
pub fn rgba(hex: u32) -> Rgba {
    let [r, g, b, a] = hex.to_be_bytes().map(|v| v as f32 / 255.);
    Rgba { r, g, b, a }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize, Serialize)]
#[cfg_attr(any(unix, windows), derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum GradientKind {
    #[default]
    Linear,
    Radial,
    Angular,
    Diamond,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(any(unix, windows), derive(schemars::JsonSchema))]
pub enum FillMode {
    #[default]
    Solid,
    Linear,
    Image,
    Points(PointGradient),
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(any(unix, windows), derive(schemars::JsonSchema))]
pub struct GradientStop {
    pub id: usize,
    pub position: f32,
    /// Relative 50% mix point in the segment leading to the next stop.
    #[serde(default = "default_midpoint")]
    pub midpoint: f32,
    #[cfg_attr(any(unix, windows), schemars(with = "[f32; 4]"))]
    pub color: Rgba,
}

fn default_midpoint() -> f32 {
    0.5
}

pub fn default_seam_width() -> f32 {
    0.12
}

pub fn midpoint_weight(position: f32, midpoint: f32) -> f32 {
    let t = position.clamp(0., 1.);
    if midpoint == 0.5 || t == 0. || t == 1. {
        t
    } else {
        t.powf(0.5_f32.ln() / midpoint.ln())
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(any(unix, windows), derive(schemars::JsonSchema))]
pub struct LinearGradient {
    pub angle: f32,
    #[cfg_attr(any(unix, windows), schemars(with = "String"))]
    pub kind: GradientKind,
    #[serde(default = "default_seam_width")]
    pub seam_width: f32,
    stops: Vec<GradientStop>,
    next_id: usize,
}

impl Default for LinearGradient {
    fn default() -> Self {
        Self {
            angle: 90.,
            kind: GradientKind::Linear,
            seam_width: default_seam_width(),
            stops: vec![
                GradientStop {
                    id: 0,
                    position: 0.,
                    midpoint: 0.5,
                    color: rgb(0xffffff),
                },
                GradientStop {
                    id: 1,
                    position: 1.,
                    midpoint: 0.5,
                    color: rgb(0xd9d9d9),
                },
            ],
            next_id: 2,
        }
    }
}

impl LinearGradient {
    #[cfg(any(unix, windows))]
    pub fn from_stops(
        angle: f32,
        kind: GradientKind,
        seam_width: f32,
        stops: Vec<GradientStop>,
    ) -> anyhow::Result<Self> {
        let next_id = stops
            .iter()
            .map(|stop| stop.id)
            .max()
            .unwrap_or(0)
            .checked_add(1)
            .ok_or_else(|| anyhow::anyhow!("Gradient stop ID exhausted"))?;
        let gradient = Self {
            angle,
            kind,
            seam_width,
            stops,
            next_id,
        };
        gradient.validate()?;
        Ok(gradient)
    }
    pub fn validate(&self) -> anyhow::Result<()> {
        anyhow::ensure!(self.stops.len() >= 2, "Invalid gradient stop count");
        let mut ids = std::collections::BTreeSet::new();
        for stop in &self.stops {
            anyhow::ensure!(
                ids.insert(stop.id)
                    && stop.id < self.next_id
                    && stop.position.is_finite()
                    && (0. ..=1.).contains(&stop.position),
                "Invalid gradient stop"
            );
            anyhow::ensure!(
                (0.01..=0.99).contains(&stop.midpoint),
                "Invalid gradient midpoint"
            );
        }
        anyhow::ensure!(self.angle.is_finite(), "Invalid gradient angle");
        anyhow::ensure!(
            (0. ..=0.5).contains(&self.seam_width),
            "Invalid angular seam width"
        );
        Ok(())
    }
    pub fn stops(&self) -> &[GradientStop] {
        &self.stops
    }

    pub fn stop(&self, id: usize) -> Option<&GradientStop> {
        self.stops.iter().find(|s| s.id == id)
    }

    pub fn stop_mut(&mut self, id: usize) -> Option<&mut GradientStop> {
        self.stops.iter_mut().find(|s| s.id == id)
    }

    pub fn set_midpoint(&mut self, id: usize, value: f32) -> bool {
        if !(0.01..=0.99).contains(&value) {
            return false;
        }
        let count = self.stops.len();
        let Some(stop) = self.stops[..count - 1].iter_mut().find(|s| s.id == id) else {
            return false;
        };
        stop.midpoint = value;
        true
    }

    pub fn sample(&self, position: f32) -> Rgba {
        if position < self.stops[0].position {
            return self.stops[0].color;
        }
        for pair in self.stops.windows(2) {
            let [a, b] = [pair[0], pair[1]];
            if position < b.position {
                let t = midpoint_weight(
                    (position - a.position) / (b.position - a.position),
                    a.midpoint,
                );
                let mix = |x, y| x + (y - x) * t;
                return Rgba {
                    r: mix(a.color.r, b.color.r),
                    g: mix(a.color.g, b.color.g),
                    b: mix(a.color.b, b.color.b),
                    a: mix(a.color.a, b.color.a),
                };
            }
        }
        self.stops.last().unwrap().color
    }

    pub fn sample_angular(&self, position: f32) -> Rgba {
        let position = position.rem_euclid(1.);
        let half = self.seam_width * 0.5;
        if self.seam_width == 0. || (half..=1. - half).contains(&position) {
            return self.sample(position);
        }
        let from = self.sample(1. - half);
        let to = self.sample(half);
        let wrapped = if position < half {
            position
        } else {
            position - 1.
        };
        let t = ((wrapped + half) / self.seam_width).clamp(0., 1.);
        let weight = t * t * (3. - 2. * t);
        let mix = |a, b| a + (b - a) * weight;
        Rgba {
            r: mix(from.r, to.r),
            g: mix(from.g, to.g),
            b: mix(from.b, to.b),
            a: mix(from.a, to.a),
        }
    }

    pub fn set_number(
        &mut self,
        stop: usize,
        property: super::property::Property,
        value: f32,
    ) -> bool {
        use super::property::Property::*;
        match property {
            GradientAngle if property.accepts_number(value) => self.angle = value,
            GradientSeam if property.accepts_number(value) => self.seam_width = value / 100.,
            GradientPosition => return self.set_position(stop, value / 100.),
            _ => return false,
        }
        true
    }

    pub fn set_position(&mut self, id: usize, position: f32) -> bool {
        if !position.is_finite() || !(0. ..=1.).contains(&position) {
            return false;
        }
        let Some(stop) = self.stop_mut(id) else {
            return false;
        };
        stop.position = position;
        self.stops.sort_by(|a, b| a.position.total_cmp(&b.position));
        true
    }

    pub fn add_stop(&mut self) -> Option<usize> {
        // Sample the largest interval in sRGB before splitting it.
        let pair = self.stops.windows(2).max_by(|a, b| {
            (a[1].position - a[0].position).total_cmp(&(b[1].position - b[0].position))
        })?;
        self.add_stop_at((pair[0].position + pair[1].position) * 0.5)
    }

    pub fn add_stop_at(&mut self, position: f32) -> Option<usize> {
        if !position.is_finite() || !(0. ..=1.).contains(&position) {
            return None;
        }
        let color = self.sample(position);
        let id = self.next_id;
        self.next_id += 1;
        self.stops.push(GradientStop {
            id,
            position,
            midpoint: 0.5,
            color,
        });
        self.stops.sort_by(|a, b| a.position.total_cmp(&b.position));
        Some(id)
    }

    pub fn remove_stop(&mut self, id: usize) -> bool {
        if self.stops.len() <= 2 {
            return false;
        }
        let count = self.stops.len();
        self.stops.retain(|s| s.id != id);
        self.stops.len() != count
    }

    pub fn reverse(&mut self) {
        let midpoints: Vec<_> = self
            .stops
            .windows(2)
            .map(|pair| 1. - pair[0].midpoint)
            .collect();
        for stop in &mut self.stops {
            stop.position = 1. - stop.position;
        }
        self.stops.reverse();
        for (stop, midpoint) in self.stops.iter_mut().zip(midpoints.into_iter().rev()) {
            stop.midpoint = midpoint;
        }
        self.stops.last_mut().unwrap().midpoint = 0.5;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(any(unix, windows), derive(schemars::JsonSchema))]
pub struct GradientPoint {
    #[cfg_attr(
        any(unix, windows),
        schemars(with = "std::collections::BTreeMap<String, f32>")
    )]
    pub position: Point,
    #[cfg_attr(any(unix, windows), schemars(with = "[f32; 4]"))]
    pub color: Rgba,
    pub radius: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(any(unix, windows), derive(schemars::JsonSchema))]
pub struct PointGradient {
    pub points: [GradientPoint; 4],
}

impl Default for PointGradient {
    fn default() -> Self {
        Self {
            points: [
                (0.15, 0.2, 0xffb178),
                (0.8, 0.15, 0xf36c98),
                (0.25, 0.85, 0x6053cc),
                (0.85, 0.8, 0x91cce5),
            ]
            .map(|(x, y, color)| GradientPoint {
                position: point(x, y),
                color: rgb(color),
                radius: 0.65,
            }),
        }
    }
}

impl PointGradient {
    pub fn validate(&self) -> anyhow::Result<()> {
        for p in self.points {
            anyhow::ensure!(
                [
                    p.position.x,
                    p.position.y,
                    p.color.r,
                    p.color.g,
                    p.color.b,
                    p.color.a
                ]
                .into_iter()
                .all(|v| v.is_finite() && (0. ..=1.).contains(&v))
                    && (0.01..=4.).contains(&p.radius),
                "Invalid gradient point"
            );
        }
        Ok(())
    }

    /// Same normalized, premultiplied blend as the GPU surface, without dithering.
    pub fn sample(&self, uv: Point, width: f32, height: f32) -> Rgba {
        let edge = width.min(height).max(f32::EPSILON);
        let distances = self.points.map(|p| {
            let x = (uv.x - p.position.x) * width / edge / p.radius;
            let y = (uv.y - p.position.y) * height / edge / p.radius;
            2. * (x * x + y * y)
        });
        let nearest = distances.into_iter().fold(f32::INFINITY, f32::min);
        let mut rgba = [0.; 4];
        let mut total = 0.;
        for (p, distance) in self.points.iter().zip(distances) {
            let weight = (nearest - distance).exp();
            total += weight;
            for (target, source) in rgba.iter_mut().zip([
                p.color.r * p.color.a,
                p.color.g * p.color.a,
                p.color.b * p.color.a,
                p.color.a,
            ]) {
                *target += source * weight;
            }
        }
        if rgba[3] <= 0. {
            return Rgba::default();
        }
        Rgba {
            r: rgba[0] / rgba[3],
            g: rgba[1] / rgba[3],
            b: rgba[2] / rgba[3],
            a: rgba[3] / total,
        }
    }

    pub fn set_number(
        &mut self,
        index: usize,
        property: super::property::Property,
        value: f32,
    ) -> bool {
        use super::property::Property::*;
        let Some(p) = self.points.get_mut(index) else {
            return false;
        };
        match property {
            PointX if (0. ..=100.).contains(&value) => p.position.x = value / 100.,
            PointY if (0. ..=100.).contains(&value) => p.position.y = value / 100.,
            PointRadius if (1. ..=400.).contains(&value) => p.radius = value / 100.,
            _ => return false,
        }
        true
    }
}
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Stroke {
    #[serde(default)]
    pub hidden: bool,
    #[serde(default = "opacity")]
    pub opacity: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color_style: Option<String>,
    pub enabled: bool,
    pub width: f32,
    pub align: StrokeAlign,
    pub color: Rgba,
    pub fill_mode: FillMode,
    pub gradient: LinearGradient,
}

impl Default for Stroke {
    fn default() -> Self {
        Self {
            opacity: 1.,
            hidden: false,
            color_style: None,
            enabled: false,
            width: 1.,
            align: StrokeAlign::Inside,
            color: rgb(0x27232f),
            fill_mode: FillMode::Solid,
            gradient: LinearGradient::default(),
        }
    }
}

impl Stroke {
    pub fn outset(&self) -> f32 {
        if !self.enabled {
            return 0.;
        }
        self.align.outset(self.width)
    }
}

pub type Palette = BTreeMap<String, ColorStyle>;
pub const DEFAULT_STYLE_COLOR: u32 = 0xb4a2ee;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ColorStyle {
    pub name: String,
    pub color: Rgba,
    pub gradient: Option<LinearGradient>,
}

impl ColorStyle {
    pub fn apply(&self, color: &mut Rgba, mode: &mut FillMode, gradient: &mut LinearGradient) {
        *color = self.color;
        *mode = if let Some(value) = &self.gradient {
            *gradient = value.clone();
            FillMode::Linear
        } else {
            FillMode::Solid
        };
    }

    pub fn validate(&self) -> anyhow::Result<()> {
        anyhow::ensure!(
            !self.name.trim().is_empty() && self.name.chars().count() <= 200,
            "Color name must contain 1–200 characters"
        );
        anyhow::ensure!(
            [self.color.r, self.color.g, self.color.b, self.color.a]
                .iter()
                .all(|v| v.is_finite() && (0. ..=1.).contains(v)),
            "Invalid color"
        );
        if let Some(gradient) = &self.gradient {
            gradient.validate()?;
            anyhow::ensure!(
                gradient
                    .stops()
                    .iter()
                    .all(|s| [s.color.r, s.color.g, s.color.b, s.color.a]
                        .iter()
                        .all(|v| v.is_finite() && (0. ..=1.).contains(v))),
                "Invalid gradient color"
            );
        }
        Ok(())
    }
}

pub fn opacity() -> f32 {
    1.
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(bound(serialize = "", deserialize = ""))]
pub struct Fill<A> {
    pub enabled: bool,
    #[serde(default)]
    pub hidden: bool,
    #[serde(default = "opacity")]
    pub opacity: f32,
    pub color_style: Option<String>,
    pub color: Rgba,
    pub fill_mode: FillMode,
    pub gradient: LinearGradient,
    pub image_fill: crate::image_fill::ImageFill<A>,
    pub image_hash: Option<String>,
}

impl<A> Fill<A> {
    pub fn validate(&self) -> anyhow::Result<()> {
        self.gradient.validate()?;
        anyhow::ensure!((0. ..=1.).contains(&self.opacity), "Invalid paint opacity");
        self.image_fill.placement.validate()?;
        anyhow::ensure!(
            [
                self.color.r,
                self.color.g,
                self.color.b,
                self.color.a,
                self.image_fill.opacity
            ]
            .into_iter()
            .all(|v| v.is_finite() && (0. ..=1.).contains(&v)),
            "Invalid paint layer"
        );
        anyhow::ensure!(
            self.image_hash
                .as_ref()
                .is_none_or(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit())),
            "Invalid paint image"
        );
        if let FillMode::Points(g) = self.fill_mode {
            g.validate()?;
        }
        Ok(())
    }
}

pub fn enabled() -> bool {
    true
}
