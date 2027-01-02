use super::{
    Scope, Task, create, edit_main, insert,
    prompt::{self, Prompt},
    save_selection,
};
use crate::{
    app::{App, Studio},
    canvas, chrome, document, inspector,
    ui::{self, alpha, button, center, icon, icons, row, show},
};
use rovar_core::{document::METADATA_LIMIT, geometry::point};
use rovar_i18n::t;
use solor::{
    Context, Div, ImageAsset, Instant, SharedString, Signal, Styled, component, div,
    layout::Origin,
    pointer::{PointerId, PointerKind},
    px,
    style::ObjectFit,
    text,
    text::TextInputState,
    uniform_list,
};
use solor_widgets::MenuItem;
use std::{rc::Rc, time::Duration};

#[derive(Clone, PartialEq)]
struct Card {
    scope: Scope,
    id: String,
    name: String,
    failed: bool,
}

impl Card {
    fn title(&self) -> &str {
        if self.name.is_empty() {
            t("assets-unreadable-component")
        } else {
            &self.name
        }
    }

    fn menu(&self, app: App) -> Vec<MenuItem> {
        let scope = self.scope;
        let prompt = |label, icon, make_prompt: fn(Scope, String) -> Prompt| {
            let card = self.clone();
            MenuItem::action(t(label), move |cx| {
                prompt::begin(
                    app,
                    cx,
                    make_prompt(scope, card.id.clone()),
                    card.name.clone(),
                )
            })
            .icon(icon)
        };
        let id = self.id.clone();
        let mut items = vec![
            MenuItem::action(t("assets-insert"), move |cx| {
                insert(app, cx, scope, &id, None)
            })
            .icon(icons::PLUS),
        ];
        if scope == Scope::Document {
            let id = self.id.clone();
            items.push(
                MenuItem::action(t("component-edit-main"), move |cx| edit_main(app, cx, &id))
                    .icon(icons::PENCIL),
            );
            items.push(
                prompt("component-save-local", icons::SAVE, |_, id| {
                    Prompt::Save(Some(id))
                })
                .disabled(app.state.map(|s| s.catalog.busy)),
            );
        }
        items.push(prompt("rename", icons::PENCIL, Prompt::Rename));
        items.push(prompt("delete", icons::TRASH_2, Prompt::Delete).destructive(true));
        items
    }
}

#[derive(Clone, PartialEq)]
pub(super) struct Drag {
    pointer: PointerId,
    started: Instant,
    card: Card,
    preview: Option<ImageAsset>,
    start: Origin,
    position: Option<Origin>,
}

pub fn drag_preview(app: App, cx: &mut Context<'_>) -> Div {
    let c = app.colors;
    let drag = app.assets.drag;
    let position = drag
        .derived(cx, |d| d.as_ref().and_then(|d| d.position))
        .expect("asset drag position");
    let image = drag
        .derived(cx, |d| d.as_ref().and_then(|d| d.preview.clone()))
        .expect("asset drag preview");
    ui::floating_layer().child(
        ui::drag_preview(position)
            .w(px(112.))
            .p(px(7.))
            .items_stretch()
            .rounded(px(10.))
            .bg(c.surface)
            .border(px(1.))
            .border_color(c.accent)
            .child(
                bitmap(image)
                    .h(px(76.))
                    .display(image.map(|v| show(v.is_some()))),
            )
            .child(
                text(drag.map(|d| {
                    SharedString::from(d.as_ref().map(|d| d.card.name.clone()).unwrap_or_default())
                }))
                .text_size(px(11.))
                .truncate()
                .text_color(c.text),
            ),
    )
}

