use super::{Layer, row_height};
use crate::{app::App, canvas::select, document::Canvas, ui};
use anyhow::Result;
use rovar_core::tools::Tool;
use solor::{
    Context, Div, ListScrollHandle, SharedString, Signal, Styled, component, div,
    keyboard::Key,
    layout::Origin,
    pointer::{PointerEvent, PointerId},
    px, text,
    text::TextInputState,
};
use std::rc::Rc;

pub(super) fn input<T: PartialEq + 'static>(
    app: App,
    cx: &mut Context<'_>,
    editing: Signal<Option<T>>,
    id: T,
    name: String,
    rename: fn(&mut Canvas, &T, &str) -> bool,
) -> Div {
    let mut input = TextInputState::new(&name);
    input.select_all();
    let draft = cx.signal(input);
    ui::input_frame(app, cx)
        .restore_focus(true)
        .flex_1()
        .h(px(26.))
        .px(px(3.))
        .rounded(px(4.))
        .text_color(app.colors.text)
        .on_pointer_down(|_, _| Ok(()))
        .on_key_down(move |event, cx| {
            if event.key == Key::Escape {
                cx.set(editing, None)?;
                cx.set(app.typing, false)?;
                cx.focus(app.focus)?;
                cx.prevent_default();
            }
            Ok(())
        })
        .child(
            ui::text_input(app, draft)
                .auto_focus(true)
                .on_submit(move |_, cx| cx.focus(app.focus))
                .on_blur(move |cx| {
                    cx.set(app.typing, false)?;
                    if cx.read(editing)?.as_ref() != Some(&id) {
                        return Ok(());
                    }
                    let value = cx.read(draft)?.text().trim().to_owned();
                    cx.set(editing, None)?;
                    if !value.is_empty() && value != name {
                        cx.update_in_place(app.state, |s| {
                            if let Some(e) = s.editor_mut()
                                && rename(e, &id, &value)
                            {
                                s.changed();
                            }
                        })?;
                    }
                    Ok(())
                }),
        )
}

#[derive(Clone, PartialEq)]
struct Drag {
    pointer: PointerId,
    start: Origin,
    ids: Rc<[usize]>,
    parent: Option<usize>,
    target: Option<(usize, bool)>,
}

#[derive(Clone, Copy)]
pub struct Tree {
    drag: Signal<Option<Drag>>,
    pub(super) page_drag: Signal<Option<super::pages::Drag>>,
    clicks: Signal<ui::DoubleClick<(uuid::Uuid, usize, usize)>>,
    renaming: Signal<Option<usize>>,
}

impl Tree {
    #[cfg(any(unix, windows))]
    pub(crate) fn busy(self, cx: &solor::ReadContext<'_>) -> Result<bool> {
        Ok(cx.read(self.drag)?.is_some()
            || cx.read(self.page_drag)?.is_some()
            || cx.read(self.renaming)?.is_some())
    }

    pub fn new(cx: &mut Context<'_>) -> Self {
        Self {
            drag: cx.signal(None),
            page_drag: cx.signal(None),
            clicks: cx.signal(ui::DoubleClick::default()),
            renaming: cx.signal(None),
        }
    }

    pub fn rename(self, app: App, cx: &mut Context<'_>) -> Result<()> {
        let Some(id) = cx
            .read(app.state)?
            .editor()
            .and_then(Canvas::single_selection)
        else {
            return Ok(());
        };
        if app.home.mobile() {
            return app
                .records
                .rename_item(app, crate::app::records::Rename::Layer(id), cx);
        }
        app.show_assets(cx, false)?;
        cx.update_in_place(app.state, |s| {
            s.cancel_gesture();
            if let Some(e) = s.editor_mut() {
                e.reveal_layer(id);
            }
        })?;
        cx.set(self.renaming, Some(id))
    }

    pub fn sorting(self, cx: &Context<'_>) -> Result<bool> {
        Ok(cx.read(self.drag)?.is_some() || cx.read(self.page_drag)?.is_some())
    }

    pub fn cancel_sort(self, cx: &mut Context<'_>) -> Result<bool> {
        if cx.read(self.drag)?.is_some() {
            cx.set(self.drag, None)?;
            cx.read(self.clicks)?.clear();
            return Ok(true);
        }
        if cx.read(self.page_drag)?.is_some() {
            cx.set(self.page_drag, None)?;
            return Ok(true);
        }
        Ok(false)
    }

    pub(super) fn press(
        self,
        app: App,
        id: usize,
        event: Option<&PointerEvent>,
        shift: bool,
        cx: &mut Context<'_>,
    ) -> Result<bool> {
        if app.sidebar_dragging(cx)? {
            return Ok(false);
        }
        let studio = cx.read(app.state)?;
        let Some((tab, editor)) = studio.tab().zip(studio.editor()) else {
            return Ok(false);
        };
        if !editor.layer_editable(id) {
            return Ok(false);
        }
        let clicks = cx.read(self.clicks)?;
        let double = if shift || (app.home.mobile() && event.is_some()) {
            clicks.clear();
            false
        } else {
            let key = (tab.token, editor.pages.generation, id);
            clicks.press_at(key, event.map(|e| e.sample.position).unwrap_or_default())
        };
        cx.focus(app.focus)?;
        let drag = cx.update_in_place(app.state, |s| {
            if s.gesture.text.is_some() || s.gesture.crop.is_some() || !s.gesture.idle() {
                s.cancel_gesture();
            }
            let e = s.editor_mut()?;
            e.end_vector_edit();
            e.tools.choose(Tool::Move);
            if shift
                || double
                || !e.is_selected(id)
                || (event.is_none() && e.single_selection().is_none())
            {
                select(e, id, shift);
            }
            if shift || double {
                return None;
            }
            let event = event?;
            let selection = e.selection_ids();
            Some(Drag {
                pointer: event.pointer_id(),
                start: event.sample.position,
                parent: e.common_parent(&selection)?,
                ids: selection.into_iter().collect(),
                target: None,
            })
        })?;
        if double {
            if app.home.mobile() {
                self.rename(app, cx)?;
            } else {
                cx.set(self.renaming, Some(id))?;
            }
        }
        let capture = drag.is_some();
        cx.set(self.drag, drag)?;
        Ok(capture)
    }

