use web_time::{Duration, Instant};

pub struct History<Change, Group> {
    pub suppressed: bool,
    revision: u64,
    page: String,
    undo: Vec<Entry<Change>>,
    redo: Vec<Entry<Change>>,
    group: Option<(Group, Instant)>,
    scope: Option<(Group, bool)>,
    preview: Option<Vec<Change>>,
}

struct Entry<Change> {
    page: String,
    changes: Vec<Change>,
}

impl<Change, Group> Default for History<Change, Group> {
    fn default() -> Self {
        Self {
            suppressed: false,
            revision: 0,
            page: String::new(),
            undo: Vec::new(),
            redo: Vec::new(),
            group: None,
            scope: None,
            preview: None,
        }
    }
}

impl<Change, Group: Clone + PartialEq> History<Change, Group> {
    pub fn record_for(&mut self, page: String, changes: Vec<Change>) {
        self.break_group();
        let preview = self.preview.take();
        let scope = self.scope.take();
        let current = std::mem::replace(&mut self.page, page);
        self.record(changes, None);
        self.page = current;
        self.preview = preview;
        self.scope = scope;
    }
    pub fn set_page(&mut self, page: String) {
        self.break_group();
        self.page = page;
    }
    pub fn replay_page(&self, redo: bool) -> Option<&str> {
        (if redo { &self.redo } else { &self.undo })
            .last()
            .map(|entry| entry.page.as_str())
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn is_previewing(&self) -> bool {
        self.preview.is_some()
    }
    pub fn mark_changed(&mut self) {
        self.revision = self
            .revision
            .checked_add(1)
            .expect("document revision exhausted");
    }
    pub fn break_group(&mut self) {
        self.group = None;
        self.scope = None;
    }
    // A picker drag has an explicit Commit boundary; numeric typing uses a timeout.
    pub fn set_scope(&mut self, group: Group, continuous: bool) {
        self.scope = Some((group, continuous));
    }
    pub fn clear_scope(&mut self) {
        self.scope = None;
    }
    // A numeric drag previews one property on one object. Keep its first
    // inverse until commit, leaving undo/redo untouched during the drag.
    pub fn begin_preview(&mut self) {
        self.break_group();
        self.preview = Some(Vec::new());
    }
    pub fn end_preview(&mut self, commit: bool) -> Vec<Change> {
        let changes = self.preview.take().unwrap_or_default();
        self.break_group();
        if commit && !changes.is_empty() {
            self.record(changes, None);
            Vec::new()
        } else {
            changes
        }
    }
    pub fn can_merge(&self, group: Option<&Group>) -> bool {
        if let Some(changes) = &self.preview {
            return !changes.is_empty();
        }
        let key = self.scope.as_ref().map(|s| &s.0).or(group);
        self.group.as_ref().is_some_and(|(last, time)| {
            Some(last) == key
                && (self.scope.as_ref().is_some_and(|s| s.1)
                    || time.elapsed() < Duration::from_secs(1))
        })
    }
    pub fn record(&mut self, changes: Vec<Change>, group: Option<Group>) {
        if self.suppressed {
            return;
        }
        // Merged typing/style edits may intentionally omit the inverse snapshot.
        self.mark_changed();
        if let Some(before) = &mut self.preview {
            if before.is_empty() {
                *before = changes;
            }
            return;
        }
        if !changes.is_empty() && !self.can_merge(group.as_ref()) {
            self.undo.push(Entry {
                page: self.page.clone(),
                changes,
            });
            // Keep history bounded without retaining every document forever.
            if self.undo.len() > 256 {
                self.undo.remove(0);
            }
        }
        self.redo.clear();
        self.group = self
            .scope
            .as_ref()
            .map(|s| s.0.clone())
            .or(group)
            .map(|g| (g, Instant::now()));
    }
    pub fn take(&mut self, redo: bool) -> Option<Vec<Change>> {
        self.break_group();
        if redo {
            self.redo.pop().map(|entry| entry.changes)
        } else {
            self.undo.pop().map(|entry| entry.changes)
        }
    }
    pub fn finish_replay(&mut self, inverse: Vec<Change>, redo: bool) {
        self.mark_changed();
        if redo {
            self.undo.push(Entry {
                page: self.page.clone(),
                changes: inverse,
            });
        } else {
            self.redo.push(Entry {
                page: self.page.clone(),
                changes: inverse,
            });
        }
    }
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
    pub fn undo_len(&self) -> usize {
        self.undo.len()
    }
}