fn draggable(
    app: App,
    cx: &mut Context<'_>,
    card: Card,
    image: Signal<Option<ImageAsset>>,
    target: Div,
    hold: Option<Signal<Option<Origin>>>,
) -> Div {
    let last = cx.signal(None::<Instant>);
    let drag = app.assets.drag;
    target
        .cursor_pointer()
        .on_pointer_down(move |event, cx| {
            if event.is_primary_action() && !app.sidebar_dragging(cx)? {
                cx.focus(app.focus)?;
                cx.capture_pointer();
                let started = Instant::now();
                let preview = cx.read(image)?.clone();
                cx.set(
                    drag,
                    Some(Drag {
                        pointer: event.pointer_id(),
                        started,
                        card: card.clone(),
                        preview,
                        start: event.sample.position,
                        position: None,
                    }),
                )?;
                if let Some(hold) = hold
                    && event.sample.kind == PointerKind::Touch
                {
                    let at = event.local_position();
                    ui::schedule_long_press(app, cx, move |cx| {
                        // Consume only this stationary contact. Lifting afterwards
                        // must not count as another tap or finish a drag.
                        if !cx.read(drag, |slot| {
                            slot.as_ref()
                                .is_some_and(|d| d.started == started && d.position.is_none())
                        })? {
                            return Ok(false);
                        }
                        cx.set(drag, None)?;
                        cx.set(last, None)?;
                        cx.set(hold, Some(at))?;
                        Ok(true)
                    });
                }
            }
            Ok(())
        })
        .on_pointer_move(move |event, cx| {
            let Some(d) = cx
                .read(drag)?
                .as_ref()
                .filter(|d| d.pointer == event.pointer_id())
            else {
                return Ok(());
            };
            let at = event.sample.position;
            if d.position.is_some() || (at.x - d.start.x).get().hypot((at.y - d.start.y).get()) > 4.
            {
                let origin = ui::drag_origin(event, d.start);
                cx.update_in_place(drag, |d| d.as_mut().unwrap().position = Some(origin))?;
            }
            Ok(())
        })
        .on_pointer_cancel(move |pointer, cx| {
            if cx
                .read(drag)?
                .as_ref()
                .is_some_and(|d| d.pointer == pointer)
            {
                cx.set(drag, None)?;
            }
            Ok(())
        })
        .on_pointer_up(move |event, cx| {
            if !event.is_primary_action() {
                return Ok(());
            }
            let Some(drag) = cx.update_in_place(drag, |slot| {
                slot.take_if(|d| d.pointer == event.pointer_id())
            })?
            else {
                return Ok(());
            };
            let at = if drag.position.is_some() {
                cx.set(last, None)?;
                let at = event.sample.position;
                let pos = point(at.x.get(), at.y.get() - chrome::HEIGHT);
                let studio = cx.read(app.state)?;
                let dims = studio.gesture.size.get();
                let (left, right) = canvas::insets(app, cx)?;
                if pos.x < left
                    || pos.x > dims.width.get() - right
                    || pos.y < 56.
                    || pos.y > dims.height.get() - 76.
                {
                    return Ok(());
                }
                studio.editor().map(|e| e.view.unproject(pos))
            } else {
                let now = Instant::now();
                if !cx
                    .read(last)?
                    .is_some_and(|time| now.duration_since(time) < Duration::from_millis(400))
                {
                    return cx.set(last, Some(now));
                }
                cx.set(last, None)?;
                None
            };
            insert(app, cx, drag.card.scope, &drag.card.id, at)
        })
}

fn bitmap(image: Signal<Option<ImageAsset>>) -> Div {
    center().paint(move |cx| {
        if let Some(bitmap) = cx.read(image)? {
            cx.paint_image(Default::default(), cx.size, bitmap, ObjectFit::Contain)?;
        }
        Ok(())
    })
}

