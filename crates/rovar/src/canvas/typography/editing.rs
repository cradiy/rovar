use super::{Editing, InputRevision, format_shortcut, runs};
use crate::inspector::typography::toggle_format;
use anyhow::Result;
use rovar_core::text::{TextBuffer, normalize_newlines};
use solor::{
    Context,
    keyboard::{Key, KeyDownContext, KeyEvent, Shortcut},
    text::{CaretMove, TextInputState, TextSelection},
};
use std::{cell::Cell, ops::Range};

impl InputRevision {
    pub(super) fn new(input: &TextInputState, zoom: f32) -> Self {
        Self {
            text: input.text_revision(),
            selection: input.selection(),
            zoom,
        }
    }
}

pub(super) fn input_state(buffer: &TextBuffer, zoom: f32) -> Result<TextInputState> {
    let mut input = TextInputState::new(buffer.content.clone());
    if !buffer.content.is_empty() {
        input.set_runs(.., runs(&buffer.styles, zoom))?;
        let range = buffer.selection();
        input.select(TextSelection {
            anchor: if buffer.reversed() {
                range.end
            } else {
                range.start
            },
            head: buffer.cursor(),
        })?;
    }
    Ok(input)
}

fn replacement(before: &TextBuffer, after: &str, head: usize) -> (Range<usize>, String) {
    let old = before.content.as_str();
    let selection = before.selection();
    // An exact selection takes precedence over matching characters in adjacent styles.
    if let Some(inserted) = after[..head].strip_prefix(&old[..selection.start])
        && after[head..] == old[selection.end..]
    {
        return (selection, inserted.to_owned());
    }
    // The host may deliver a deletion or several edits between two frames.
    let start = old
        .chars()
        .zip(after[..head].chars())
        .take_while(|(a, b)| a == b)
        .map(|(ch, _)| ch.len_utf8())
        .sum::<usize>();
    let suffix = old[start..]
        .chars()
        .rev()
        .zip(after[start..].chars().rev())
        .take_while(|(a, b)| a == b)
        .map(|(ch, _)| ch.len_utf8())
        .sum::<usize>();
    (
        start..old.len() - suffix,
        after[start..after.len() - suffix].to_owned(),
    )
}

impl Editing {
    fn buffer<'a>(&self, cx: &'a Context<'_>) -> Result<Option<&'a TextBuffer>> {
        let state = cx.read(self.app.state)?;
        Ok(state
            .editor()
            .and_then(|e| e.selected_text())
            .filter(|t| t.uid == self.uid && state.gesture.text == Some(self.id))
            .map(|t| &t.editor))
    }

    pub(super) fn sync(self, cx: &mut Context<'_>) -> Result<()> {
        let current = InputRevision::new(cx.read(self.input)?, *cx.read(self.zoom)?);
        let previous = *cx.read(self.applied)?;
        if previous == Some(current) {
            return Ok(());
        }
        cx.set(self.applied, Some(current))?;
        let Some(active) = self.buffer(cx)? else {
            return Ok(());
        };
        let selection = current.selection;
        let content = cx.read(self.input)?.text();
        let change = (previous.is_none_or(|rev| rev.text != current.text)
            && active.content != content)
            .then(|| replacement(active, content, selection.head));
        let changed = change.is_some();
        if changed
            || !active.editing
            || active.cursor() != selection.head
            || active.selection() != selection.range()
        {
            self.apply(cx, selection, change)?;
        }
        if changed || previous.is_some_and(|rev| rev.zoom != current.zoom) {
            self.refresh_runs(cx)?;
        }
        Ok(())
    }

    pub(super) fn finish(self, cx: &mut Context<'_>, keep_format_range: bool) -> Result<()> {
        cx.set(self.app.typing, false)?;
        if cx.read(self.app.state)?.gesture.text != Some(self.id) {
            return Ok(());
        }
        cx.update_in_place(self.app.state, |s| {
            s.gesture.text = None;
            let Some(e) = s.editor_mut() else { return };
            e.seal_text_edits();
            let selected = e.selected_text == Some(self.id);
            if let Some(t) = e.text_by_id_mut(self.id).filter(|t| t.uid == self.uid) {
                // The inspector can still format a range after focus leaves the canvas.
                t.editor.editing =
                    keep_format_range && selected && !t.editor.selection().is_empty();
            }
        })
    }

    fn apply(
        self,
        cx: &mut Context<'_>,
        selection: TextSelection,
        change: Option<(Range<usize>, String)>,
    ) -> Result<()> {
        let changed = change.is_some();
        cx.update_in_place(self.app.state, |s| {
            let Some(e) = s.editor_mut() else { return };
            let history = e.history.clone();
            let Some(t) = e.text_by_id_mut(self.id) else {
                return;
            };
            let buffer = &mut t.editor;
            buffer.editing = true;
            if let Some((range, text)) = change {
                let group = TextBuffer::groups_typing(&range, &text);
                history
                    .borrow_mut()
                    .replace_text(self.id, buffer, range, &text, group);
            } else {
                history.borrow_mut().break_group();
            }
            buffer.move_cursor(selection.anchor, false);
            buffer.move_cursor(selection.head, true);
            if changed {
                s.changed();
            }
        })
    }

    fn refresh_runs(self, cx: &mut Context<'_>) -> Result<()> {
        if let Some(t) = self.buffer(cx)? {
            let styles = runs(&t.styles, *cx.read(self.zoom)?);
            cx.update_in_place(self.input, |s| s.set_runs(.., styles))??;
        }
        Ok(())
    }

