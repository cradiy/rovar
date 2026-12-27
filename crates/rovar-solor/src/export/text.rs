use crate::canvas::typography;
use anyhow::{Context as _, Result};
use rovar_core::{
    document::Text,
    geometry::{Rect, union},
    paint::FillMode,
    text::layout::TextFragment,
};
use solor::{
    TextShaper,
    layout::Query,
    px,
    text::{FontFace, Glyph},
};
use std::{ops::Range, sync::Arc};
use ttf_parser::{Face, GlyphId, LineMetrics, OutlineBuilder};

/// Keep only the positioned glyphs and font bytes needed on the export worker.
#[derive(Clone)]
pub struct Run {
    face: FontFace,
    glyphs: Arc<[Glyph]>,
    range: Range<usize>,
}

pub fn fragments(shaper: &TextShaper, text: &Text) -> Result<Vec<TextFragment<Run>>> {
    let styles = &text.styles;
    let runs = typography::runs(styles, 1.);
    let paragraph = shaper.shape_text_runs(
        text.content.clone(),
        &typography::attributes(&styles.default, 1.),
        &runs.fonts,
        Query::Exact(px(text.rect.width.max(1.))),
    )?;
    let mut fragments = Vec::new();
    // Typography, wrapping and fallback faces can split a single gradient.
    let mut paints = Vec::with_capacity(styles.runs.len() + 1);
    let mut bounds: Vec<Option<Rect>> = Vec::new();
    for (i, run) in styles.runs.iter().enumerate() {
        if i == 0
            || run.style.gradient != styles.runs[i - 1].style.gradient
            || run.style.fill_mode != styles.runs[i - 1].style.fill_mode
        {
            bounds.push(None);
        }
        paints.push(bounds.len() - 1);
    }
    paints.push(bounds.len());
    bounds.push(None);
    for line in &paragraph.lines {
        if line.top >= text.rect.height {
            break;
        }
        let style_index = |glyph: &Glyph| {
            styles
                .runs
                .partition_point(|r| r.range.end <= line.source_start + glyph.start)
        };
        let mut start = 0;
        while let Some(first) = line.glyphs.get(start) {
            let index = style_index(first);
            let style = styles.runs.get(index).map_or(&styles.default, |r| &r.style);
            let mut end = start + 1;
            let mut left = first.x;
            let mut right = first.x + first.width;
            while let Some(g) = line.glyphs.get(end) {
                if g.face != first.face || style_index(g) != index {
                    break;
                }
                left = left.min(g.x);
                right = right.max(g.x + g.width);
                end += 1;
            }
            let face = paragraph
                .faces
                .get(first.face)
                .context("Missing shaped font")?;
            let mut rect = Rect {
                x: left,
                y: line.top,
                width: right - left,
                height: line.height,
            };
            if first.vertical_align != solor::text::VerticalAlign::Baseline {
                let font = Face::parse(face.data(), face.index())?;
                let scale = first.font_size.get() / f32::from(font.units_per_em());
                rect.y = line.baseline + first.y - f32::from(font.ascender()) * scale;
                rect.height = (f32::from(font.ascender()) - f32::from(font.descender())) * scale;
            }
            let paint = paints[index];
            if style.fill_mode == FillMode::Linear {
                bounds[paint] = Some(bounds[paint].map_or(rect, |b| union(b, rect)));
            }
            let run = Run {
                face: face.clone(),
                glyphs: line.glyphs.clone(),
                range: start..end,
            };
            fragments.push((
                paint,
                TextFragment {
                    text: run,
                    x: left,
                    baseline: line.baseline,
                    bounds: rect,
                    gradient_bounds: None,
                    style: style.clone(),
                },
            ));
            start = end;
        }
    }
    Ok(fragments
        .into_iter()
        .map(|(i, mut fragment)| {
            fragment.gradient_bounds = bounds[i];
            fragment
        })
        .collect())
}

/// The SVG uses the canvas shaper's exact faces and advances, including fallback glyphs.
pub fn outline(fragment: &TextFragment<Run>) -> Result<String> {
    let run = &fragment.text;
    let mut face = Face::parse(run.face.data(), run.face.index())?;
    face.set_variation(
        ttf_parser::Tag::from_bytes(b"wght"),
        f32::from(run.face.weight()),
    );
    let unit = 1. / f32::from(face.units_per_em());
    let mut pen = Pen::default();
    for glyph in &run.glyphs[run.range.clone()] {
        let em = glyph.font_size.get();
        pen.x = glyph.x + em * glyph.x_offset;
        pen.y = fragment.baseline + glyph.y - em * glyph.y_offset;
        pen.scale = em * unit;
        face.outline_glyph(GlyphId(glyph.id), &mut pen);
    }
    let glyph = &run.glyphs[run.range.start];
    let em = glyph.font_size.get();
    let mut decoration = |metrics: Option<LineMetrics>, fallback: f32| {
        let (position, thickness) = metrics.map_or((fallback, 1. / 16.), |m| {
            (f32::from(m.position) * unit, f32::from(m.thickness) * unit)
        });
        let top = fragment.baseline + glyph.y - em * (position + thickness * 0.5);
        let x = fragment.bounds.x;
        let right = x + fragment.bounds.width;
        let bottom = top + thickness * em;
        pen.path.move_to((x as f64, top as f64));
        pen.path.line_to((right as f64, top as f64));
        pen.path.line_to((right as f64, bottom as f64));
        pen.path.line_to((x as f64, bottom as f64));
        pen.path.close_path();
    };
    if fragment.style.underline {
        decoration(face.underline_metrics(), -0.1);
    }
    if fragment.style.strikethrough {
        decoration(face.strikeout_metrics(), 0.3);
    }
    Ok(pen.path.to_svg())
}

#[derive(Default)]
struct Pen {
    path: kurbo::BezPath,
    x: f32,
    y: f32,
    scale: f32,
}
impl Pen {
    fn point(&self, x: f32, y: f32) -> kurbo::Point {
        kurbo::Point::new(
            (self.x + x * self.scale) as f64,
            (self.y - y * self.scale) as f64,
        )
    }
}
impl OutlineBuilder for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.path.move_to(self.point(x, y));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.path.line_to(self.point(x, y));
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.path.quad_to(self.point(x1, y1), self.point(x, y));
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.path
            .curve_to(self.point(x1, y1), self.point(x2, y2), self.point(x, y));
    }
    fn close(&mut self) {
        self.path.close_path();
    }
}
