use crate::{
    app::App,
    canvas::measure,
    document::Canvas,
    ui::{self, alpha, button, icon, icons, row},
};
use anyhow::Result;
use rovar_core::document::Page;
use rovar_i18n::{message, t};
use solor::{
    Context, Div, ListScrollHandle, ScrollAlignment, SharedString, Signal, Styled, TextShaper,
    component, div,
    layout::Origin,
    pointer::{PointerEvent, PointerId},
    px, rgba, text, uniform_list,
};
use solor_widgets::MenuItem;

fn row_height(app: App) -> f32 {
    if app.home.mobile() { 46. } else { 34. }
}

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

pub fn destinations(app: App, e: &Canvas) -> MenuItem {
    let pages = e
        .pages
        .entries
        .iter()
        .filter(|entry| entry.page.id != e.pages.active)
        .map(|entry| {
            let id = entry.page.id.clone();
            MenuItem::action(entry.page.name.clone(), move |cx| {
                edit(app, cx, |e, shaper| {
                    e.move_selection_to_page(&id, measure(shaper))
                })
            })
        })
        .collect();
    MenuItem::submenu(t("page-move-selection"), pages)
        .icon(icons::FILES)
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
    fn update(&mut self, app: App, event: &PointerEvent, scroll: &ListScrollHandle) {
        if self.position.is_none() && !super::moved(self.start, event) {
            return;
        }
        self.position = Some(ui::drag_origin(event, self.start));
        self.slot = super::drop_row(event, self.from, row_height(app), scroll)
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
    clicks: Signal<ui::DoubleClick<String>>,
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

    fn rename(self, id: String, cx: &mut Context<'_>) -> Result<()> {
        if self.app.home.mobile() {
            return self.app.records.rename_item(
                self.app,
                crate::app::records::Rename::Page(id),
                cx,
            );
        }
        cx.set(self.renaming, Some(id))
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
        drag.update(self.app, event, scroll);
        let index = drag.from;
        let Some(id) = self.page(cx, index)? else {
            return Ok(());
        };
        if drag.position.is_some() {
            cx.read(self.clicks)?.clear();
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
        if self.app.home.mobile() {
            return Ok(());
        }
        self.activate(id, drag.start, cx)
    }

    fn activate(self, id: String, at: Origin, cx: &mut Context<'_>) -> Result<()> {
        if cx.read(self.clicks)?.press_at(id.clone(), at) {
            return self.rename(id, cx);
        }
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
        let touch = app.home.mobile();
        let height = row_height(app);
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
                Ok(if *r.read(hover)? {
                    alpha(c.text, 10)
                } else if *r.read(selected)? {
                    alpha(c.accent, 25)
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
            .h(px(height - 2.))
            .flex_shrink(0.)
            .rounded(px(8.))
            .px(px(8.))
            .gap(px(8.))
            .when(touch, |row| row.pr(px(0.)).gap(px(4.)))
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
            .child(
                text(name)
                    .flex_1()
                    .min_w(px(0.))
                    .truncate()
                    .display(editing.map(|id| ui::show(id.is_none()))),
            )
            .child_when_some(editing, move |id| {
                let id = id.clone();
                component(move |cx| self.input(cx, id).touch_pan_exclude(true))
            });
        let drag_source = move |target: Div| {
            target
                .on_pointer_down(move |event, cx| {
                    if event.is_primary_action()
                        && cx.read(editing)?.is_none()
                        && !app.sidebar_dragging(cx)?
                    {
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
                    drag.update(app, event, &view);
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
                })
        };
        let actions = vec![
            MenuItem::action(t("rename"), move |cx| {
                if let Some(id) = self.page(cx, index)? {
                    self.rename(id, cx)?;
                }
                Ok(())
            })
            .icon(icons::PENCIL),
            MenuItem::action(t("page-duplicate"), move |cx| {
                add_page(app, cx, Some(index))
            })
            .icon(icons::COPY),
            MenuItem::action(t("page-delete"), move |cx| {
                if let Some(id) = self.page(cx, index)? {
                    app.records.delete_page(app, id, cx)?;
                }
                Ok(())
            })
            .icon(icons::TRASH_2)
            .destructive(true)
            .disabled(self.count.map(|n| *n <= 1)),
        ];
        let kind = ui::ContextKind::Page;
        let item = if touch {
            let grip = ui::center()
                .w(px(36.))
                .h_full()
                .display(self.count.map(|n| ui::show(*n > 1)))
                .text_color(c.muted)
                .child(icon(icons::GRIP_VERTICAL, 17.));
            let open = cx.signal(false);
            let item = item
                .on_click(move |cx| {
                    if let Some(id) = self.page(cx, index)? {
                        self.activate(id, Origin::default(), cx)?;
                    }
                    Ok(())
                })
                .child(drag_source(grip))
                .child(kind.more_with_open(app, cx, &actions, open));
            ui::long_press_menu(app, item, open)
        } else {
            drag_source(item)
        };
        let menu = kind.wrap(app, item, actions);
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
        div().items_stretch().h(px(height)).child(menu).child(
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
                        height - 2.
                    })
                }))
                .bg(marker),
        )
    }
}

pub(super) fn panel(app: App, cx: &mut Context<'_>) -> Div {
    let c = app.colors;
    let touch = app.home.mobile();
    let height = row_height(app);
    let open = app
        .panels
        .view
        .derived(cx, |s| !s.pages_collapsed)
        .expect("pages expanded");
    let disclosure = open
        .derived(cx, |v| icons::disclosure(*v))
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
        clicks: cx.signal(ui::DoubleClick::default()),
        renaming: cx.signal(None),
    };
    let scroll = ListScrollHandle::new();
    let handle = scroll.clone();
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
                .h(px(if touch { 44. } else { 40. }))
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
                    button(cx, c, icons::PLUS, 16.)
                        .size(px(if touch { 42. } else { 26. }))
                        .rounded(px(6.))
                        .text_color(c.muted)
                        .on_click(move |cx| {
                            app.update_panels(cx, |s| s.pages_collapsed = false)?;
                            add_page(app, cx, None)
                        }),
                )),
        )
        .child(
            uniform_list(panel.count, px(height), move |index| {
                let scroll = handle.clone();
                component(move |cx| panel.entry(index, scroll, cx))
            })
            .scroll_handle(&scroll)
            .display(open.map(|v| ui::show(*v)))
            .h(panel.count.map(move |n| px((height * *n as f32).min(154.))))
            .flex_shrink(0.),
        )
}