fn thumbnail(
    app: App,
    cx: &mut Context<'_>,
    card: &Card,
    image: Signal<Option<ImageAsset>>,
) -> Div {
    let c = app.colors;
    let surface = bitmap(image)
        .bg(c.workspace)
        .rounded(px(6.))
        .overflow_hidden()
        .child(
            icon(icons::COMPONENT, 21.)
                .text_color(c.muted)
                .display(image.map(|image| show(image.is_none()))),
        );
    let id = card.id.clone();
    match card.scope {
        Scope::Library => {
            let s = cx.read(app.state).expect("library");
            let Some(path) = s.catalog.entry(&id).map(|entry| entry.path.clone()) else {
                return surface;
            };
            cx.spawn(move |cx| async move {
                let result = crate::storage::work(move || {
                    let png = document::reader(&path)?.read("preview", METADATA_LIMIT)?;
                    ImageAsset::from_bytes(&png)
                })
                .await?;
                if let Ok(bitmap) = result {
                    cx.update_in_place(image, |img| *img = Some(bitmap))?;
                }
                Ok(())
            });
            surface
        }
        Scope::Document => {
            let revision = app
                .state
                .derived(cx, |s| {
                    s.tab().and_then(|tab| {
                        Some((
                            tab.file.path.clone(),
                            tab.editor()?.history.borrow().revision(),
                        ))
                    })
                })
                .expect("document revision");
            let rendered = cx.signal(None::<rovar_core::document::Page<document::Asset>>);
            surface.child_match(revision, move |_| {
                let id = id.clone();
                Some(component(move |cx| {
                    let Some(page) = cx
                        .read(app.state)
                        .ok()
                        .and_then(|s| Some(&s.editor()?.pages.components.get(&id)?.page))
                    else {
                        return div();
                    };
                    if cx.read(rendered).expect("component preview").as_ref() == Some(page) {
                        return div();
                    }
                    let page = page.clone();
                    cx.spawn(move |cx| async move {
                        let (page, result) = crate::storage::work(move || {
                            let assets =
                                page.media().map(|a| (a.hash.clone(), a.clone())).collect();
                            let result = canvas::render::preview(&page, &assets)
                                .and_then(|png| ImageAsset::from_bytes(&png));
                            (page, result)
                        })
                        .await?;
                        cx.update_in_place(rendered, |old| *old = Some(page))?;
                        cx.update_in_place(image, |img| *img = result.ok())?;
                        Ok(())
                    });
                    div().absolute()
                }))
            })
        }
    }
}

fn tile(app: App, cx: &mut Context<'_>, card: Card) -> Div {
    let c = app.colors;
    let image = cx.signal(None);
    let hover = cx.signal(false);
    let id = card.id.clone();
    let label = text(card.title().to_owned())
        .truncate()
        .min_w(px(0.))
        .flex_1();
    let body = div()
        .w_full()
        .min_w(px(0.))
        .rounded(px(8.))
        .bg(c.surface)
        .border(px(1.))
        .border_color(hover.map(move |h| {
            alpha(
                if *h { c.accent } else { c.text },
                if *h { 119 } else { 11 },
            )
        }))
        .on_hover(move |h, cx| cx.set(hover, h));
    let body = if card.scope == Scope::Document {
        body.flex_row()
            .items_center()
            .gap(px(10.))
            .h(px(70.))
            .p(px(10.))
            .child(
                thumbnail(app, cx, &card, image)
                    .w(px(64.))
                    .h(px(48.))
                    .flex_shrink(0.),
            )
            .child(label)
            .child(
                button(cx, c, icons::PENCIL, 14.)
                    .size(px(24.))
                    .text_color(c.text)
                    .on_pointer_down(|_, _| Ok(()))
                    .on_click(move |cx| edit_main(app, cx, &id)),
            )
    } else if card.failed {
        return body
            .h(px(124.))
            .items_center()
            .justify_center()
            .gap(px(8.))
            .text_size(px(11.))
            .child(icon(icons::BOX, 20.).text_color(c.muted))
            .child(text(t("assets-load-failed")).text_color(c.muted))
            .child(
                center()
                    .child(text(t("assets-remove")))
                    .text_color(c.accent)
                    .cursor_pointer()
                    .on_click(move |cx| {
                        cx.update_in_place(app.state, |s| {
                            s.update_assets(Task::RemoveFailed(id.clone()))
                        })
                    }),
            );
    } else {
        body.h(px(124.))
            .p(px(5.))
            .items_stretch()
            .overflow_hidden()
            .child(thumbnail(app, cx, &card, image).h(px(84.)))
            .child(row().h(px(28.)).px(px(3.)).text_size(px(11.)).child(label))
    };
    let menu = card.menu(app);
    let local = card.scope == Scope::Library;
    let kind = if local {
        ui::ContextKind::LibraryAsset
    } else {
        ui::ContextKind::Component
    };
    let hold = app.home.mobile().then(|| cx.signal(None::<Origin>));
    let body = draggable(app, cx, card, image, body, hold).when_some(hold, |body, hold| {
        let items = menu.clone();
        body.relative().child_when_some(hold, move |&at| {
            let items = items.clone();
            component(move |cx| {
                let open = cx.signal(true);
                div().absolute().left(at.x).top(at.y).child(
                    kind.at_pointer(app, items, open)
                        .on_open_change(move |visible, cx| {
                            if !visible {
                                cx.set(hold, None)?;
                            }
                            Ok(())
                        })
                        .decorate(move |panel, _| kind.panel(panel, open)),
                )
            })
        })
    });
    div()
        .w_full()
        .min_w(px(0.))
        .items_stretch()
        .inert(app.state.map(move |s| local && s.catalog.busy))
        .child(kind.wrap(app, body, menu))
}

