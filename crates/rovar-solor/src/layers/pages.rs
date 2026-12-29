use crate::{
    app::App,
    canvas::measure,
    document::{Asset, Canvas},
    ui::{self, alpha, button, icon, row},
};
use anyhow::Result;
use rovar_core::document::Page;
use rovar_i18n::{message, t};
use solor::{
    Context, Div, Instant, ListScrollHandle, ScrollAlignment, SharedString, Signal, Styled,
    TextShaper, component, div,
    layout::Origin,
    pointer::{PointerEvent, PointerId},
    px, rgba, text, uniform_list,
};
use solor_widgets::MenuItem;
use std::time::Duration;

const ROW: f32 = 34.;

pub(crate) fn edit(
    app: App,
    cx: &mut Context<'_>,
    f: impl FnOnce(&mut Canvas, &TextShaper) -> Result<bool>,
) -> Result<()> {
    cx.focus(app.focus)?;
    let shaper = cx.text_shaper();
    let result = cx.update_in_place(app.state, |s| -> Result<()> {
        s.cancel_gesture();
        if let Some(e) = s.editor_mut()
            && f(e, &shaper)?
        {
            s.changed();
        }
        Ok(())
    })?;
    if let Err(error) = result {
        cx.set(app.error, format!("{error:#}"))?;
    }
    Ok(())
}

pub fn delete_page(app: App, cx: &mut Context<'_>, id: &str) -> Result<()> {
    edit(app, cx, |e, shaper| e.remove_page(id, measure(shaper)))
}

fn destination(e: &Canvas, index: usize) -> Option<&Page<Asset>> {
    let current = e.pages.index(&e.pages.active)?;
    let entry = e.pages.entries.get(index + usize::from(index >= current))?;
    Some(&entry.page)
}

pub fn destinations(app: App, count: usize) -> MenuItem {
    let pages = (0..count.saturating_sub(1))
        .map(|index| {
            let label = app.state.map(move |s| {
                s.editor()
                    .and_then(|e| destination(e, index))
                    .map(|page| SharedString::from(page.name.clone()))
                    .unwrap_or_default()
            });
            MenuItem::action(label, move |cx| {
                edit(app, cx, |e, shaper| {
                    let Some(page) = destination(e, index) else {
                        return Ok(false);
                    };
                    e.move_selection_to_page(&page.id.clone(), measure(shaper))
                })
            })
        })
        .collect();
    MenuItem::submenu(t("page-move-selection"), pages)
        .icon("files")
        .disabled(app.state.map(|s| !super::Edit::Copy.enabled(s)))
}

fn add_page(app: App, cx: &mut Context<'_>, source: Option<usize>) -> Result<()> {
    edit(app, cx, |e, shaper| {
        if let Some(index) = source {
            let Some(entry) = e.pages.entries.get(index) else {
                return Ok(false);
            };
            let id = entry.page.id.clone();
            let name = message(
                "page-copy-name",
                &[("name", entry.page.name.chars().take(180).collect())],
            );
            return e.duplicate_page(&id, name, measure(shaper));
        }
        let mut number = e.pages.entries.len() + 1;
        let name = loop {
            let name = message("page-default-name", &[("id", number.to_string())]);
            if !e.pages.entries.iter().any(|p| p.page.name == name) {
                break name;
            }
            number += 1;
        };
        e.insert_page(&e.pages.active.clone(), Page::empty(name), measure(shaper))
    })
}

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Drag {
    pointer: PointerId,
    from: usize,
    start: Origin,
    position: Option<Origin>,
    slot: Option<usize>,
}

impl Drag {
    fn update(&mut self, event: &PointerEvent, scroll: &ListScrollHandle) {
        if self.position.is_none() && !super::moved(self.start, event) {
            return;
        }
        self.position = Some(ui::drag_origin(event, self.start));
        self.slot = super::drop_row(event, self.from, ROW, scroll)
            .map(|(row, above)| row + usize::from(!above));
    }
}

pub(super) fn drag_preview(app: App, cx: &mut Context<'_>) -> Div {
    let drag = app.layers.page_drag;
    let position = drag
        .derived(cx, |d| d.and_then(|d| d.position))
        .expect("page drag position");
    let source = drag
        .derived(cx, |d| d.map(|d| d.from))
        .expect("page drag source");
    let name = cx
        .derived(move |r| {
            let Some(&index) = r.read(source)?.as_ref() else {
                return Ok(SharedString::default());
            };
            Ok(r.read(app.state)?
                .editor()
                .and_then(|e| e.pages.entries.get(index))
                .map(|entry| SharedString::from(entry.page.name.clone()))
                .unwrap_or_default())
        })
        .expect("dragged page name");
    ui::drag_preview(position)
        .max_w(px(246.))
        .px(px(12.))
        .py(px(8.))
        .rounded(px(8.))
        .bg(app.colors.selected)
        .text_color(app.colors.text)
        .text_size(px(12.))
        .child(text(name).truncate())
}

