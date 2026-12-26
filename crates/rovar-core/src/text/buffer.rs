use super::{
    StyleChange, StyledText, TextStyle, from_utf16, next, paragraph_range, previous, to_utf16,
};
use crate::paint::{FillMode, LinearGradient, Rgba};
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Copy)]
pub enum TextFormat {
    Bold,
    Italic,
    Underline,
    Strikethrough,
}

impl TextFormat {
    pub fn enabled(self, style: &TextStyle) -> bool {
        match self {
            Self::Bold => style.weight >= 700.,
            Self::Italic => style.italic,
            Self::Underline => style.underline,
            Self::Strikethrough => style.strikethrough,
        }
    }

    pub fn change(self, enabled: bool) -> StyleChange {
        match self {
            Self::Bold => StyleChange::Weight(if enabled { 700. } else { 400. }),
            Self::Italic => StyleChange::Italic(enabled),
            Self::Underline => StyleChange::Underline(enabled),
            Self::Strikethrough => StyleChange::Strikethrough(enabled),
        }
    }
}

#[derive(Clone, PartialEq)]
pub struct Snapshot {
    content: String,
    editing: bool,
    anchor: usize,
    cursor: usize,
    styles: StyledText,
}

impl Snapshot {
    pub fn visit_color_styles(
        &mut self,
        mut f: impl FnMut(&mut Option<String>, &mut Rgba, &mut FillMode, &mut LinearGradient),
    ) {
        for style in std::iter::once(&mut self.styles.default)
            .chain(self.styles.runs.iter_mut().map(|r| &mut r.style))
        {
            f(
                &mut style.color_style,
                &mut style.color,
                &mut style.fill_mode,
                &mut style.gradient,
            );
        }
    }
    pub fn from_document(text: crate::document::Text) -> Self {
        Self {
            content: text.content,
            styles: text.styles,
            editing: false,
            anchor: 0,
            cursor: 0,
        }
    }
}

#[derive(Default)]
pub struct EditOutcome {
    /// Only the first edit of an undo group owns a snapshot.
    pub before: Option<Snapshot>,
    /// Refresh the existing group without recording another snapshot.
    pub merged: bool,
}

#[derive(Default)]
pub struct TextBuffer {
    pub content: String,
    pub styles: StyledText,
    pub editing: bool,
    anchor: usize,
    cursor: usize,
    marked: Option<Range<usize>>,
    composition: Option<Snapshot>,
    content_revision: u64,
}

impl TextBuffer {
    pub fn new() -> Self {
        Self {
            editing: true,
            ..Self::default()
        }
    }
    pub fn matches_document(&self, text: &crate::document::Text) -> bool {
        self.content == text.content && self.styles == text.styles
    }
    pub fn document_text(
        &self,
        id: usize,
        uid: uuid::Uuid,
        board: Option<usize>,
        rect: crate::geometry::Rect,
        layer: crate::layer::LayerState,
    ) -> crate::document::Text {
        crate::document::Text {
            uid,
            id,
            board,
            rect,
            layer,
            content: self.content.clone(),
            styles: self.styles.clone(),
        }
    }
    pub fn load_document_text(&mut self, text: crate::document::Text) {
        self.restore(Snapshot::from_document(text));
    }
    pub fn content_revision(&self) -> u64 {
        self.content_revision
    }
    fn changed(&mut self) {
        self.content_revision = self.content_revision.wrapping_add(1);
    }
    pub fn cursor(&self) -> usize {
        self.cursor
    }
    pub fn marked(&self) -> Option<Range<usize>> {
        self.marked.clone()
    }
    pub fn reversed(&self) -> bool {
        self.cursor < self.anchor
    }
    pub fn select_all(&mut self) {
        self.anchor = 0;
        self.cursor = self.content.len();
    }
    pub fn selection(&self) -> Range<usize> {
        self.anchor.min(self.cursor)..self.anchor.max(self.cursor)
    }
    pub fn style_range(&self) -> Range<usize> {
        if self.editing && !self.selection().is_empty() {
            self.selection()
        } else {
            0..self.content.len()
        }
    }
    pub fn has_style_selection(&self) -> bool {
        self.editing && !self.selection().is_empty()
    }
    pub fn effective_style(&self) -> &TextStyle {
        self.styles.at(self.style_range().start)
    }
    pub fn mixed(&self, property: crate::property::TextProperty) -> bool {
        let effective = self.effective_style();
        self.styles
            .in_range(self.style_range())
            .any(|style| !style.same_property(effective, property))
    }
    pub fn format_active(&self, format: TextFormat) -> bool {
        self.styles
            .in_range(self.style_range())
            .all(|style| format.enabled(style))
    }
    pub fn change_range(&self, change: &StyleChange) -> Range<usize> {
        let range = self.style_range();
        if change.is_paragraph() && self.has_style_selection() {
            paragraph_range(&self.content, range)
        } else {
            range
        }
    }

