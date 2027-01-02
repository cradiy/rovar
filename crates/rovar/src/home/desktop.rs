use super::{Files, Section, cards, catalog::Card, elapsed, preview, refresh_button, workspace};
use crate::{
    app::{App, records},
    ui::{self, Menu, Palette, alpha, center, icon, icons, menu_button, row, show},
};
use rovar_core::session::PAGE_SIZE;
use rovar_i18n::{count, message, t};
use solor::{
    Context, Div, IntoElement, ScrollHandle, SharedString, Signal, Styled, color_stop, component,
    div,
    layout::{Origin, Size},
    linear_gradient, px, text,
};
use solor_widgets::{Pagination, PaginationItemKind};

const TOP_PADDING: f32 = 44.;
const TITLE_HEIGHT: f32 = 45.;
const START_HEIGHT: f32 = 176.;
const SECTION_GAP: f32 = 32.;
const TAB_HEIGHT: f32 = 46.;

fn art(primary: bool, c: Palette) -> Div {
    let mut art = div()
        .absolute()
        .right(px(0.))
        .top(px(0.))
        .w(px(230.))
        .h(px(174.));
    if !primary {
        for (x, y) in [(107., 26.), (91., 39.), (75., 53.)] {
            art = art.child(
                center()
                    .absolute()
                    .left(px(x))
                    .top(px(y))
                    .w(px(78.))
                    .h(px(84.))
                    .bg(c.surface)
                    .border(px(1.))
                    .border_color(alpha(c.accent, 36))
                    .rounded(px(8.))
                    .when(x == 75., |node| {
                        node.child(icon(icons::PLUS, 30.).text_color(alpha(c.accent, 85)))
                    }),
            );
        }
        return art;
    }
    art.paint(move |cx| {
        let p = |x, y| Origin { x: px(x), y: px(y) };
        let curve = |a: (f32, f32), b: (f32, f32), d: (f32, f32), e: (f32, f32)| {
            (0..=48).map(move |i| {
                let t = i as f32 / 48.;
                let s = 1. - t;
                let f = |a, b, d, e| {
                    s * s * s * a + 3. * s * s * t * b + 3. * s * t * t * d + t * t * t * e
                };
                p(f(a.0, b.0, d.0, e.0), f(a.1, b.1, d.1, e.1))
            })
        };
        let ribbon = curve((75., 15.), (142., -36.), (157., 105.), (205., 55.))
            .chain(curve((205., 55.), (266., -4.), (274., 117.), (168., 148.)))
            .chain(curve((168., 148.), (72., 177.), (135., 55.), (75., 15.)))
            .collect::<Vec<_>>();
        cx.fill_polygon(
            ribbon,
            linear_gradient(
                140.,
                [
                    color_stop(alpha(c.accent, 50), 0.),
                    color_stop(alpha(c.accent, 8), 1.),
                ],
            )?,
        )?;
        cx.stroke_polyline(
            curve((30., 77.), (98., -30.), (161., 143.), (209., 29.)).collect::<Vec<_>>(),
            px(1.4),
            alpha(c.accent, 187),
        )?;
        for (x, y, u, v) in [(30., 77., 76., 3.), (209., 29., 173., 100.)] {
            cx.stroke_polyline([p(x, y), p(u, v)], px(1.), alpha(c.accent, 85))?;
            cx.fill_circle(p(u, v), px(2.5), alpha(c.accent, 170))?;
            cx.fill_circle(p(u, v), px(1.5), c.selected)?;
            cx.fill_rounded_rect(
                p(x - 3., y - 3.),
                Size {
                    width: px(6.),
                    height: px(6.),
                },
                px(1.),
                c.accent,
            )?;
        }
        Ok(())
    })
}