#[derive(Clone, Copy)]
struct Panel {
    app: App,
    count: Signal<usize>,
    active: Signal<Option<usize>>,
    drag: Signal<Option<Drag>>,
    last: Signal<Option<(usize, Instant)>>,
    renaming: Signal<Option<String>>,
}

impl Panel {
    fn page(self, cx: &Context<'_>, index: usize) -> Result<Option<String>> {
        Ok(cx
            .read(self.app.state)?
            .editor()
            .and_then(|e| e.pages.entries.get(index))
            .map(|p| p.page.id.clone()))
    }

    fn release(
        self,
        event: &PointerEvent,
        scroll: &ListScrollHandle,
        cx: &mut Context<'_>,
    ) -> Result<()> {
        let Some(mut drag) = cx
            .read(self.drag)?
            .filter(|d| d.pointer == event.pointer_id())
        else {
            return Ok(());
        };
        cx.set(self.drag, None)?;
        drag.update(event, scroll);
        let index = drag.from;
        let Some(id) = self.page(cx, index)? else {
            return Ok(());
        };
        if drag.position.is_some() {
            cx.set(self.last, None)?;
            let Some(slot) = drag.slot else {
                return Ok(());
            };
            return edit(self.app, cx, |e, _| {
                let before = e.pages.entries.get(slot).map(|p| p.page.id.clone());
                let Some(change) = e.pages.move_before(&id, before.as_deref()) else {
                    return Ok(false);
                };
                e.record_page_edit(change);
                Ok(true)
            });
        }
        let now = Instant::now();
        if cx.read(self.last)?.is_some_and(|(last, at)| {
            index == last && now.duration_since(at) < Duration::from_millis(400)
        }) {
            cx.set(self.last, None)?;
            return cx.set(self.renaming, Some(id));
        }
        cx.set(self.last, Some((index, now)))?;
        edit(self.app, cx, |e, shaper| {
            e.switch_page(&id, measure(shaper))
        })
    }

    fn input(self, cx: &mut Context<'_>, id: String) -> Div {
        let app = self.app;
        let name = cx
            .read(app.state)
            .expect("workspace")
            .editor()
            .and_then(|e| e.pages.entries.get(e.pages.index(&id)?))
            .map(|p| p.page.name.clone())
            .unwrap_or_default();
        super::editing::input(app, cx, self.renaming, id, name, |e, id, name| {
            e.rename_page(id, name)
        })
    }

    fn entry(self, index: usize, scroll: ListScrollHandle, cx: &mut Context<'_>) -> Div {
        let app = self.app;
        let view = scroll.clone();
        let c = app.colors;
        let hover = cx.signal(false);
        let selected = self
            .active
            .derived(cx, move |&active| active == Some(index))
            .expect("active page");
        let editing = cx
            .derived(move |r| {
                let Some(id) = r.read(self.renaming)? else {
                    return Ok(None);
                };
                Ok(r.read(app.state)?
                    .editor()
                    .filter(|e| e.pages.index(id) == Some(index))
                    .map(|_| id.clone()))
            })
            .expect("editing page");
        let bg = cx
            .derived(move |r| {
                Ok(if *r.read(selected)? {
                    alpha(c.accent, 25)
                } else if *r.read(hover)? {
                    alpha(c.text, 10)
                } else {
                    rgba(0)
                })
            })
            .expect("page background");
        let name = app.state.map(move |s| {
            SharedString::from(
                s.editor()
                    .and_then(|e| e.pages.entries.get(index))
                    .map(|p| p.page.name.clone())
                    .unwrap_or_default(),
            )
        });
        let item = row()
            .w_full()
            .h(px(ROW - 2.))
            .flex_shrink(0.)
            .rounded(px(8.))
            .px(px(8.))
            .gap(px(8.))
            .cursor_pointer()
            .bg(bg)
            .text_color(selected.map(move |v| if *v { c.accent } else { c.text }))
            .on_hover(move |over, cx| cx.set(hover, over))
            .child(
                div()
                    .w(px(3.))
                    .h(px(12.))
                    .rounded(px(2.))
                    .bg(selected.map(move |v| if *v { c.accent } else { rgba(0) })),
            )
            .child(text(name).flex_1().min_w(px(0.)).truncate())
            .on_pointer_down(move |event, cx| {
                if event.is_primary_action() && !app.sidebar_dragging(cx)? {
                    cx.focus(app.focus)?;
                    cx.capture_pointer();
                    cx.set(
                        self.drag,
                        Some(Drag {
                            pointer: event.pointer_id(),
                            from: index,
                            start: event.sample.position,
                            position: None,
                            slot: None,
                        }),
                    )?;
                }
                Ok(())
            })
            .on_pointer_move(move |event, cx| {
                let Some(mut drag) = cx
                    .read(self.drag)?
                    .filter(|d| d.pointer == event.pointer_id() && d.from == index)
                else {
                    return Ok(());
                };
                drag.update(event, &view);
                cx.set(self.drag, Some(drag))
            })
            .on_pointer_up(move |event, cx| {
                if event.is_primary_action() {
                    self.release(event, &scroll, cx)?;
                }
                Ok(())
            })
            .on_pointer_cancel(move |pointer, cx| {
                if cx.read(self.drag)?.is_some_and(|d| d.pointer == pointer) {
                    cx.set(self.drag, None)?;
                }
                Ok(())
            });
        let menu = ui::context_menu(
            app,
            item,
            vec![
                MenuItem::action(t("rename"), move |cx| {
                    let id = self.page(cx, index)?;
                    cx.set(self.renaming, id)
                })
                .icon("pencil"),
                MenuItem::action(t("page-duplicate"), move |cx| {
                    add_page(app, cx, Some(index))
                })
                .icon("copy"),
                MenuItem::action(t("page-delete"), move |cx| {
                    if let Some(id) = self.page(cx, index)? {
                        app.records.delete_page(app, id, cx)?;
                    }
                    Ok(())
                })
                .icon("trash-2")
                .destructive(true)
                .disabled(self.count.map(|n| *n <= 1)),
            ],
        );
        let marker = self.drag.map(move |drag| {
            let Some(Drag {
                from,
                slot: Some(slot),
                ..
            }) = *drag
            else {
                return rgba(0);
            };
            if (slot < from && slot == index) || (slot > from + 1 && slot == index + 1) {
                c.accent
            } else {
                rgba(0)
            }
        });
        div()
            .items_stretch()
            .h(px(ROW))
            .child(
                div()
                    .items_stretch()
                    .display(editing.map(|id| ui::show(id.is_none())))
                    .child(menu),
            )
            .child_when_some(editing, move |id| {
                let id = id.clone();
                component(move |cx| self.input(cx, id))
            })
            .child(
                div()
                    .absolute()
                    .left(px(0.))
                    .right(px(0.))
                    .h(px(2.))
                    .rounded(px(1.))
                    .top(self.drag.map(move |drag| {
                        px(if drag.and_then(|d| d.slot) == Some(index) {
                            0.
                        } else {
                            ROW - 2.
                        })
                    }))
                    .bg(marker),
            )
    }
}

