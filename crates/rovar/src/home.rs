use crate::{
    app::{App, Studio, records},
    ui::{self, Menu, Palette, alpha, center, icon, menu_button, row, show},
};
use rovar_core::session::{FileSort, PAGE_SIZE, Recent};
use rovar_i18n::{count, message, t};
use solor::{
    Context, Div, ScrollHandle, SharedString, Styled, color_stop, component, div,
    layout::{Origin, Size},
    linear_gradient, px,
    style::{BoxShadow, ObjectFit},
    text,
    text::TextInputState,
};
use solor::{Signal, SignalVec};
use solor_widgets::{Pagination, PaginationItemKind};
use std::rc::Rc;
use web_time::{SystemTime, UNIX_EPOCH};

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
                        node.child(icon("plus", 30.).text_color(alpha(c.accent, 85)))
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
        ("plus", "new-document", "home-new-detail", "N")
    } else {
        ("folder-open", "open-document", "home-open-detail", "O")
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
        .h(px(176.))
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

#[cfg(not(target_family = "wasm"))]
fn cover_image(path: std::path::PathBuf) -> impl solor::IntoElement {
    solor::image(path)
        .w_full()
        .h_full()
        .object_fit(ObjectFit::Contain)
}

#[cfg(target_family = "wasm")]
fn cover_image(path: std::path::PathBuf) -> impl solor::IntoElement {
    component(move |cx| {
        let image = cx.signal(None::<solor::ImageAsset>);
        cx.spawn(move |cx| async move {
            let bytes = crate::storage::file(path).read().await?;
            let asset = solor::ImageAsset::from_bytes(&bytes)?;
            cx.update_in_place(image, |slot| *slot = Some(asset))
        });
        div().w_full().h_full().paint(move |cx| {
            if let Some(asset) = cx.read(image)? {
                cx.paint_image(Default::default(), cx.size, asset, ObjectFit::Contain)?;
            }
            Ok(())
        })
    })
}

fn preview(app: App, cx: &mut Context<'_>, key: Signal<Recent>, container: Div, card: bool) -> Div {
    let c = app.colors;
    let file = cx.read(key).expect("preview file");
    let studio = cx.read(app.state).expect("workspace");
    let directory = studio.library.directory.clone();
    let previews = directory.join("previews");
    let cover = move |name: Option<&String>| {
        let Some(name) = name else {
            return if card {
                blank_canvas(c)
            } else {
                center().child(icon("frame", 30.).text_color(c.muted))
            };
        };
        center()
            .absolute()
            .inset(px(if card { 18. } else { 0. }))
            .overflow_hidden()
            .rounded(px(7.))
            .bg(c.workspace)
            .when(card, |node| {
                node.rounded(px(5.))
                    .border(px(1.))
                    .border_color(alpha(c.text, 21))
            })
            .child(cover_image(previews.join(name)))
    };
    if file.preview.is_some()
        || studio
            .tabs
            .iter()
            .any(|t| t.file.path == file.path && t.dirty())
    {
        return container.child(cover(file.preview.as_ref()));
    }
    let path = file.path.clone();
    let modified = file.modified;
    cx.spawn(move |cx| async move {
        let name = match crate::document::recover_preview(path.clone(), &directory).await {
            Ok(Some(name)) => name,
            Ok(None) => return Ok(()),
            Err(error) => {
                log::warn!(
                    "Could not restore preview for {}: {error:#}",
                    path.display()
                );
                return Ok(());
            }
        };
        let preview = cx.update_in_place(app.state, |studio| {
            let mut session = studio.library.session.borrow_mut();
            let file = session
                .recent
                .iter_mut()
                .find(|f| f.path == path && f.modified == modified)?;
            let name = file.preview.get_or_insert(name).clone();
            drop(session);
            if let Some(tab) = studio.tab_at_mut(&path)
                && tab.file.modified == modified
                && !tab.dirty()
            {
                tab.file.preview.get_or_insert_with(|| name.clone());
            }
            Some(name)
        })?;
        if let Some(name) = preview {
            cx.update_in_place(key, |file| file.preview = Some(name))?;
        }
        Ok(())
    });
    container.child_match(key.map(|f| f.preview.clone()), move |name| {
        Some(cover(name.as_ref()))
    })
}

pub fn tab_preview(app: App, cx: &mut Context<'_>, id: &str) -> Div {
    let c = app.colors;
    let studio = cx.read(app.state).expect("workspace");
    let Some(file) = studio
        .tabs
        .iter()
        .find(|t| t.file.path.to_string_lossy() == id)
        .map(|tab| tab.file.clone())
    else {
        return div();
    };
    let mut card = div()
        .w_full()
        .items_stretch()
        .p(px(10.))
        .gap(px(10.))
        .child(
            div()
                .px(px(2.))
                .min_w(px(0.))
                .max_h(px(56.))
                .overflow_hidden()
                .text_size(px(13.))
                .text_color(c.text)
                .child(text(file.title.clone())),
        );
    {
        let remote = studio.library.servers.read();
        if let Some(link) = remote.link(&file.path)
            && let Some(account) = remote.connection(&link.connection)
        {
            let space = if account.space.kind == "team" {
                "users"
            } else {
                "house"
            };
            card = card.child(
                row()
                    .px(px(2.))
                    .gap(px(7.))
                    .text_size(px(11.))
                    .text_color(c.muted)
                    .child(icon("user", 12.))
                    .child(
                        div()
                            .max_w(px(90.))
                            .min_w(px(0.))
                            .child(text(account.identity.username.clone()).truncate()),
                    )
                    .child(text("·").flex_shrink(0.))
                    .child(icon(space, 12.))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .child(text(account.space_label()).truncate()),
                    ),
            );
        }
    }
    let container = center()
        .w_full()
        .h(px(168.))
        .overflow_hidden()
        .rounded(px(7.))
        .bg(c.workspace);
    let key = cx.signal(file);
    card.child(preview(app, cx, key, container, false))
}

