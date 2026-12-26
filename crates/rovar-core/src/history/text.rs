use super::{Change, Group, History};
use crate::text::{EditOutcome, StyleChange, TextBuffer};
use std::ops::Range;

impl<A> History<Change<A>, Group> {
    pub fn finish_composition(&mut self, id: usize, buffer: &mut TextBuffer) {
        if let Some(value) = buffer.finish_composition() {
            self.record(vec![Change::Text { id, value }], None);
        }
    }

    fn record_text(&mut self, id: usize, result: EditOutcome, group: Option<Group>) -> bool {
        let changes = if let Some(value) = result.before {
            vec![Change::Text { id, value }]
        } else if result.merged {
            Vec::new()
        } else {
            return false;
        };
        self.record(changes, group);
        true
    }

    pub fn replace_text(
        &mut self,
        id: usize,
        buffer: &mut TextBuffer,
        range: Range<usize>,
        text: &str,
        group: bool,
    ) -> bool {
        let group = (group && !buffer.is_composing()).then_some(Group::Typing(id));
        let result = buffer.replace(range, text, self.can_merge(group.as_ref()));
        self.record_text(id, result, group)
    }

    pub fn preedit_text(
        &mut self,
        id: usize,
        buffer: &mut TextBuffer,
        range: Range<usize>,
        text: &str,
        selected: Option<Range<usize>>,
    ) {
        if !text.is_empty() && !buffer.is_composing() {
            self.break_group();
        }
        let result = buffer.preedit(range, text, selected);
        self.record_text(id, result, None);
    }

    pub fn style_text(&mut self, id: usize, buffer: &mut TextBuffer, change: &StyleChange) -> bool {
        self.finish_composition(id, buffer);
        let range = buffer.change_range(change);
        let group = Group::Style(id, change.key(), range.clone());
        let result = buffer.apply_style(range, change, self.can_merge(Some(&group)));
        self.record_text(id, result, Some(group))
    }
}
