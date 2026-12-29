use super::{StyledText, TextAlign, TextStyle, VerticalAlign};
use crate::{
    geometry::{Point, Rect, point},
    paint::{FillMode, LinearGradient},
};
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

/// Metrics and glyph positions in zoomed layout coordinates.
pub trait ShapedLine {
    fn text(&self) -> &str;
    fn width(&self) -> f32;
    fn ascent(&self) -> f32;
    fn descent(&self) -> f32;
    /// Byte offset in the shaped substring and horizontal position.
    fn glyphs(&self) -> impl Iterator<Item = (usize, f32)>;
}

#[derive(Clone)]
pub struct TextFragment<T = String> {
    pub text: T,
    pub x: f32,
    pub baseline: f32,
    pub bounds: Rect,
    pub gradient_bounds: Option<Rect>,
    pub style: TextStyle,
}

pub struct Fragment<L> {
    pub range: Range<usize>,
    pub line: L,
    pub style: TextStyle,
    pub origin: Point,
    pub gradient_bounds: Option<Rect>,
}

impl<L: ShapedLine> Fragment<L> {
    pub fn bounds(&self) -> Rect {
        Rect {
            x: self.origin.x,
            y: self.origin.y,
            width: self.line.width(),
            height: self.line.ascent() + self.line.descent().abs(),
        }
    }
}

pub struct Row<L> {
    pub range: Range<usize>,
    pub fragments: Vec<Fragment<L>>,
    pub origin: Point,
    pub height: f32,
    carets: Vec<(usize, f32)>,
}

impl<L> Row<L> {
    fn x(&self, index: usize) -> f32 {
        self.carets[self
            .carets
            .partition_point(|(i, _)| *i < index)
            .min(self.carets.len() - 1)]
        .1
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Navigation {
    LineStart,
    LineEnd,
    Up,
    Down,
}

pub struct Layout<L> {
    pub rows: Vec<Row<L>>,
}

// Advance one glyph cursor over monotonically increasing grapheme boundaries.
fn positions_for_indices<'a, L: ShapedLine>(
    line: &'a L,
    indices: impl Iterator<Item = usize> + 'a,
) -> impl Iterator<Item = (usize, f32)> + 'a {
    let mut glyphs = line.glyphs().peekable();
    indices.map(move |index| {
        while glyphs.peek().is_some_and(|glyph| glyph.0 < index) {
            glyphs.next();
        }
        (index, glyphs.peek().map_or(line.width(), |glyph| glyph.1))
    })
}

struct GradientRegion<'a> {
    range: Range<usize>,
    gradient: &'a LinearGradient,
    bounds: Option<Rect>,
}

fn assign_gradient_bounds<L: ShapedLine>(rows: &mut [Row<L>], styles: &StyledText) {
    let mut regions: Vec<GradientRegion<'_>> = Vec::new();
    for run in &styles.runs {
        if run.style.fill_mode != FillMode::Linear {
            continue;
        }
        if let Some(region) = regions.last_mut()
            && region.range.end == run.range.start
            && *region.gradient == run.style.gradient
        {
            region.range.end = run.range.end;
        } else {
            regions.push(GradientRegion {
                range: run.range.clone(),
                gradient: &run.style.gradient,
                bounds: None,
            });
        }
    }
    if regions.is_empty() {
        return;
    }
    // Typography and wrapping may split a paint range into several shaped fragments.
    for fragment in rows.iter().flat_map(|row| &row.fragments) {
        if fragment.style.fill_mode != FillMode::Linear {
            continue;
        }
        let index = regions.partition_point(|region| region.range.end <= fragment.range.start);
        let bounds = fragment.bounds();
        let region = &mut regions[index].bounds;
        *region = Some(region.map_or(bounds, |old| {
            let x = old.x.min(bounds.x);
            let y = old.y.min(bounds.y);
            Rect {
                x,
                y,
                width: (old.x + old.width).max(bounds.x + bounds.width) - x,
                height: (old.y + old.height).max(bounds.y + bounds.height) - y,
            }
        }));
    }
    for fragment in rows.iter_mut().flat_map(|row| &mut row.fragments) {
        if fragment.style.fill_mode != FillMode::Linear {
            continue;
        }
        let index = regions.partition_point(|region| region.range.end <= fragment.range.start);
        fragment.gradient_bounds = regions[index].bounds;
    }
}