    fn update_drag(
        self,
        app: App,
        cx: &mut Context<'_>,
        index: usize,
        event: &PointerEvent,
        scroll: &ListScrollHandle,
    ) -> Result<()> {
        let Some(drag) = cx
            .read(self.drag)?
            .as_ref()
            .filter(|d| d.pointer == event.pointer_id())
        else {
            return Ok(());
        };
        if drag.target.is_none() && !super::moved(drag.start, event) {
            return Ok(());
        }
        let target = cx.read(app.state)?.editor().and_then(|e| {
            let (row, above) = super::drop_row(event, index, row_height(app), scroll)?;
            let rows = e.layer_rows(&e.scene_index());
            let id = rows.get(row)?.id;
            (!drag.ids.contains(&id) && e.layer_parent(id) == drag.parent).then_some((id, above))
        });
        if target != drag.target {
            let next = Drag {
                target,
                ..drag.clone()
            };
            cx.set(self.drag, Some(next))?;
        }
        cx.read(self.clicks)?.clear();
        Ok(())
    }

    fn release(self, app: App, cx: &mut Context<'_>, pointer: PointerId) -> Result<()> {
        let Some(drag) = cx.read(self.drag)?.clone().filter(|d| d.pointer == pointer) else {
            return Ok(());
        };
        cx.set(self.drag, None)?;
        if let Some((target, above)) = drag.target {
            cx.update_in_place(app.state, |s| {
                if let Some(e) = s.editor_mut()
                    && e.move_layers_to(&drag.ids, target, above)
                {
                    s.changed();
                }
            })?;
        }
        Ok(())
    }

    pub(super) fn label(self, app: App, cx: &mut Context<'_>, model: Signal<Layer>) -> Div {
        let editing = cx
            .derived(move |r| {
                let id = r.read(model)?.id;
                Ok(r.read(self.renaming)?.filter(|&editing| editing == id))
            })
            .expect("layer rename");
        ui::row()
            .flex_1()
            .min_w(px(0.))
            .child(
                text(model.map(|m| SharedString::from(m.label.clone())))
                    .flex_1()
                    .min_w(px(0.))
                    .truncate()
                    .opacity(model.map(|m| if m.hidden { 0.45 } else { 1. }))
                    .display(editing.map(|id| ui::show(id.is_none()))),
            )
            .child_when_some(editing, move |&id| {
                component(move |cx| {
                    let name = cx.read(model).expect("visible layer").label.clone();
                    input(app, cx, self.renaming, id, name, |e, &id, name| {
                        e.rename_layer(id, name)
                    })
                })
            })
    }

    pub(super) fn drag_source(
        self,
        app: App,
        item: Div,
        model: Signal<Layer>,
        index: usize,
        scroll: ListScrollHandle,
    ) -> Div {
        item.on_pointer_down(move |event, cx| {
            if event.is_primary_action()
                && self.press(
                    app,
                    cx.read(model)?.id,
                    Some(event),
                    event.sample.modifiers.shift,
                    cx,
                )?
            {
                cx.capture_pointer();
            }
            Ok(())
        })
        .on_pointer_move(move |event, cx| self.update_drag(app, cx, index, event, &scroll))
        .on_pointer_cancel(move |pointer, cx| {
            if cx
                .read(self.drag)?
                .as_ref()
                .is_some_and(|d| d.pointer == pointer)
            {
                self.cancel_sort(cx)?;
            }
            Ok(())
        })
        .on_pointer_up(move |event, cx| {
            if event.is_primary_action() {
                self.release(app, cx, event.pointer_id())?;
            }
            Ok(())
        })
    }

    pub(super) fn insertion(self, app: App, cx: &mut Context<'_>, model: Signal<Layer>) -> Div {
        let target = cx
            .derived(move |r| {
                let id = r.read(model)?.id;
                Ok(r.read(self.drag)?
                    .as_ref()
                    .and_then(|d| d.target)
                    .and_then(|(other, above)| (id == other).then_some(above)))
            })
            .expect("layer insertion edge");
        let height = row_height(app);
        div()
            .absolute()
            .left(px(0.))
            .right(px(0.))
            .h(px(2.))
            .rounded(px(1.))
            .bg(app.colors.accent)
            .pointer_events(solor::style::PointerEvents::None)
            .top(target.map(move |above| {
                px(if *above == Some(true) {
                    0.
                } else {
                    height - 2.
                })
            }))
            .display(target.map(|edge| ui::show(edge.is_some())))
    }
}