    fn history(self, cx: &mut Context<'_>, redo: bool) -> Result<()> {
        self.app.history(cx, redo)?;
        let Some(t) = self.buffer(cx)?.filter(|t| t.editing) else {
            cx.update_in_place(self.app.state, |s| s.gesture.text = None)?;
            cx.set(self.app.typing, false)?;
            return cx.focus(self.app.focus);
        };
        let input = input_state(t, *cx.read(self.zoom)?)?;
        cx.update_in_place(self.input, |s| *s = input)
    }

    fn clipboard(self, key: &Key, cx: &mut KeyDownContext<'_>) -> Result<()> {
        let input = self.input;
        let state = cx.read(input)?;
        let selection = state.selection();
        let revision = state.text_revision();
        let unchanged = move |s: &TextInputState| {
            s.text_revision() == revision && s.selection() == selection && s.preedit().is_none()
        };
        if *key == Key::V {
            return cx.paste_text(move |text, cx| {
                if unchanged(cx.read(input)?) {
                    cx.update_in_place(input, |s| s.commit(&normalize_newlines(&text)))?;
                }
                Ok(())
            });
        }
        if state.selected_text().is_empty() {
            return Ok(());
        }
        let write = cx
            .clipboard()
            .write_text_async(state.selected_text().to_owned());
        if *key == Key::X {
            cx.after_clipboard_write(write, move |cx| {
                if unchanged(cx.read(input)?) {
                    cx.update_in_place(input, |s| s.commit(""))?;
                }
                Ok(())
            })
        } else {
            cx.spawn(move |_| write);
            Ok(())
        }
    }

    pub(super) fn key(
        self,
        event: &KeyEvent,
        cx: &mut KeyDownContext<'_>,
        preferred_x: &Cell<Option<f32>>,
    ) -> Result<()> {
        let input = self.input;
        if cx.read(input)?.preedit().is_some() {
            return Ok(());
        }
        let mods = event.modifiers;
        let command = mods.is_secondary_shortcut();
        let plain = !mods.control && !mods.meta && !mods.alt;
        let x = preferred_x.take();
        let key = Shortcut::from(event.key.clone());
        self.sync(cx)?;
        if let Some(format) = format_shortcut(event) {
            if !event.repeat {
                self.app.edit(cx, |e| toggle_format(e, format))?;
                self.refresh_runs(cx)?;
            }
        } else if command && matches!(*key.key(), Key::Z | Key::Y) {
            self.history(cx, mods.shift || *key.key() == Key::Y)?;
        } else if command && !mods.shift && matches!(*key.key(), Key::C | Key::X | Key::V) {
            self.clipboard(key.key(), cx)?;
        } else if command && !mods.shift && *key.key() == Key::A {
            cx.update_in_place(input, TextInputState::select_all)?;
        } else if plain && event.key == Key::Escape {
            self.finish(cx, false)?;
            cx.focus(self.app.focus)?;
        } else if plain && matches!(event.key, Key::ArrowUp | Key::ArrowDown) {
            let delta = if event.key == Key::ArrowUp { -1 } else { 1 };
            preferred_x.set(cx.move_caret_vertical(input, delta, mods.shift, x)?);
            if preferred_x.get().is_none() {
                let end = if delta < 0 {
                    CaretMove::Start
                } else {
                    CaretMove::End
                };
                cx.update_in_place(input, |s| move_to(s, end, mods.shift))?;
            }
        } else if let Some(movement) = movement(event) {
            cx.update_in_place(input, |s| {
                if matches!(event.key, Key::Backspace | Key::Delete) {
                    if s.selected_text().is_empty() {
                        s.extend_selection(movement);
                    }
                    s.commit("");
                } else {
                    move_to(s, movement, mods.shift);
                }
            })?;
        } else if plain {
            let mut buf = [0; 4];
            let text = match event.key {
                Key::Enter => "\n",
                Key::Tab => "    ",
                Key::Character(ch) if !ch.is_control() => ch.encode_utf8(&mut buf),
                Key::Text(ref s) if !s.chars().any(char::is_control) => s.as_str(),
                _ => return Ok(()),
            };
            cx.update_in_place(input, |s| s.commit(text))?;
        } else {
            return Ok(());
        }
        cx.prevent_default();
        Ok(())
    }
}

fn move_to(input: &mut TextInputState, movement: CaretMove, extend: bool) {
    if extend {
        input.extend_selection(movement);
    } else {
        input.move_caret(movement);
    }
}

fn movement(event: &KeyEvent) -> Option<CaretMove> {
    let mods = event.modifiers;
    let line = mods.is_line_modifier();
    let word = mods.is_word_modifier();
    if (mods.alt || mods.meta || mods.control) && !line && !word {
        return None;
    }
    Some(match event.key {
        Key::ArrowUp if line => CaretMove::Start,
        Key::ArrowDown if line => CaretMove::End,
        Key::Home if mods.is_secondary_shortcut() => CaretMove::Start,
        Key::End if mods.is_secondary_shortcut() => CaretMove::End,
        Key::Home => CaretMove::LineStart,
        Key::End => CaretMove::LineEnd,
        Key::ArrowLeft | Key::Backspace if line => CaretMove::LineStart,
        Key::ArrowRight | Key::Delete if line => CaretMove::LineEnd,
        Key::ArrowLeft | Key::Backspace if word => CaretMove::PreviousWord,
        Key::ArrowRight | Key::Delete if word => CaretMove::NextWord,
        Key::ArrowLeft | Key::Backspace => CaretMove::Previous,
        Key::ArrowRight | Key::Delete => CaretMove::Next,
        _ => return None,
    })
}