fn blank_canvas(c: Palette) -> Div {
    let mut canvas = center()
        .w(px(124.))
        .h(px(88.))
        .bg(c.surface)
        .border(px(1.))
        .border_color(alpha(c.accent, 102))
        .shadow(Rc::<[_]>::from([BoxShadow::new(
            px(0.),
            px(8.),
            solor::rgba(0x00000038),
        )
        .blur(px(20.))]))
        .child(icon("frame", 22.).text_color(alpha(c.accent, 128)));
    for (x, y) in [(0., 0.), (0., 88.), (124., 0.), (124., 88.)] {
        canvas = canvas.child(
            div()
                .absolute()
                .size(px(5.))
                .left(px(x - 3.))
                .top(px(y - 3.))
                .bg(c.accent),
        );
    }
    canvas
}

fn artwork(app: App, key: Signal<Recent>, width: Signal<f32>, cx: &mut Context<'_>) -> Div {
    let c = app.colors;
    let grid = center()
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
        });
    preview(app, cx, key, grid, true)
}

pub(crate) fn elapsed(modified: u64) -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
        .saturating_sub(modified);
    match seconds {
        0..60 => t("edited-now").into(),
        60..3600 => count("edited-minutes", (seconds / 60) as usize),
        3600..86400 => count("edited-hours", (seconds / 3600) as usize),
        _ => count("edited-days", (seconds / 86400) as usize),
    }
}

#[derive(Clone, Copy)]
pub struct Files {
    cards: SignalVec<Recent>,
    page: Signal<usize>,
    total: Signal<usize>,
    pub(crate) sort: Signal<FileSort>,
    all: Signal<bool>,
    pub(crate) query: Signal<TextInputState>,
}

impl Files {
    pub fn new(cx: &mut Context<'_>) -> Self {
        Self {
            cards: cx.signal_vec([]),
            page: cx.signal(0),
            total: cx.signal(0),
            sort: cx.signal(Default::default()),
            all: cx.signal(false),
            query: cx.signal(TextInputState::new("")),
        }
    }