fn names<'a>(s: &'a Studio, query: &'a str) -> impl Iterator<Item = (&'a String, String)> + 'a {
    s.editor().into_iter().flat_map(move |e| {
        e.pages.components.keys().filter_map(move |id| {
            let name = e.pages.component_name(id)?;
            name.to_lowercase().contains(query).then_some((id, name))
        })
    })
}

fn card_at(s: &Studio, scope: Scope, query: &str, index: usize) -> Option<Card> {
    let (id, name, failed) = match scope {
        Scope::Library => {
            let entries = &s.catalog.entries;
            let entry = if query.is_empty() {
                entries.get(index)?
            } else {
                entries
                    .iter()
                    .filter(|e| e.name.to_lowercase().contains(query))
                    .nth(index)?
            };
            (&entry.id, entry.name.clone(), entry.error.is_some())
        }
        Scope::Document if query.is_empty() => {
            let pages = &s.editor()?.pages;
            let id = pages.components.keys().nth(index)?;
            (id, pages.component_name(id)?, false)
        }
        Scope::Document => {
            let (id, name) = names(s, query).nth(index)?;
            (id, name, false)
        }
    };
    Some(Card {
        id: id.clone(),
        name,
        scope,
        failed,
    })
}

fn list(app: App, cx: &mut Context<'_>, query: Signal<String>, scope: Scope) -> Div {
    let c = app.colors;
    let local = scope == Scope::Library;
    let columns = if local { 2 } else { 1 };
    let count = cx
        .derived(move |r| {
            let s = r.read(app.state)?;
            let q = r.read(query)?;
            if q.is_empty() {
                return Ok(if local {
                    s.catalog.entries.len()
                } else {
                    s.editor().map_or(0, |e| e.pages.components.len())
                });
            }
            Ok(if local {
                s.catalog
                    .entries
                    .iter()
                    .filter(|e| e.name.to_lowercase().contains(q))
                    .count()
            } else {
                names(s, q).count()
            })
        })
        .expect("component count");
    let rows = count
        .derived(cx, move |n| n.div_ceil(columns))
        .expect("component rows");
    let empty = query.map(move |q| {
        SharedString::from(t(if !q.is_empty() {
            "assets-no-results"
        } else if local {
            "assets-empty"
        } else {
            "components-document-empty"
        }))
    });
    let active = if local {
        app.assets.can_save
    } else {
        app.assets.can_create
    };
    div()
        .items_stretch()
        .flex_1()
        .min_h(px(0.))
        .gap(px(10.))
        .child(
            row()
                .h(px(28.))
                .flex_shrink(0.)
                .text_size(px(11.))
                .text_color(c.muted)
                .child(text(t("assets-components")).flex_1().truncate())
                .child(
                    row()
                        .h_full()
                        .gap(px(4.))
                        .text_color(c.accent)
                        .cursor_pointer()
                        .display(active.map(move |v| show(local || *v)))
                        .opacity(active.map(|v| if *v { 1. } else { 0.35 }))
                        .child(icon(icons::PLUS, 13.))
                        .child(text(t(if local {
                            "assets-save-selection"
                        } else {
                            "component-create-selection"
                        })))
                        .on_click(move |cx| {
                            if local {
                                save_selection(app, cx)
                            } else {
                                create(app, cx)
                            }
                        }),
                ),
        )
        .when(local, |d| {
            d.child(
                text(t("assets-working"))
                    .text_color(c.muted)
                    .text_size(px(11.))
                    .display(app.state.map(|s| show(s.catalog.busy))),
            )
            .child(
                div()
                    .gap(px(4.))
                    .items_stretch()
                    .text_size(px(11.))
                    .display(app.state.map(|s| show(!s.catalog.error.is_empty())))
                    .child(
                        text(
                            app.state
                                .map(|s| SharedString::from(s.catalog.error.clone())),
                        )
                        .text_color(c.danger),
                    )
                    .child(
                        center()
                            .child(text(t("assets-retry")))
                            .text_color(c.accent)
                            .cursor_pointer()
                            .on_click(move |cx| {
                                cx.update_in_place(app.state, |s| s.update_assets(Task::Refresh))
                            }),
                    ),
            )
        })
        .child(
            div()
                .items_center()
                .pt(px(32.))
                .px(px(6.))
                .gap(px(10.))
                .display(count.map(|n| show(*n == 0)))
                .when(local, |d| {
                    d.child(icon(icons::COMPONENT, 30.).text_color(c.muted))
                })
                .child(
                    text(empty)
                        .text_color(c.muted)
                        .text_center()
                        .text_size(px(12.)),
                )
                .when(local, |d| {
                    d.child(
                        text(query.map(|q| {
                            SharedString::from(t(if q.is_empty() {
                                "assets-empty-hint"
                            } else {
                                "assets-search-hint"
                            }))
                        }))
                        .text_color(c.muted)
                        .text_center()
                        .text_size(px(11.)),
                    )
                }),
        )
        .child(
            uniform_list(rows, px(if local { 134. } else { 78. }), move |index| {
                row()
                    .w_full()
                    .gap(px(8.))
                    .items_start()
                    .children((0..columns).map(move |col| {
                        component(move |cx| {
                            let card = cx
                                .derived(move |r| {
                                    Ok(card_at(
                                        r.read(app.state)?,
                                        scope,
                                        r.read(query)?,
                                        index * columns + col,
                                    ))
                                })
                                .expect("visible component");
                            div().flex_1().min_w(px(0.)).items_stretch().child_match(
                                card,
                                move |card| {
                                    let card = card.clone()?;
                                    Some(component(move |cx| tile(app, cx, card)))
                                },
                            )
                        })
                    }))
            })
            .w_full()
            .flex_1()
            .min_h(px(0.)),
        )
}

