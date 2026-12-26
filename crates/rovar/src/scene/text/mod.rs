mod layout;
pub(crate) use layout::TextFragment;
pub(crate) use layout::export_fragments;
pub(crate) use layout::measure_content;
pub(crate) mod styles;
pub(crate) use rovar_core::text::TextFormat;
pub(crate) use styles::StyleChange;
use styles::StyledText;
#[cfg(test)]
mod tests;

use crate::scene::artboard::Rect;
use crate::scene::history::{Change, Group, SharedHistory};
use gpui::{prelude::*, *};
use layout::TextLayout;
use rovar_core::paint::Rgba;
use std::ops::Range;

pub(crate) type TextBox = rovar_core::editor::TextBox<TextBinding>;

pub(crate) struct TextBinding {
    pub entity: Entity<TextEditor>,
    pub _subscription: Subscription,
}

impl std::ops::Deref for TextBinding {
    type Target = Entity<TextEditor>;
    fn deref(&self) -> &Self::Target {
        &self.entity
    }
}

pub(crate) use rovar_core::text::VerticalAlign;

pub(crate) use rovar_core::text::Snapshot;
pub use rovar_core::text::TextStyle;
use rovar_core::text::{EditOutcome, TextBuffer};
pub struct TextEditor {
    pub focus: FocusHandle,
    buffer: TextBuffer,
    id: usize,
    history: SharedHistory,
    selecting: bool,
    layout: Option<TextLayout>,
    layout_revision: u64,
    layout_zoom: f32,
    _blur: Subscription,
}

// Read access is shared with the inspector. Mutations go through the editor for undo and notifications.
impl std::ops::Deref for TextEditor {
    type Target = TextBuffer;
    fn deref(&self) -> &TextBuffer {
        &self.buffer
    }
}

impl TextEditor {
    pub fn set_editing(&mut self, editing: bool) {
        self.buffer.editing = editing;
    }
    pub(crate) fn load_document_text(&mut self, text: crate::document::Text) {
        self.buffer.load_document_text(text);
        self.selecting = false;
    }
    pub fn new(
        id: usize,
        history: SharedHistory,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        let blur = cx.on_blur(&focus, window, |this, _, cx| {
            this.finish_composition();
            this.selecting = false;
            this.history.borrow_mut().break_group();
            cx.notify();
        });
        Self {
            focus,
            buffer: TextBuffer::new(),
            id,
            history,
            selecting: false,
            layout: None,
            layout_revision: 0,
            layout_zoom: 0.,
            _blur: blur,
        }
    }

    fn layout_for_bounds(
        &mut self,
        zoom: f32,
        bounds: Bounds<Pixels>,
        window: &Window,
    ) -> TextLayout {
        if self.layout_revision != self.content_revision()
            || self.layout_zoom != zoom
            || self
                .layout
                .as_ref()
                .is_none_or(|layout| layout.bounds.size.width != bounds.size.width)
        {
            self.layout = Some(TextLayout::new(
                &self.content,
                &self.styles,
                zoom,
                bounds,
                window,
            ));
            self.layout_zoom = zoom;
            self.layout_revision = self.content_revision();
        }
        // Moving or resizing the height changes clipping and hit coordinates only.
        let layout = self.layout.as_mut().unwrap();
        layout.bounds = bounds;
        layout.clone()
    }

