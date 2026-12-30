use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Svg {
    pub width: u32,
    pub height: u32,
    pub size: [f32; 2],
    pub source: String,
    pub editable: Result<Vec<Node>, String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Node {
    Group {
        name: String,
        opacity: f32,
        children: Vec<Node>,
    },
    Path {
        name: String,
        color: [f32; 4],
        points: Vec<Point>,
        closed: bool,
        stroke_width: Option<f32>,
    },
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Point {
    pub anchor: [f32; 2],
    pub incoming: [f32; 2],
    pub outgoing: [f32; 2],
}

#[cfg(feature = "parse")]
mod parse;
#[cfg(feature = "parse")]
pub use parse::{editable, parse, parse_tree};
#[cfg(feature = "parse")]
pub const IMPORT_LIMIT: usize = 16 * 1024 * 1024;

/// Render an SVG as outlined vector artwork or an RGBA PNG.
#[cfg(feature = "render")]
pub fn render(
    svg: &str,
    [width, height]: [u32; 2],
    scale: f32,
    preview: bool,
    vector: bool,
    options: &resvg::usvg::Options<'_>,
) -> Result<Vec<u8>, String> {
    if !vector
        && (width == 0
            || height == 0
            || width > 16384
            || height > 16384
            || u64::from(width) * u64::from(height) > 64_000_000
            || !scale.is_finite()
            || scale <= 0.)
    {
        return Err("Invalid render dimensions".into());
    }
    let tree = resvg::usvg::Tree::from_str(svg, options).map_err(|e| e.to_string())?;
    if vector {
        return Ok(tree
            .to_string(&resvg::usvg::WriteOptions::default())
            .into_bytes());
    }
    let mut pixels =
        resvg::tiny_skia::Pixmap::new(width, height).ok_or("Invalid render dimensions")?;
    if preview {
        pixels.fill(resvg::tiny_skia::Color::from_rgba8(18, 20, 25, 255));
    }
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(scale, scale),
        &mut pixels.as_mut(),
    );
    pixels.encode_png().map_err(|e| e.to_string())
}