impl<L: ShapedLine> Layout<L> {
    pub fn new(
        content: &str,
        styles: &StyledText,
        zoom: f32,
        wrap_width: f32,
        mut shape: impl FnMut(&str, &TextStyle, f32) -> L,
    ) -> Self {
        let mut rows = Vec::new();
        let mut paragraph_start = 0;
        let mut top = 0.;
        for paragraph in content.split('\n') {
            let paragraph_end = paragraph_start + paragraph.len();
            let paragraph_style = styles.at(paragraph_start);
            let mut metrics = Vec::new();
            for run in styles.runs_in(paragraph_start..paragraph_end) {
                let start = run.range.start.max(paragraph_start);
                let end = run.range.end.min(paragraph_end);
                if start >= end {
                    continue;
                }
                let text = &content[start..end];
                let shaped = shape(text, &run.style, zoom);
                let boundaries = text
                    .grapheme_indices(true)
                    .map(|(i, _)| i)
                    .chain([text.len()]);
                let mut positions = positions_for_indices(&shaped, boundaries);
                let (mut offset, mut x) = positions.next().unwrap();
                for (next, next_x) in positions {
                    let spacing = run.style.spacing * zoom;
                    let advance = next_x - x + if next == text.len() { spacing } else { 0. };
                    metrics.push((start + offset, start + next, advance, spacing));
                    (offset, x) = (next, next_x);
                }
            }
            let breaks: Vec<_> = unicode_linebreak::linebreaks(paragraph)
                .map(|(i, _)| paragraph_start + i)
                .collect();
            let mut cursor = 0;
            loop {
                let start = metrics.get(cursor).map_or(paragraph_start, |m| m.0);
                let mut next = cursor;
                let mut width = 0.;
                let mut preferred = None;
                while next < metrics.len() {
                    let (_, end, advance, spacing) = metrics[next];
                    if width + advance - spacing > wrap_width && next > cursor {
                        break;
                    }
                    width += advance;
                    next += 1;
                    if breaks.binary_search(&end).is_ok() {
                        preferred = Some(next);
                    }
                    if width - spacing > wrap_width {
                        break;
                    }
                }
                if next < metrics.len()
                    && let Some(preferred) = preferred
                {
                    next = preferred;
                }
                let end = if next > cursor {
                    metrics[next - 1].1
                } else {
                    start
                };
                let mut fragments = Vec::new();
                let mut x = 0.;
                let mut height: f32 = 0.;
                let mut ascent: f32 = 0.;
                let mut descent: f32 = 0.;
                let mut band_descent: f32 = 0.;
                let mut carets = Vec::new();
                for run in styles.runs_in(start..end) {
                    let a = run.range.start.max(start);
                    let b = run.range.end.min(end);
                    if a >= b {
                        continue;
                    }
                    let line = shape(&content[a..b], &run.style, zoom);
                    let indices = content[a..b].grapheme_indices(true).map(|(i, _)| i);
                    carets.extend(
                        positions_for_indices(&line, indices)
                            .map(|(i, position)| (a + i, x + position)),
                    );
                    height = height.max(run.style.size * paragraph_style.line_height * zoom);
                    ascent = ascent.max(line.ascent());
                    descent = descent.max(line.descent());
                    band_descent = band_descent.max(line.descent().abs());
                    let advance = line.width()
                        + if b < end {
                            run.style.spacing * zoom
                        } else {
                            0.
                        };
                    fragments.push(Fragment {
                        range: a..b,
                        line,
                        style: run.style.clone(),
                        origin: point(x, 0.),
                        gradient_bounds: None,
                    });
                    x += advance;
                }
                if fragments.is_empty() {
                    height = paragraph_style.size * paragraph_style.line_height * zoom;
                }
                carets.push((end, x));
                let slack = (wrap_width - x).max(0.);
                let left = match paragraph_style.align {
                    TextAlign::Center => slack / 2.,
                    TextAlign::Right => slack,
                    _ => 0.,
                };
                // Align within this row's font metric band, excluding its leading.
                // A fragment on another row or outside the selection stays independent.
                // Some text backends report descent below the baseline as negative.
                // Preserve the existing baseline and use unsigned extents for alignment.
                let band_height = ascent + band_descent;
                let band_top = top + (height - ascent - descent) / 2.;
                for fragment in &mut fragments {
                    let fragment_height = fragment.line.ascent() + fragment.line.descent().abs();
                    let offset = match fragment.style.vertical_align {
                        VerticalAlign::Baseline => ascent - fragment.line.ascent(),
                        VerticalAlign::Top => 0.,
                        VerticalAlign::Center => (band_height - fragment_height) / 2.,
                        VerticalAlign::Bottom => band_height - fragment_height,
                    };
                    fragment.origin += point(left, band_top + offset);
                }
                for (_, x) in &mut carets {
                    *x += left;
                }
                rows.push(Row {
                    range: start..end,
                    fragments,
                    origin: point(left, top),
                    height,
                    carets,
                });
                top += height;
                if next >= metrics.len() {
                    break;
                }
                cursor = next;
            }
            paragraph_start = paragraph_end + 1;
        }
        assign_gradient_bounds(&mut rows, styles);
        Self { rows }
    }
    pub fn visible_rows(&self, height: f32) -> impl Iterator<Item = &Row<L>> {
        self.rows.iter().take_while(move |r| r.origin.y < height)
    }
    pub fn range_bounds(&self, range: Range<usize>, height: f32) -> impl Iterator<Item = Rect> {
        self.visible_rows(height)
            .filter(move |row| range.start < row.range.end && range.end > row.range.start)
            .map(move |row| {
                let x = row.x(range.start);
                Rect {
                    x,
                    y: row.origin.y,
                    width: row.x(range.end) - x,
                    height: row.height,
                }
            })
    }

