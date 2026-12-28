use super::{
    Scope, Task, create, edit_main, insert,
    prompt::{self, Prompt},
    save_selection,
};
use crate::{
    app::{App, Studio},
    canvas, chrome, document, inspector,
    ui::{self, alpha, button, center, icon, row, show},
};
use rovar_core::{
    document::METADATA_LIMIT,
    geometry::{Point, point},
};
use rovar_i18n::t;
use solor::{
    Context, Div, ImageAsset, Instant, SharedString, Signal, Styled, component, div,
    pointer::{PointerEvent, PointerId},
    px,
    style::ObjectFit,
    text, uniform_list,
};
use solor_widgets::MenuItem;
use std::time::Duration;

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
            .icon("plus"),
        ];
        if scope == Scope::Document {
            let id = self.id.clone();
            items.push(
                MenuItem::action(t("component-edit-main"), move |cx| edit_main(app, cx, &id))
                    .icon("pencil"),
            );
            items.push(
                prompt("component-save-local", "save", |_, id| {
                    Prompt::Save(Some(id))
                })
                .disabled(app.state.map(|s| s.catalog.busy)),
            );
        }
        items.push(prompt("rename", "pencil", Prompt::Rename));
        items.push(prompt("delete", "trash-2", Prompt::Delete).destructive(true));
        items
    }
}

#[derive(Clone, PartialEq)]
pub(super) struct Drag {
    pointer: PointerId,
    card: Card,
    start: Point,
    position: Option<Point>,
}

fn position(event: &PointerEvent) -> Point {
    point(
        event.sample.position.x.get(),
        event.sample.position.y.get() - chrome::HEIGHT,
    )
}

pub fn drag_preview(app: App) -> Div {
    let c = app.colors;
    let drag = app.assets.drag;
    ui::floating_layer().child(
        row()
            .absolute()
            .gap(px(7.))
            .h(px(36.))
            .px(px(10.))
            .max_w(px(180.))
            .rounded(px(8.))
            .bg(c.surface)
            .border(px(1.))
            .border_color(c.accent)
            .text_color(c.accent)
            .display(drag.map(|d| show(d.as_ref().is_some_and(|d| d.position.is_some()))))
            .left(drag.map(|d| px(d.as_ref().and_then(|d| d.position).unwrap_or_default().x + 10.)))
            .top(drag.map(|d| px(d.as_ref().and_then(|d| d.position).unwrap_or_default().y + 10.)))
            .child(icon("component", 15.))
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

fn draggable(app: App, cx: &mut Context<'_>, card: Card, target: Div) -> Div {
    let last = cx.signal(None::<Instant>);
    let drag = app.assets.drag;
    target
        .cursor_pointer()
        .on_pointer_down(move |event, cx| {
            if event.is_primary_action() {
                cx.capture_pointer();
                cx.set(
                    drag,
                    Some(Drag {
                        pointer: event.pointer_id(),
                        card: card.clone(),
                        start: position(event),
                        position: None,
                    }),
                )?;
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
            let pos = position(event);
            let delta = pos - d.start;
            if d.position.is_some() || delta.x.hypot(delta.y) > 4. {
                cx.update_in_place(drag, |d| d.as_mut().unwrap().position = Some(pos))?;
            }
            Ok(())
        })
        .on_pointer_cancel(move |_, cx| cx.set(drag, None))
        .on_pointer_up(move |event, cx| {
            let Some(drag) = cx.update_in_place(drag, Option::take)? else {
                return Ok(());
            };
            if drag.pointer != event.pointer_id() {
                return Ok(());
            }
            let at = if drag.position.is_some() {
                cx.set(last, None)?;
                let pos = position(event);
                let studio = cx.read(app.state)?;
                let dims = studio.gesture.size.get();
                let right = if *cx.read(app.assets.inspector)? {
                    302.
                } else {
                    0.
                };
                if pos.x < 294.
                    || pos.x > dims.width.get() - right
                    || pos.y < 0.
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

fn thumbnail(app: App, cx: &mut Context<'_>, card: &Card) -> Div {
    let c = app.colors;
    let image = cx.signal(None::<ImageAsset>);
    let surface = center()
        .bg(c.workspace)
        .rounded(px(6.))
        .overflow_hidden()
        .paint(move |cx| {
            if let Some(bitmap) = cx.read(image)? {
                cx.paint_image(Default::default(), cx.size, bitmap, ObjectFit::Contain)?;
            }
            Ok(())
        })
        .child(
            icon("component", 21.)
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
                thumbnail(app, cx, &card)
                    .w(px(64.))
                    .h(px(48.))
                    .flex_shrink(0.),
            )
            .child(label)
            .child(
                button(cx, c, "pencil", 14.)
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
            .child(icon("box", 20.).text_color(c.muted))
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
            .child(thumbnail(app, cx, &card).h(px(84.)))
            .child(row().h(px(28.)).px(px(3.)).text_size(px(11.)).child(label))
    };
    let menu = card.menu(app);
    let local = card.scope == Scope::Library;
    div()
        .w_full()
        .min_w(px(0.))
        .items_stretch()
        .inert(app.state.map(move |s| local && s.catalog.busy))
        .child(ui::context_menu(app, draggable(app, cx, card, body), menu))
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
                        .child(icon("plus", 13.))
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
                    d.child(icon("component", 30.).text_color(c.muted))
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

pub fn view(app: App, cx: &mut Context<'_>) -> Div {
    let p = app.assets;
    let c = app.colors;
    let query = p.query;
    let filter = query
        .derived(cx, |s| s.text().trim().to_lowercase())
        .expect("asset search");
    let active = cx
        .derived(move |r| {
            Ok((*r.read(p.sidebar)? && *r.read(p.visible)?).then_some(*r.read(p.scope)?))
        })
        .expect("assets section");
    let mut scopes = row().h(px(28.)).gap(px(4.)).flex_shrink(0.);
    for scope in [Scope::Document, Scope::Library] {
        let selected = p
            .scope
            .derived(cx, move |v| *v == scope)
            .expect("asset scope");
        scopes = scopes.child(
            ui::segment(cx, c, selected, "", t(scope.key()))
                .text_size(px(11.))
                .border(px(0.))
                .h(px(28.))
                .rounded(px(6.))
                .on_click(move |cx| {
                    if scope == Scope::Library && !cx.read(app.state)?.catalog.ready {
                        cx.update_in_place(app.state, |s| s.update_assets(Task::Refresh))?;
                    }
                    cx.set(p.scope, scope)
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