    pub fn sort(self, app: App, cx: &mut Context<'_>, sort: FileSort) -> anyhow::Result<()> {
        cx.set(self.sort, sort)?;
        self.refresh(app, cx, 0)
    }

    pub fn refresh_current(self, app: App, cx: &mut Context<'_>) -> anyhow::Result<()> {
        self.refresh(app, cx, *cx.read(self.page)?)
    }

    #[cfg(target_os = "android")]
    pub(crate) fn clear_search(self, app: App, cx: &mut Context<'_>) -> anyhow::Result<()> {
        cx.focus(app.focus)?;
        cx.update_in_place(self.query, |q| *q = TextInputState::new(""))?;
        self.refresh(app, cx, 0)
    }

    #[cfg(target_family = "wasm")]
    pub fn signed_out(self, cx: &solor::AsyncContext) -> anyhow::Result<()> {
        cx.set(self.page, 0)?;
        cx.set(self.total, 0)?;
        cx.update_in_place(self.query, |q| *q = TextInputState::new(""))?;
        cx.set(self.all, false)?;
        let n = cx.items(self.cards, |cards| cards.len())?;
        cx.splice(self.cards, 0..n, [])
    }

    pub fn switch_workspace(
        self,
        state: Signal<Studio>,
        cx: &solor::AsyncContext,
    ) -> anyhow::Result<()> {
        cx.set(self.page, 0)?;
        self.refresh_catalog(state, cx)
    }

    pub fn refresh_catalog(
        self,
        state: Signal<Studio>,
        cx: &solor::AsyncContext,
    ) -> anyhow::Result<()> {
        if cx.read(state, |s| s.active.is_some())? {
            return Ok(());
        }
        let query = cx.read(self.query, |q| q.text().to_owned())?;
        let all = cx.read(self.all, |v| *v)?;
        let sort = cx.read(self.sort, |v| *v)?;
        let page = cx.read(self.page, |v| *v)?;
        let result = cx.read(state, |s| {
            s.library.files(s.source_id(), &query, all, sort, page)
        })?;
        cx.set(self.total, result.total)?;
        cx.set(self.page, result.page)?;
        let n = cx.items(self.cards, |cards| cards.len())?;
        cx.splice(self.cards, 0..n, result.files)
    }

    fn refresh(self, app: App, cx: &mut Context<'_>, page: usize) -> anyhow::Result<()> {
        let studio = cx.read(app.state)?;
        let files = studio.library.files(
            studio.source_id(),
            cx.read(self.query)?.text(),
            *cx.read(self.all)?,
            *cx.read(self.sort)?,
            page,
        );
        cx.set(self.total, files.total)?;
        cx.set(self.page, files.page)?;
        let len = files.files.len();
        for (i, file) in files.files.into_iter().enumerate() {
            let existing = self.cards.items(cx)?.iter().position(|&key| {
                cx.read(key).is_ok_and(|f| {
                    f.path == file.path
                        && f.modified == file.modified
                        && f.preview == file.preview
                        && f.title == file.title
                })
            });
            match existing {
                Some(j) if i != j => self.cards.move_item(j, i, cx)?,
                None => {
                    self.cards.insert(i, file, cx)?;
                }
                _ => {}
            }
        }
        self.cards.splice(len..self.cards.items(cx)?.len(), [], cx)
    }
}