fn start(app: App, cx: &mut Context<'_>, primary: bool) -> Div {
    let c = app.colors;
    let hovered = cx.signal(false);
    let (name, title, hint, key) = if primary {
        (icons::PLUS, "new-document", "home-new-detail", "N")
    } else {
        (icons::FOLDER_OPEN, "open-document", "home-open-detail", "O")
    };
    let modifier = if solor::keyboard::uses_command_modifier() {
        "⌘"
    } else {
        "Ctrl"
    };
    div()
        .items_stretch()
        .flex_1()
        .min_w(px(0.))
        .h(px(START_HEIGHT))
        .overflow_hidden()
        .rounded(px(16.))
        .justify_between()
        .bg(if primary { c.selected } else { c.surface })
        .border(px(1.))
        .border_color(hovered.map(move |hover| {
            if *hover {
                alpha(c.accent, 172)
            } else if primary {
                alpha(c.accent, 62)
            } else {
                alpha(c.text, 23)
            }
        }))
        .on_hover(move |v, cx| cx.set(hovered, v))
        .p(px(24.))
        .cursor_pointer()
        .child(art(primary, c))
        .child(
            center()
                .size(px(32.))
                .rounded(px(9.))
                .bg(alpha(c.text, 7))
                .border(px(1.))
                .border_color(alpha(c.text, 23))
                .child(icon(name, 18.)),
        )
        .child(
            div()
                .items_stretch()
                .gap(px(5.))
                .child(
                    text(t(title))
                        .text_size(px(19.))
                        .font_weight(700)
                        .line_height(px(28.)),
                )
                .child(
                    row()
                        .justify_between()
                        .child(text(t(hint)).text_color(c.muted).line_height(px(18.)))
                        .child(
                            text(format!("{modifier}+{key}"))
                                .text_size(px(10.))
                                .text_color(alpha(c.accent, 135)),
                        ),
                ),
        )
        .on_click(move |cx| {
            if primary {
                app.new_tab(cx)
            } else {
                app.choose_file(cx)
            }
        })
}

fn grid(c: Palette, width: Signal<f32>) -> Div {
    center()
        .h(width.map(|w| px(w * 0.57)))
        .bg(c.panel)
        .overflow_hidden()
        .paint(move |cx| {
            for x in (12..cx.size.width.get() as usize).step_by(20) {
                for y in (12..cx.size.height.get() as usize).step_by(20) {
                    cx.fill_rect(
                        Origin {
                            x: px(x as f32),
                            y: px(y as f32),
                        },
                        Size {
                            width: px(1.),
                            height: px(1.),
                        },
                        alpha(c.accent, 28),
                    )?;
                }
            }
            Ok(())
        })
}

fn card(
    app: App,
    cx: &mut Context<'_>,
    key: Signal<Card>,
    width: Signal<f32>,
    all: bool,
) -> solor::AnyElement {
    let c = app.colors;
    let hover = cx.signal(false);
    let target = div()
        .items_stretch()
        .w(width.map(|w| px(*w)))
        .min_w(px(0.))
        .overflow_hidden()
        .rounded(px(13.))
        .cursor_pointer()
        .bg(hover.map(move |hover| if *hover { c.hover } else { c.panel }))
        .on_hover(move |v, cx| cx.set(hover, v))
        .border(px(1.))
        .border_color(hover.map(move |hover| {
            if *hover {
                alpha(c.accent, 136)
            } else {
                alpha(c.text, 18)
            }
        }));
    let footer = |glyph: solor::EmbeddedSvg, title: String, detail: String| {
        row()
            .p(px(16.))
            .gap(px(12.))
            .child(
                center()
                    .size(px(34.))
                    .rounded(px(9.))
                    .bg(alpha(c.accent, 15))
                    .text_color(c.accent)
                    .child(icon(glyph, 16.)),
            )
            .child(
                div()
                    .items_stretch()
                    .flex_1()
                    .min_w(px(0.))
                    .gap(px(4.))
                    .child(text(title).font_weight(500).text_size(px(13.)).truncate())
                    .child(text(detail).text_size(px(11.)).text_color(c.muted)),
            )
    };
    match cx.read(key).expect("mounted file").clone() {
        Card::Folder(folder) => {
            let id = folder.folder.id;
            let folder_art = cards::folder_art(
                app,
                cx,
                &folder,
                false,
                center()
                    .absolute()
                    .inset(px(18.))
                    .rounded(px(5.))
                    .overflow_hidden()
                    .border(px(1.))
                    .border_color(alpha(c.text, 21)),
            );
            let items: Vec<_> = app
                .home
                .prompts
                .folder_actions(app, id)
                .into_iter()
                .map(super::FileAction::menu_item)
                .collect();
            let more = ui::ContextKind::Document.more(app, cx, &items);
            let target = target
                .child(grid(c, width).child(folder_art))
                .child(
                    footer(
                        icons::FOLDER,
                        folder.folder.name,
                        count("folder-items", folder.count),
                    )
                    .child(more),
                )
                .on_click(move |cx| app.home.navigate(app, cx, Section::Files(Some(id))));
            ui::ContextKind::Document
                .wrap(app, target, items)
                .into_element()
        }
        Card::Project(file, _) => {
            let path = file.path.clone();
            let details = footer(icons::PEN_TOOL, file.title.clone(), elapsed(file.modified));
            let key = cx.signal(file);
            let target = target
                .child(preview(app, cx, key, grid(c, width), true))
                .child(details)
                .on_click(move |cx| app.open_recent(cx.read(key)?.clone(), cx));
            records::menu(
                app,
                target,
                path,
                if all {
                    records::Source::All
                } else {
                    records::Source::Recent
                },
            )
            .into_element()
        }
        Card::Board(..) => div().into_element(),
    }
}