    pub fn toggle_format(&mut self, format: TextFormat, cx: &mut Context<Self>) {
        self.history.borrow_mut().break_group();
        self.apply_style(format.change(!self.format_active(format)), cx);
    }
    pub fn apply_color(
        &mut self,
        color: Rgba,
        stop: usize,
        alpha_only: bool,
        cx: &mut Context<Self>,
    ) {
        self.apply_style(self.color_change(color, stop, alpha_only), cx);
    }
    pub fn apply_style(&mut self, change: StyleChange, cx: &mut Context<Self>) {
        self.finish_composition();
        let range = self.change_range(&change);
        let group = Group::Style(self.id, change.key(), range.clone());
        let merge = self.history.borrow().can_merge(Some(&group));
        let result = self.buffer.apply_style(range, &change, merge);
        if result.before.is_some() || result.merged {
            self.record_edit(result, Some(group));
            cx.notify();
        }
    }
    // The caller records one atomic history entry for all selected objects.
    pub(crate) fn apply_batch_style(&mut self, change: StyleChange, cx: &mut Context<Self>) {
        self.buffer.apply_batch_style(&change);
        cx.notify();
    }
    pub(crate) fn restore(&mut self, snapshot: Snapshot) {
        self.buffer.restore(snapshot);
        self.selecting = false;
    }
    pub(crate) fn finish_composition(&mut self) {
        if let Some(value) = self.buffer.finish_composition() {
            self.history
                .borrow_mut()
                .record(vec![Change::Text { id: self.id, value }], None);
        }
    }
    fn record_edit(&self, result: EditOutcome, group: Option<Group>) {
        let changes = if let Some(value) = result.before {
            vec![Change::Text { id: self.id, value }]
        } else if result.merged {
            Vec::new()
        } else {
            return;
        };
        self.history.borrow_mut().record(changes, group);
    }
    fn edit(&mut self, range: Range<usize>, text: &str, group: bool) {
        let group = (group && !self.is_composing()).then_some(Group::Typing(self.id));
        let merge = self.history.borrow().can_merge(group.as_ref());
        let result = self.buffer.replace(range, text, merge);
        self.record_edit(result, group);
    }
    fn move_cursor(&mut self, offset: usize, extend: bool) {
        self.history.borrow_mut().break_group();
        self.buffer.move_cursor(offset, extend);
    }
    fn mouse_index(&self, position: Point<Pixels>) -> usize {
        self.layout.as_ref().map_or(0, |l| l.index(position))
    }
    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        let modifiers = event.keystroke.modifiers;
        let command = modifiers.secondary();
        if !command && (modifiers.control || modifiers.platform) {
            return;
        }
        // Let the platform input method consume composition keys first.
        if self.is_composing() {
            return;
        }
        if let Some(format) = styles::for_keystroke(&event.keystroke) {
            self.toggle_format(format, cx);
            cx.stop_propagation();
            return;
        }
        if command {
            match key {
                "a" => {
                    self.history.borrow_mut().break_group();
                    self.buffer.select_all();
                }
                "c" | "x" => {
                    let selection = self.selection();
                    if !selection.is_empty() {
                        cx.write_to_clipboard(ClipboardItem::new_string(
                            self.content[selection.clone()].to_owned(),
                        ));
                        if key == "x" {
                            self.edit(selection, "", false);
                        }
                    }
                }
                "v" => {
                    if let Some(text) = cx.read_from_clipboard().and_then(|i| i.text()) {
                        self.edit(self.selection(), &normalize_newlines(&text), false);
                    }
                }
                "home" => self.move_cursor(0, modifiers.shift),
                "end" => self.move_cursor(self.content.len(), modifiers.shift),
                _ => return,
            }
        } else {
            match key {
                "backspace" | "delete" => {
                    let range = self.deletion_range(key == "backspace");
                    if !range.is_empty() {
                        self.edit(range, "", false);
                    }
                }
                "enter" => self.edit(self.selection(), "\n", false),
                "tab" => self.edit(self.selection(), "    ", false),
                "left" | "right" => {
                    let offset = self.horizontal_offset(key == "left", modifiers.shift);
                    self.move_cursor(offset, modifiers.shift);
                }
                "up" | "down" | "home" | "end" => {
                    if let Some(layout) = &self.layout {
                        let offset = layout.navigate(self.cursor(), key);
                        self.move_cursor(offset, modifiers.shift);
                    }
                }
                "escape" => {
                    self.set_editing(false);
                    self.selecting = false;
                    window.blur();
                }
                _ => return,
            }
        }
        // Prevent the canvas from interpreting typing as pan or object deletion.
        cx.stop_propagation();
        cx.notify();
    }
}

use rovar_core::text::{from_utf16, normalize_newlines, to_utf16};

impl EntityInputHandler for TextEditor {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.input_range(Some(range));
        *actual = Some(self.utf16_range(range.clone()));
        Some(self.content[range].to_owned())
    }
    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let range = self.selection();
        Some(UTF16Selection {
            range: self.utf16_range(range),
            reversed: self.reversed(),
        })
    }
    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked().map(|r| self.utf16_range(r))
    }
    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.finish_composition();
        cx.notify();
    }
    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = self.input_range(range);
        let group = TextBuffer::groups_typing(&range, text);
        self.edit(range, &normalize_newlines(text), group);
        cx.notify();
    }
    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = self.input_range(range);
        if !text.is_empty() && !self.is_composing() {
            self.history.borrow_mut().break_group();
        }
        let result = self.buffer.preedit(range, text, selected);
        self.record_edit(result, None);
        cx.notify();
    }
    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        _: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let layout = self.layout.as_ref()?;
        Some(layout.caret_bounds(from_utf16(&self.content, range.start)))
    }
    fn character_index_for_point(
        &mut self,
        position: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        Some(to_utf16(&self.content, self.mouse_index(position)))
    }
}