fn card(
    app: App,
    cx: &mut Context<'_>,
    key: Signal<Recent>,
    width: Signal<f32>,
    all: bool,
) -> impl solor::IntoElement + use<> {
    let c = app.colors;
    let hover = cx.signal(false);
    let art = artwork(app, key, width, cx);
    let file = cx.read(key).expect("mounted file");
    let title = file.title.clone();
    let modified = file.modified;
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
        }))
        .child(art)
        .child(
            row()
                .p(px(16.))
                .gap(px(12.))
                .child(
                    center()
                        .size(px(34.))
                        .rounded(px(9.))
                        .bg(alpha(c.accent, 15))
                        .text_color(c.accent)
                        .child(icon("pen-tool", 16.)),
                )
                .child(
                    div()
                        .items_stretch()
                        .flex_1()
                        .min_w(px(0.))
                        .gap(px(4.))
                        .child(text(title).font_weight(500).text_size(px(13.)).truncate())
                        .child(
                            text(elapsed(modified))
                                .text_size(px(11.))
                                .text_color(c.muted),
                        ),
                ),
        )
        .on_click(move |cx| app.open_recent(cx.read(key)?.clone(), cx));
    records::menu(
        app,
        target,
        file.path.clone(),
        if all {
            records::Source::All
        } else {
            records::Source::Recent
        },
    )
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
    let (scroll, metrics) = ScrollHandle::with_metrics_signal(cx);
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
        page,
        total,
        query,
        all,
        sort,
    } = app.home;
    app.home.refresh_current(app, cx).expect("recent files");
    let tab = |show_all: bool, label| {
        row()
            .gap(px(8.))
            .h(px(46.))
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
                cx.set(all, show_all)?;
                app.home.refresh(app, cx, 0)
            })
    };
    let search = crate::ui::search_input(app, query, t("home-search"), move |cx| {
        app.home.refresh(app, cx, 0)
    })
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
        .flex_shrink(0.)
        .items_stretch()
        .pt(px(44.))
        .pb(px(48.))
        .gap(px(32.))
        .child(
            row()
                .h(px(45.))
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
                                                icon(if team { "users" } else { "house" }, 16.)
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
                                    .child(icon("chevron-down", 13.).text_color(c.muted)),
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
                        .child(menu_button(
                            app,
                            Menu::Sort,
                            row()
                                .display(all.map(|v| crate::ui::show(*v)))
                                .gap(px(4.))
                                .child(text(sort.map(|sort| {
                                    use rovar_core::session::FileSort::*;
                                    SharedString::from(t(match sort {
                                        CreatedNewest => "sort-created-newest",
                                        CreatedOldest => "sort-created-oldest",
                                        ModifiedNewest => "sort-modified-newest",
                                        ModifiedOldest => "sort-modified-oldest",
                                    }))
                                })))
                                .child(icon("chevron-down", 12.)),
                        ))
                        .child(search),
                )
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
                                .child(icon("files", 20.)),
                        )
                        .child(
                            text(query.map(|q| {
                                SharedString::from(t(if q.text().is_empty() {
                                    "home-empty"
                                } else {
                                    "home-no-results"
                                }))
                            }))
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
    cx.subscribe(page, move |_| {
        scroll.scroll_to_percent(0.).expect("top of file list");
    })
    .expect("home page scroll");
    div()
        .flex_1()
        .min_h(px(0.))
        .items_stretch()
        .child(files)
        .child(pagination(app, cx, width))
}

fn refresh_button(app: App, cx: &mut Context<'_>) -> Div {
    let c = app.colors;
    let active = cx
        .derived(move |r| {
            r.read(app.server_rows.epoch)?;
            let s = r.read(app.state)?;
            Ok(s.source_id()
                .map(|id| s.library.servers.read().connection_busy(id)))
        })
        .expect("remote workspace activity");
    let button = ui::button(cx, c, "refresh-cw", 16.)
        .size(px(36.))
        .rounded(px(9.))
        .border(px(1.))
        .border_color(c.border)
        .text_color(active.map(move |busy| {
            if *busy == Some(true) {
                c.accent
            } else {
                c.muted
            }
        }))
        .on_click(move |cx| {
            let studio = cx.read(app.state)?;
            if let Some(id) = studio.source_id() {
                studio.library.servers.refresh(id.to_owned());
            }
            Ok(())
        });
    div()
        .ml(px(8.))
        .display(active.map(|remote| show(remote.is_some())))
        .child(ui::hint(t("server-refresh"), button))
}