pub(super) fn panel(app: App, cx: &mut Context<'_>) -> Div {
    let c = app.colors;
    let open = app
        .panels
        .view
        .derived(cx, |s| !s.pages_collapsed)
        .expect("pages expanded");
    let disclosure = open
        .derived(cx, |v| if *v { "chevron-down" } else { "chevron-right" })
        .expect("pages disclosure");
    let heading = app.state.map(|s| {
        if s.tab().is_some_and(|tab| tab.panels.pages_collapsed)
            && let Some(editor) = s.editor()
        {
            return SharedString::from(&editor.pages.current().page.name);
        }
        SharedString::from(t("pages"))
    });
    let panel = Panel {
        app,
        count: app.page_count,
        active: app
            .state
            .derived(cx, |s| {
                s.editor().and_then(|e| e.pages.index(&e.pages.active))
            })
            .expect("active page index"),
        drag: app.layers.page_drag,
        last: cx.signal(None),
        renaming: cx.signal(None),
    };
    let scroll = ListScrollHandle::new();
    let handle = scroll.clone();
    if let Some(index) = *cx.read(panel.active).expect("current page") {
        scroll.scroll_to(index, ScrollAlignment::Nearest);
    }
    let reveal = scroll.clone();
    cx.subscribe(panel.active, move |active| {
        if let Some(index) = *active {
            reveal.scroll_to(index, ScrollAlignment::Nearest);
        }
    })
    .expect("page reveal");
    div()
        .items_stretch()
        .flex_shrink(0.)
        .bg(alpha(c.text, 6))
        .rounded(px(13.))
        .px(px(8.))
        .pb(open.map(|v| px(if *v { 6. } else { 0. })))
        .child(
            row()
                .h(px(40.))
                .px(px(2.))
                .gap(px(6.))
                .text_color(c.muted)
                .child(
                    row()
                        .gap(px(7.))
                        .cursor_pointer()
                        .flex_1()
                        .min_w(px(0.))
                        .child(icon(disclosure, 14.))
                        .child(text(heading).min_w(px(0.)).truncate())
                        .on_click(move |cx| {
                            app.update_panels(cx, |s| s.pages_collapsed = !s.pages_collapsed)
                        }),
                )
                .child(ui::hint(
                    t("page-new"),
                    button(cx, c, "plus", 16.)
                        .size(px(26.))
                        .rounded(px(6.))
                        .text_color(c.muted)
                        .on_click(move |cx| {
                            app.update_panels(cx, |s| s.pages_collapsed = false)?;
                            add_page(app, cx, None)
                        }),
                )),
        )
        .child(
            uniform_list(panel.count, px(ROW), move |index| {
                let scroll = handle.clone();
                component(move |cx| panel.entry(index, scroll, cx))
            })
            .scroll_handle(&scroll)
            .display(open.map(|v| ui::show(*v)))
            .h(panel.count.map(|n| px((ROW * *n as f32).min(154.))))
            .flex_shrink(0.),
        )
}