    pub fn color_change(&self, color: Rgba, stop: usize, alpha_only: bool) -> StyleChange {
        if self.effective_style().fill_mode == FillMode::Linear {
            let mut gradient = self.effective_style().gradient.clone();
            let stop = if gradient.stop(stop).is_some() {
                stop
            } else {
                gradient.stops()[0].id
            };
            let target = &mut gradient.stop_mut(stop).unwrap().color;
            if alpha_only {
                target.a = color.a;
            } else {
                target.r = color.r;
                target.g = color.g;
                target.b = color.b;
            }
            StyleChange::Gradient(gradient)
        } else if alpha_only {
            StyleChange::Opacity(color.a)
        } else {
            StyleChange::Color(color)
        }
    }

    pub fn apply_style(
        &mut self,
        range: Range<usize>,
        change: &StyleChange,
        merge: bool,
    ) -> EditOutcome {
        let before = (!merge).then(|| self.snapshot());
        let previous = merge.then(|| self.styles.clone());
        self.styles
            .apply(range, change, !self.has_style_selection());
        if before.as_ref().map(|s| &s.styles).or(previous.as_ref()) == Some(&self.styles) {
            return EditOutcome::default();
        }
        self.changed();
        EditOutcome {
            before,
            merged: merge,
        }
    }

    pub fn apply_batch_style(&mut self, change: &StyleChange) {
        self.styles.apply(0..self.content.len(), change, true);
        self.changed();
    }
    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            content: self.content.clone(),
            editing: self.editing,
            anchor: self.anchor,
            cursor: self.cursor,
            styles: self.styles.clone(),
        }
    }
    pub fn restore(&mut self, snapshot: Snapshot) {
        self.changed();
        self.content = snapshot.content;
        self.editing = snapshot.editing;
        self.anchor = snapshot.anchor;
        self.cursor = snapshot.cursor;
        self.styles = snapshot.styles;
        self.marked = None;
        self.composition = None;
    }
    pub fn is_composing(&self) -> bool {
        self.marked.is_some()
    }
    pub fn finish_composition(&mut self) -> Option<Snapshot> {
        self.marked = None;
        let before = self.composition.take()?;
        if before.content != self.content {
            return Some(before);
        }
        self.styles = before.styles;
        self.changed();
        None
    }

    pub fn replace(&mut self, range: Range<usize>, text: &str, merge: bool) -> EditOutcome {
        let composition = self.composition.take();
        self.marked = None;
        let unchanged = composition.is_none() && &self.content[range.clone()] == text;
        let before = composition.or_else(|| (!merge && !unchanged).then(|| self.snapshot()));
        self.cursor = range.start + text.len();
        self.anchor = self.cursor;
        if unchanged {
            return EditOutcome::default();
        }

        self.replace_content(range, text);
        match before {
            Some(before) if before.content == self.content => {
                self.styles = before.styles;
                EditOutcome::default()
            }
            Some(before) => EditOutcome {
                before: Some(before),
                merged: false,
            },
            None => EditOutcome {
                before: None,
                merged: true,
            },
        }
    }

    fn replace_content(&mut self, range: Range<usize>, text: &str) {
        self.styles.replace(range.clone(), text.len());
        self.content.replace_range(range, text);
        self.changed();
    }

    /// Convert platform UTF-16 offsets to byte offsets, preferring active preedit over the selection.
    pub fn input_range(&self, range: Option<Range<usize>>) -> Range<usize> {
        range
            .map(|r| from_utf16(&self.content, r.start)..from_utf16(&self.content, r.end))
            .or_else(|| self.marked())
            .unwrap_or_else(|| self.selection())
    }
    pub fn utf16_range(&self, range: Range<usize>) -> Range<usize> {
        to_utf16(&self.content, range.start)..to_utf16(&self.content, range.end)
    }
    pub fn groups_typing(range: &Range<usize>, text: &str) -> bool {
        range.is_empty() && !text.contains(['\n', '\r']) && text.graphemes(true).count() == 1
    }
    pub fn preedit(
        &mut self,
        range: Range<usize>,
        text: &str,
        selected: Option<Range<usize>>,
    ) -> EditOutcome {
        if text.is_empty() {
            return self.replace(range, "", false);
        }
        if self.composition.is_none() {
            self.composition = Some(self.snapshot());
        }
        self.replace_content(range.clone(), text);
        self.marked = Some(range.start..range.start + text.len());
        let selected = selected
            .map(|r| from_utf16(text, r.start)..from_utf16(text, r.end))
            .unwrap_or(text.len()..text.len());
        self.anchor = range.start + selected.start;
        self.cursor = range.start + selected.end;
        EditOutcome::default()
    }
    pub fn deletion_range(&self, backward: bool) -> Range<usize> {
        let selection = self.selection();
        if !selection.is_empty() {
            selection
        } else if backward {
            previous(&self.content, self.cursor)..self.cursor
        } else {
            self.cursor..next(&self.content, self.cursor)
        }
    }
    pub fn horizontal_offset(&self, left: bool, extend: bool) -> usize {
        let range = self.selection();
        if !extend && !range.is_empty() {
            if left { range.start } else { range.end }
        } else if left {
            previous(&self.content, self.cursor)
        } else {
            next(&self.content, self.cursor)
        }
    }
    pub fn move_cursor(&mut self, offset: usize, extend: bool) {
        self.cursor = offset.min(self.content.len());
        if !extend {
            self.anchor = self.cursor;
        }
    }
}