fn pagination(app: App, cx: &mut Context<'_>, width: Signal<f32>) -> Div {
    let c = app.colors;
    let Files { page, total, .. } = app.home;
    let range = cx
        .derived(move |r| {
            let page = *r.read(page)?;
            let total = *r.read(total)?;
            Ok(SharedString::from(message(
                "home-page-range",
                &[
                    ("start", (page * PAGE_SIZE + 1).to_string()),
                    ("end", ((page + 1) * PAGE_SIZE).min(total).to_string()),
                    ("total", total.to_string()),
                ],
            )))
        })
        .expect("file range");
    let pages = Pagination::from_items(total)
        .page_size(PAGE_SIZE)
        .page(page.map(|p| p + 1))
        .on_page_change(move |p, cx| app.home.refresh(app, cx, p - 1))
        .style_with(|s| {
            s.gap = px(4.);
            s.icon_size = px(15.);
        })
        .item_style_with(move |s, kind, state| {
            let current = kind == PaginationItemKind::ActivePage;
            let hovered = state.hovered && !state.disabled;
            s.width = (kind == PaginationItemKind::NavButton).then_some(px(28.));
            s.min_width = px(28.);
            s.height = px(28.);
            s.padding_x = px(6.);
            s.radius = px(6.);
            s.border_width = px(0.);
            s.font_size = px(12.);
            s.font_weight = 400;
            s.bg = if current {
                alpha(c.accent, 34)
            } else if hovered {
                alpha(c.text, 8)
            } else {
                solor::rgba(0)
            }
            .into();
            s.fg = if current {
                c.accent
            } else if hovered {
                c.text
            } else {
                c.muted
            };
        });
    center()
        .display(total.map(|n| show(*n > 0)))
        .flex_shrink(0.)
        .border_t(px(1.))
        .border_color(alpha(c.text, 12))
        .child(
            row()
                .w(width.map(|w| px(*w)))
                .py(px(12.))
                .gap(px(8.))
                .flex_wrap()
                .justify_between()
                .child(text(range).text_size(px(12.)).text_color(c.muted))
                .child(pages),
        )
}

