mod buffer;
pub mod layout;
pub use buffer::{EditOutcome, Snapshot, TextBuffer, TextFormat};
mod style;
use std::ops::Range;
pub use style::{SYSTEM_FONT, StyleChange, TextAlign, TextStyle};
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum VerticalAlign {
    #[default]
    Baseline,
    Top,
    Center,
    Bottom,
}

pub fn paragraph_range(content: &str, range: Range<usize>) -> Range<usize> {
    let start = content[..range.start].rfind('\n').map_or(0, |i| i + 1);
    let last = content[..range.end]
        .char_indices()
        .next_back()
        .map_or(0, |(i, _)| i);
    let end = content[last..]
        .find('\n')
        .map_or(content.len(), |i| last + i + 1);
    start..end
}
pub fn normalize_newlines(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}
pub fn from_utf16(text: &str, offset: usize) -> usize {
    let mut units = 0;
    for (index, ch) in text.char_indices() {
        if units >= offset {
            return index;
        }
        units += ch.len_utf16();
    }
    text.len()
}
pub fn to_utf16(text: &str, offset: usize) -> usize {
    text[..offset].encode_utf16().count()
}
pub fn previous(content: &str, cursor: usize) -> usize {
    content[..cursor]
        .grapheme_indices(true)
        .next_back()
        .map_or(0, |(i, _)| i)
}
pub fn next(content: &str, cursor: usize) -> usize {
    content[cursor..]
        .graphemes(true)
        .next()
        .map_or(cursor, |g| cursor + g.len())
}

#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct StyleRun {
    pub range: Range<usize>,
    pub style: TextStyle,
}

/// Non-overlapping UTF-8 ranges covering every byte of the document.
#[derive(Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct StyledText {
    pub default: TextStyle,
    pub runs: Vec<StyleRun>,
}

impl StyledText {
    pub fn at(&self, offset: usize) -> &TextStyle {
        let index = self.runs.partition_point(|run| run.range.end <= offset);
        self.runs
            .get(index)
            .or_else(|| self.runs.last())
            .map_or(&self.default, |run| &run.style)
    }
    pub fn runs_in(&self, range: Range<usize>) -> &[StyleRun] {
        let start = self
            .runs
            .partition_point(|run| run.range.end <= range.start);
        let end = self.runs.partition_point(|run| run.range.start < range.end);
        &self.runs[start..end.max(start)]
    }
    pub fn in_range(&self, range: Range<usize>) -> impl Iterator<Item = &TextStyle> {
        let runs = self.runs_in(range);
        runs.iter()
            .map(|run| &run.style)
            .chain(runs.is_empty().then_some(&self.default))
    }
    pub fn apply(&mut self, range: Range<usize>, change: &StyleChange, whole: bool) {
        self.apply_with(range, whole, |style| change.apply(style));
    }
    fn apply_with(&mut self, range: Range<usize>, whole: bool, edit: impl Fn(&mut TextStyle)) {
        if whole {
            edit(&mut self.default);
        }
        let mut result = Vec::new();
        for run in self.runs.drain(..) {
            if run.range.start >= range.end || run.range.end <= range.start {
                result.push(run);
                continue;
            }
            if run.range.start < range.start {
                result.push(StyleRun {
                    range: run.range.start..range.start,
                    style: run.style.clone(),
                });
            }
            let mut changed = run.style.clone();
            edit(&mut changed);
            result.push(StyleRun {
                range: run.range.start.max(range.start)..run.range.end.min(range.end),
                style: changed,
            });
            if run.range.end > range.end {
                result.push(StyleRun {
                    range: range.end..run.range.end,
                    style: run.style,
                });
            }
        }
        self.runs = result;
        self.normalize();
    }
    pub fn replace(&mut self, range: Range<usize>, inserted: usize) {
        let inherit = if range.is_empty() {
            range.start.saturating_sub(1)
        } else {
            range.start
        };
        let style = self.at(inherit).clone();
        let mut result = Vec::new();
        for run in &self.runs {
            let end = run.range.end.min(range.start);
            if run.range.start < end {
                result.push(StyleRun {
                    range: run.range.start..end,
                    style: run.style.clone(),
                });
            }
        }
        if inserted > 0 {
            result.push(StyleRun {
                range: range.start..range.start + inserted,
                style: style.clone(),
            });
        }
        for run in &self.runs {
            let start = run.range.start.max(range.end);
            if start < run.range.end {
                result.push(StyleRun {
                    range: start - range.end + range.start + inserted
                        ..run.range.end - range.end + range.start + inserted,
                    style: run.style.clone(),
                });
            }
        }
        self.runs = result;
        if self.runs.is_empty() {
            self.default = style;
        }
        self.normalize();
    }
    fn normalize(&mut self) {
        let mut normalized: Vec<StyleRun> = Vec::new();
        for run in self.runs.drain(..) {
            if run.range.is_empty() {
                continue;
            }
            if let Some(last) = normalized.last_mut()
                && last.range.end == run.range.start
                && last.style == run.style
            {
                last.range.end = run.range.end;
            } else {
                normalized.push(run);
            }
        }
        self.runs = normalized;
    }
}