    pub fn measure(&self) -> [f32; 2] {
        let width = self
            .rows
            .iter()
            .filter_map(|r| r.carets.last().map(|(_, x)| *x - r.origin.x))
            .fold(1., f32::max);
        let height = self.rows.iter().map(|r| r.height).sum::<f32>().max(1.);
        [width, height]
    }
    pub fn export_fragments(&self, height: f32) -> Vec<TextFragment> {
        self.visible_rows(height)
            .flat_map(|r| &r.fragments)
            .map(|f| TextFragment {
                text: f.line.text().to_owned(),
                x: f.origin.x,
                baseline: f.origin.y + f.line.ascent(),
                bounds: f.bounds(),
                gradient_bounds: f.gradient_bounds,
                style: f.style.clone(),
            })
            .collect()
    }
    fn row_index(&self, index: usize) -> usize {
        self.rows
            .partition_point(|r| r.range.start <= index)
            .saturating_sub(1)
    }
    pub fn caret_bounds(&self, index: usize) -> Rect {
        let row = &self.rows[self.row_index(index)];
        Rect {
            x: row.x(index),
            y: row.origin.y,
            width: 1.,
            height: row.height,
        }
    }
    pub fn index(&self, position: Point) -> usize {
        let row = &self.rows[self
            .rows
            .partition_point(|r| r.origin.y <= position.y)
            .saturating_sub(1)];
        row.carets
            .iter()
            .min_by(|a, b| {
                (a.1 - position.x)
                    .abs()
                    .total_cmp(&(b.1 - position.x).abs())
            })
            .map_or(row.range.start, |c| c.0)
    }
    pub fn navigate(&self, index: usize, direction: Navigation) -> usize {
        let row_index = self.row_index(index);
        let row = &self.rows[row_index];
        match direction {
            Navigation::LineStart => row.range.start,
            Navigation::LineEnd => row.range.end,
            Navigation::Up | Navigation::Down => {
                let next = if direction == Navigation::Up {
                    row_index.saturating_sub(1)
                } else {
                    (row_index + 1).min(self.rows.len() - 1)
                };
                self.index(point(
                    row.x(index),
                    self.rows[next].origin.y + self.rows[next].height / 2.,
                ))
            }
        }
    }
}