pub fn element(
    editor: &Entity<TextEditor>,
    zoom: f32,
    exit_focus: FocusHandle,
    effects: Vec<crate::scene::effects::Effect>,
    cx: &App,
) -> AnyElement {
    if !editor.read(cx).editing {
        let prepaint = editor.clone();
        return canvas(
            move |bounds, window, cx| {
                prepaint.update(cx, |text, _| text.layout_for_bounds(zoom, bounds, window))
            },
            move |bounds, layout, window, cx| {
                crate::scene::effects::paint_effects(bounds, &effects, zoom, window, |window| {
                    window.with_content_mask(Some(ContentMask { bounds }), |window| {
                        layout.paint_artwork(window, cx)
                    });
                });
            },
        )
        .size_full()
        .into_any_element();
    }
    let focus = editor.read(cx).focus.clone();
    let key = editor.clone();
    let down = editor.clone();
    let prepaint = editor.clone();
    let paint = editor.clone();
    div()
        .size_full()
        .track_focus(&focus)
        .key_context("CanvasText")
        .on_key_down(move |event, window, cx| {
            let exit = event.keystroke.key == "escape" && !key.read(cx).is_composing();
            key.update(cx, |text, cx| text.key_down(event, window, cx));
            if exit {
                exit_focus.focus(window, cx);
            }
        })
        .on_mouse_down(MouseButton::Left, move |event, window, cx| {
            down.update(cx, |text, cx| {
                if text.focus.is_focused(window) {
                    let index = text.mouse_index(event.position);
                    text.move_cursor(index, event.modifiers.shift);
                    text.selecting = true;
                    cx.stop_propagation();
                    cx.notify();
                }
            });
        })
        .child(
            canvas(
                move |bounds, window, cx| {
                    let layout =
                        prepaint.update(cx, |text, _| text.layout_for_bounds(zoom, bounds, window));
                    (layout, window.insert_hitbox(bounds, HitboxBehavior::Normal))
                },
                move |bounds, (layout, hitbox), window, cx| {
                    let text = paint.read(cx);
                    let selecting = text.selecting;
                    let focus = text.focus.clone();
                    let focused = focus.is_focused(window);
                    let selection = if text.editing { text.selection() } else { 0..0 };
                    let cursor = text.cursor();
                    let marked = text.marked();
                    crate::scene::effects::paint_effects(
                        bounds,
                        &effects,
                        zoom,
                        window,
                        |window| {
                            window.with_content_mask(
                                Some(gpui::ContentMask { bounds }),
                                |window| {
                                    layout.paint_artwork(window, cx);
                                },
                            );
                        },
                    );
                    window.with_content_mask(Some(gpui::ContentMask { bounds }), |window| {
                        layout.paint_selection(selection.clone(), window);
                        layout.paint_editing(selection, cursor, marked, focused, window);
                    });
                    window.handle_input(
                        &focus,
                        ElementInputHandler::new(bounds, paint.clone()),
                        cx,
                    );
                    if focused {
                        window.set_cursor_style(CursorStyle::IBeam, &hitbox);
                    }
                    if !focused && !selecting {
                        return;
                    }
                    let moving = paint.downgrade();
                    window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                        if phase != DispatchPhase::Capture {
                            return;
                        }
                        let _ = moving.update(cx, |text, cx| {
                            if text.selecting {
                                if event.pressed_button == Some(MouseButton::Left) {
                                    let index = text.mouse_index(event.position);
                                    if text.cursor() == index {
                                        return;
                                    }
                                    text.move_cursor(index, true);
                                } else {
                                    text.selecting = false;
                                }
                                cx.stop_propagation();
                                cx.notify();
                            }
                        });
                    });
                    let ending = paint.downgrade();
                    window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                        if phase != DispatchPhase::Capture || event.button != MouseButton::Left {
                            return;
                        }
                        let _ = ending.update(cx, |text, cx| {
                            if text.selecting {
                                text.move_cursor(text.mouse_index(event.position), true);
                                text.selecting = false;
                                cx.stop_propagation();
                                cx.notify();
                            }
                        });
                    });
                },
            )
            .size_full(),
        )
        .into_any_element()
}