pub fn view(app: App, cx: &mut Context<'_>, cache: Rc<ui::panels::Cache>) -> Div {
    let c = app.colors;
    let query = app.assets.query;
    let input = TextInputState::new(cache.asset_search.borrow().as_str());
    cx.update_in_place(query, |v| *v = input)
        .expect("asset search");
    cx.subscribe(query, move |v| {
        v.text().clone_into(&mut cache.asset_search.borrow_mut());
    })
    .expect("asset search text");
    let filter = query
        .derived(cx, |s| s.text().trim().to_lowercase())
        .expect("asset search");
    let active = cx
        .derived(move |r| {
            Ok((*r.read(app.panels.assets)?).then_some(r.read(app.panels.view)?.scope))
        })
        .expect("assets section");
    let mut scopes = row().h(px(28.)).gap(px(4.)).flex_shrink(0.);
    for scope in [Scope::Document, Scope::Library] {
        let selected = app
            .panels
            .view
            .derived(cx, move |s| s.scope == scope)
            .expect("asset scope");
        scopes = scopes.child(
            ui::segment(cx, c, selected, None, t(scope.key()))
                .text_size(px(11.))
                .border(px(0.))
                .h(px(28.))
                .rounded(px(6.))
                .on_click(move |cx| {
                    if scope == Scope::Library && !cx.read(app.state)?.catalog.ready {
                        cx.update_in_place(app.state, |s| s.update_assets(Task::Refresh))?;
                    }
                    app.show_scope(cx, scope)
                }),
        );
    }
    div()
        .items_stretch()
        .px(px(4.))
        .pt(px(10.))
        .pb(px(4.))
        .flex_1()
        .min_h(px(0.))
        .gap(px(12.))
        .child(scopes)
        .child(
            ui::input_frame(app, cx).px(px(14.)).flex_shrink(0.).child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .child(ui::text_input(app, query).placeholder(t("assets-search"))),
            ),
        )
        .child_match(active, move |scope| {
            let scope = (*scope)?;
            Some(component(move |cx| {
                div()
                    .items_stretch()
                    .flex_1()
                    .min_h(px(0.))
                    .gap(px(12.))
                    .child(inspector::color_assets(app, cx, filter, scope))
                    .child(list(app, cx, filter, scope))
            }))
        })
}