pub fn view(app: App, cx: &mut Context<'_>) -> Div {
    let c = app.colors;
    // Measure the whole workspace so hiding the pager for an empty folder
    // doesn't change the viewport used to reserve space for the file list.
    let (viewport, metrics) = ScrollHandle::with_metrics_signal(cx);
    let scroll = app.home.scroll(cx);
    let width = metrics
        .derived(cx, |metrics| {
            metrics.map_or(1160., |m| (m.viewport.width.get() - 96.).clamp(320., 1160.))
        })
        .expect("home width");
    let card_width = width
        .derived(cx, |w| {
            let columns = if *w >= 940. { 3. } else { 2. };
            (w - (columns - 1.) * 20.) / columns
        })
        .expect("file card width");
    let Files {
        cards,
        entry_y,
        total,
        query,
        section,
        sort,
        ..
    } = app.home;
    let all = section
        .derived(cx, |s| matches!(s, Section::Files(_)))
        .expect("all files tab");
    let sort = sort
        .derived(cx, |s| super::sort_label(*s))
        .expect("file order");
    // Preserve just the part of the header that was already scrolled away.
    // Deeper positions in a long grid must not push a short folder offscreen.
    let content_height = cx
        .derived(move |r| {
            let y = *r.read(entry_y)?;
            if y == px(0.) || r.read(section)?.folder().is_none() {
                return Ok(px(0.));
            }
            let header = TOP_PADDING + TITLE_HEIGHT + START_HEIGHT + SECTION_GAP * 2. + TAB_HEIGHT;
            let viewport = r.read(metrics)?.map_or(px(0.), |m| m.viewport.height);
            Ok(viewport + y.min(px(header)))
        })
        .expect("folder list height");
    app.home.refresh_current(app, cx).expect("recent files");
    let tab = |show_all: bool, label| {
        row()
            .gap(px(8.))
            .h(px(TAB_HEIGHT))
            .cursor_pointer()
            .text_color(all.map(move |a| if *a == show_all { c.text } else { c.muted }))
            .border_b(px(2.))
            .border_color(all.map(move |a| {
                if *a == show_all {
                    c.accent
                } else {
                    alpha(c.accent, 0)
                }
            }))
            .child(text(t(label)).text_size(px(13.)).font_weight(500))
            .child(
                center()
                    .display(all.map(move |a| show(*a == show_all)))
                    .px(px(6.))
                    .py(px(1.))
                    .rounded(px(5.))
                    .bg(alpha(c.accent, 24))
                    .child(
                        text(total.map(|n| SharedString::from(n.to_string())))
                            .text_size(px(10.))
                            .text_color(c.accent),
                    ),
            )
            .on_click(move |cx| {
                if show_all && cx.read(section)?.folder().is_some() {
                    return app.home.navigate(app, cx, Section::ROOT);
                }
                cx.set(
                    section,
                    if show_all {
                        Section::ROOT
                    } else {
                        Section::Recent
                    },
                )?;
                app.home.refresh(app, cx, 0)
            })
    };
    let search = crate::ui::search_input(
        app,
        crate::ui::text_input(app, query)
            .placeholder(t("home-search"))
            .on_change(move |_, cx| app.home.refresh(app, cx, 0)),
    )
    .mb(px(8.))
    .w(px(220.))
    .bg(alpha(c.text, 4))
    .border(px(1.))
    .border_color(alpha(c.text, 15));
    let source_hover = cx.signal(false);
    let source_bg = cx
        .derived(move |r| {
            Ok(
                if *r.read(source_hover)? || *r.read(app.menu)? == Some(Menu::Source) {
                    c.hover
                } else {
                    c.surface
                },
            )
        })
        .expect("workspace button");
    let content = div()
        .w(width.map(|w| px(*w)))
        .min_h(content_height)
        .flex_shrink(0.)
        .items_stretch()
        .pt(px(TOP_PADDING))
        .pb(px(48.))
        .gap(px(SECTION_GAP))
        .child(
            row()
                .h(px(TITLE_HEIGHT))
                .justify_between()
                .child(text(t("home-title")).font_weight(700).text_size(px(28.)))
                .when(!crate::LOCAL_WEB, |header| {
                    header.child(
                        row()
                            .child(menu_button(
                                app,
                                Menu::Source,
                                row()
                                    .h(px(36.))
                                    .max_w(px(260.))
                                    .px(px(12.))
                                    .gap(px(9.))
                                    .rounded(px(9.))
                                    .bg(source_bg)
                                    .on_hover(move |over, cx| cx.set(source_hover, over))
                                    .border(px(1.))
                                    .border_color(c.border)
                                    .child_match(
                                        app.state
                                            .map(|s| s.source.as_ref().is_some_and(|w| w.team)),
                                        move |&team| {
                                            Some(
                                                icon(
                                                    if team { icons::USERS } else { icons::HOUSE },
                                                    16.,
                                                )
                                                .text_color(c.accent),
                                            )
                                        },
                                    )
                                    .child(
                                        text(
                                            app.state.map(|s| SharedString::from(s.source_label())),
                                        )
                                        .text_size(px(13.))
                                        .truncate(),
                                    )
                                    .child(icon(icons::CHEVRON_DOWN, 13.).text_color(c.muted)),
                            ))
                            .child(refresh_button(app, cx)),
                    )
                }),
        )
        .child(
            row()
                .gap(px(20.))
                .child(start(app, cx, true))
                .child(start(app, cx, false)),
        )
        .child(
            div()
                .items_stretch()
                .gap(px(22.))
                .child(
                    row()
                        .gap(px(24.))
                        .border_b(px(1.))
                        .border_color(alpha(c.text, 14))
                        .child(tab(false, "recent-files"))
                        .child(tab(true, "all-files"))
                        .child(div().flex_1())
                        .child(ui::hint(
                            t("folder-new"),
                            ui::button(cx, c, icons::FOLDER_PLUS, 17.)
                                .size(px(32.))
                                .display(all.map(|v| show(*v)))
                                .on_click(move |cx| app.home.prompts.create(app, cx)),
                        ))
                        .child(menu_button(
                            app,
                            Menu::Sort,
                            row()
                                .display(all.map(|v| crate::ui::show(*v)))
                                .gap(px(6.))
                                .label(sort.map(|s| SharedString::from(s.description)))
                                .child(icon(icons::ARROW_UP_DOWN, 14.))
                                .child(text(sort.map(|s| SharedString::from(s.field))))
                                .child(icon(icons::CHEVRON_DOWN, 12.)),
                        ))
                        .child(search),
                )
                .child_match(section, move |active| {
                    let id = active.folder()?;
                    Some(component(move |cx| {
                        row()
                            .gap(px(12.))
                            .child(workspace::breadcrumbs(app, cx, false))
                            .child(ui::hint(
                                t("folder-bring"),
                                ui::button(cx, c, icons::FOLDER_OPEN, 17.)
                                    .size(px(32.))
                                    .on_click(move |cx| app.home.prompts.choose(app, cx, id)),
                            ))
                    }))
                })
                .child(
                    div()
                        .display(total.map(|n| crate::ui::show(*n == 0)))
                        .flex_col()
                        .h(px(220.))
                        .items_center()
                        .justify_center()
                        .gap(px(16.))
                        .child(
                            center()
                                .size(px(48.))
                                .rounded(px(15.))
                                .bg(alpha(c.muted, 13))
                                .child(icon(icons::FILES, 20.)),
                        )
                        .child(
                            text(
                                cx.derived(move |r| {
                                    Ok(SharedString::from(t(if r.read(query)?.text().is_empty() {
                                        if r.read(section)?.folder().is_some() {
                                            "folder-empty"
                                        } else {
                                            "home-empty"
                                        }
                                    } else {
                                        "home-no-results"
                                    })))
                                })
                                .expect("empty library"),
                            )
                            .text_size(px(13.))
                            .text_color(c.muted),
                        ),
                )
                .child_match(all, move |&all| {
                    Some(div().flex_row().flex_wrap().gap(px(20.)).keyed_children(
                        cards,
                        move |card_key| {
                            component(move |cx| card(app, cx, card_key, card_width, all))
                        },
                    ))
                }),
        );
    let files = div()
        .flex_1()
        .min_h(px(0.))
        .overflow_y_scroll()
        .track_scroll(&scroll)
        .items_center()
        .child(content);
    div()
        .flex_1()
        .min_h(px(0.))
        .overflow_x_auto()
        .track_scroll(&viewport)
        .items_stretch()
        .child(files)
        .child(pagination(app, cx, width))
}
