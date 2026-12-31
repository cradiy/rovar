use super::{Section, cards, frames, refresh_button, state::search_text};
use crate::{
    app::App,
    ui::{self, Menu, alpha, center, icon, menu_button, row, show},
};
use rovar_i18n::{message, t};
use solor::{Context, Div, SharedString, Signal, Styled, component, div, px, text};
use solor_widgets::{Pagination, PaginationItemKind};

pub(super) const PHONE_RAIL: f32 = 124.;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Layout {
    Bar,
    Tablet,
    Compact,
    WidePhone,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct CardSize {
    pub width: f32,
    pub height: f32,
}

impl Layout {
    fn at(width: f32, height: f32, phone: bool) -> Self {
        if phone && width >= 480. && width > height {
            Self::WidePhone
        } else if phone || width < 600. {
            Self::Compact
        } else if width < 880. {
            Self::Tablet
        } else {
            Self::Bar
        }
    }

    pub(super) fn compact(self) -> bool {
        self != Self::Bar
    }

    fn width(self, window: f32) -> f32 {
        let padding = match self {
            Self::WidePhone => PHONE_RAIL + 32.,
            Self::Compact | Self::Tablet => 32.,
            Self::Bar if window < 960. => 48.,
            _ => 104.,
        };
        (window - padding).clamp(1., 1240.)
    }

    fn gap(self) -> f32 {
        match self {
            Self::WidePhone => 6.,
            Self::Compact => 8.,
            Self::Tablet => 12.,
            Self::Bar => 20.,
        }
    }

    pub(super) fn inline(self, section: Section) -> bool {
        section == Section::Frames
            || self == Self::WidePhone
            || (self == Self::Compact && section == Section::Recent)
    }

    fn card_size(self, available: f32, height: f32, section: Section, phone: bool) -> CardSize {
        let columns = match section {
            _ if self == Self::WidePhone && available < 470. => 1,
            _ if self == Self::WidePhone => 2,
            Section::Recent if self == Self::Compact => 1,
            Section::Frames if self.compact() => 1,
            Section::Frames => 2,
            _ if self == Self::Tablet => 2,
            _ if available >= 820. => 3,
            _ if available < 274. => 1,
            _ => 2,
        };
        let width = ((available + self.gap()) / columns as f32 - self.gap())
            .floor()
            .max(1.);
        // Keep the last page aligned with full pages. The header, app tabs,
        // system bars and pagination have already been excluded from height.
        let rows = section.page_size(phone).div_ceil(columns) as f32;
        let budget = ((height - (rows + 1.) * self.gap()) / rows).floor();
        let (min, max) = if self.inline(section) {
            if matches!(self, Self::Bar | Self::Tablet) {
                (76., 102.)
            } else {
                (60., 80.)
            }
        } else if self == Self::Tablet {
            (184., 73. + (width - 12.) * 0.5625)
        } else if self.compact() {
            (128., 73. + (width - 12.) * 0.5625)
        } else {
            (204., 91. + (width - 18.) * 0.5625)
        };
        let height = if height > 0. {
            budget.max(min).min(max)
        } else {
            max
        };
        CardSize { width, height }
    }
}

pub(super) fn layout(app: App, cx: &mut Context<'_>) -> Signal<Layout> {
    cx.derived(move |r| {
        let width = *r.read(app.panels.viewport_width)?;
        let height = if app.home.is_phone() {
            *r.read(app.panels.viewport_height)?
        } else {
            0.
        };
        Ok(Layout::at(width, height, app.home.is_phone()))
    })
    .expect("library layout")
}

pub fn view(app: App, cx: &mut Context<'_>) -> Div {
    let files = app.home;
    files.refresh_current(app, cx).expect("workspace files");
    #[cfg(target_os = "android")]
    files.observe_search(cx, app.state).expect("library search");
    let layout = layout(app, cx);
    div()
        .flex_1()
        .items_stretch()
        .min_h(px(0.))
        .child_match(layout, move |&mode| {
            Some(component(move |cx| content(app, cx, mode)))
        })
        .child_match(files.probe, move |job| {
            job.clone()
                .map(|job| component(move |cx| frames::probe(app, cx, job)))
        })
}

fn content(app: App, cx: &mut Context<'_>, mode: Layout) -> Div {
    let c = app.colors;
    let files = app.home;
    let width = app
        .panels
        .viewport_width
        .derived(cx, move |w| mode.width(*w))
        .expect("file area width");
    let compact = mode.compact();
    let height = files.list_height;
    #[cfg(any(target_os = "android", target_family = "wasm"))]
    let portrait = files.is_phone() && mode == Layout::Compact;
    #[cfg(any(target_os = "android", target_family = "wasm"))]
    let height = if portrait {
        cx.derived(move |r| {
            Ok(*r.read(height)? - super::phone::heading_height(*r.read(files.section)?))
        })
        .expect("phone file area height")
    } else {
        height
    };
    let size = cx
        .derived(move |r| {
            Ok(mode.card_size(
                *r.read(width)?,
                *r.read(height)?,
                *r.read(files.section)?,
                files.is_phone(),
            ))
        })
        .expect("file card size");
    let scroll = files.scroll(cx);
    let header = center().flex_shrink(0.);
    #[cfg(target_os = "android")]
    let (header, keyboard) = {
        let focused = cx.signal(false);
        let insets = solor_widgets::resolve_window_insets(cx, None);
        let below = px(if portrait {
            super::phone::BOTTOM_BAR_HEIGHT
        } else {
            0.
        });
        // Only the search field needs the results and pager above the IME.
        // Dialogs position themselves and leave the underlying library alone.
        let overlap = cx
            .derived(move |r| {
                if !*r.read(focused)? {
                    return Ok(px(0.));
                }
                Ok(crate::app::insets::keyboard_overlap(r.read(insets)?).saturating_sub(below))
            })
            .expect("search keyboard overlap");
        (
            header.on_focus_within(move |active, cx| cx.set(focused, active)),
            overlap,
        )
    };
    let list = div()
        .flex_1()
        .min_h(px(0.))
        .overflow_y_scroll()
        .track_scroll(&scroll)
        .items_center();
    #[cfg(any(target_os = "android", target_family = "wasm"))]
    let list = list.when(portrait, |list| {
        list.child_match(files.section, move |&section| {
            (section != Section::Frames).then(|| {
                component(move |cx| {
                    super::phone::list_heading(app, cx, section).w(width.map(|w| px(*w)))
                })
            })
        })
    });
    let list = list.child(
        div()
            .w(width.map(|w| px(*w)))
            .flex_shrink(0.)
            .items_stretch()
            .py(px(mode.gap()))
            .child(empty(app, cx, height))
            .child_match(files.section, move |&section| {
                Some(
                    div()
                        .flex_row()
                        .flex_wrap()
                        .gap(px(mode.gap()))
                        .items_stretch()
                        .keyed_children(files.cards, move |key| {
                            component(move |cx| cards::view(app, cx, key, size, mode, section))
                        }),
                )
            }),
    );
    // Extend scroll travel instead of resizing the viewport used to size cards.
    #[cfg(target_os = "android")]
    let list = list.child(div().h(keyboard).flex_shrink(0.));
    let body = div()
        .flex_1()
        .min_w(px(0.))
        .min_h(px(0.))
        .items_stretch()
        .child(
            header.child(
                div()
                    .w(width.map(|w| px(*w)))
                    .items_stretch()
                    .py(px(match mode {
                        Layout::Bar => 23.,
                        Layout::Compact => 8.,
                        Layout::Tablet => 12.,
                        Layout::WidePhone => 5.,
                    }))
                    .border_b(px(if files.is_phone() { 0. } else { 1. }))
                    .border_color(c.border)
                    .child_match(files.section, move |&section| {
                        Some(component(move |cx| {
                            #[cfg(any(target_os = "android", target_family = "wasm"))]
                            if files.is_phone() {
                                return super::phone::header(
                                    app,
                                    cx,
                                    section,
                                    mode == Layout::WidePhone,
                                );
                            }
                            toolbar(app, cx, mode, section)
                        }))
                    }),
            ),
        )
        .child(list)
        .when(mode != Layout::WidePhone, |body| {
            let pager = pagination(app, cx, width, compact);
            #[cfg(target_os = "android")]
            let pager = pager.relative().bottom(keyboard).bg(c.panel);
            body.child(pager)
        });
    let root = div().flex_1().min_h(px(0.)).items_stretch();
    #[cfg(any(target_os = "android", target_family = "wasm"))]
    if files.is_phone() {
        return super::phone::navigation(app, cx, body, mode == Layout::WidePhone);
    }
    root.child(navigation(app, cx, mode)).child(body)
}

fn navigation(app: App, cx: &mut Context<'_>, mode: Layout) -> Div {
    let c = app.colors;
    let compact = mode.compact();
    // A hidden trigger would still register a second application menu overlay.
    let library_menu = move |&tabs_visible: &bool| {
        (!tabs_visible).then(|| menu_button(app, Menu::Application, brand(compact)))
    };
    let mut tabs = row().gap(px(if compact { 4. } else { 10. }));
    for (section, glyph, label) in [
        (Section::Recent, "clock", "home-recent"),
        (Section::ROOT, "folder", "my-files"),
        (Section::Frames, "play", "home-from-frames"),
    ] {
        let hover = cx.signal(false);
        let selected = app
            .home
            .section
            .derived(cx, move |active| {
                *active == section || (section == Section::ROOT && active.folder().is_some())
            })
            .expect("workspace tab");
        let bg = cx
            .derived(move |r| {
                Ok(if *r.read(selected)? {
                    c.selected
                } else if *r.read(hover)? {
                    c.hover
                } else {
                    alpha(c.panel, 0)
                })
            })
            .expect("workspace tab color");
        let tab = row()
            .h(px(if compact { 39. } else { 43. }))
            .rounded(px(9.))
            .px(px(if compact { 4. } else { 14. }))
            .gap(px(if compact { 5. } else { 9. }))
            .justify_center()
            .when(compact, |d| d.flex_1().min_w(px(0.)))
            .cursor_pointer()
            .bg(bg)
            .text_color(selected.map(move |on| if *on { c.accent } else { c.text }))
            .on_hover(move |over, cx| cx.set(hover, over))
            .on_click(move |cx| app.home.navigate(app, cx, section))
            .child(icon(glyph, if compact { 14. } else { 17. }))
            .child(
                text(t(if compact && section == Section::Frames {
                    "home-frames-short"
                } else {
                    label
                }))
                .font_weight(550)
                .text_size(px(if compact { 12. } else { 14. }))
                .truncate(),
            );
        tabs = tabs.child(tab);
    }
    let source = source(app, cx);
    match mode {
        Layout::Bar | Layout::Tablet => row()
            .flex_shrink(0.)
            .h(px(if compact { 60. } else { 68. }))
            .px(px(if compact { 16. } else { 28. }))
            .gap(px(12.))
            .justify_between()
            .bg(c.panel)
            .border_b(px(1.))
            .border_color(c.border)
            .child_match(app.show_tab_bar, library_menu)
            .child(tabs.when(compact, |r| r.flex_1().min_w(px(0.))))
            .child(source),
        Layout::Compact | Layout::WidePhone => div()
            .items_stretch()
            .flex_shrink(0.)
            .px(px(16.))
            .py(px(9.))
            .gap(px(10.))
            .child(
                row()
                    .justify_between()
                    .child_match(app.show_tab_bar, library_menu)
                    .child(source),
            )
            .child(tabs),
    }
}

pub(super) fn brand(compact: bool) -> Div {
    let size = px(if compact { 23. } else { 29. });
    row()
        .gap(px(10.))
        .flex_shrink(0.)
        .child(solor::svg("rovar-mark").w(size).h(size).preserve_colors())
        .child(
            text("Rovar")
                .text_size(px(if compact { 17. } else { 21. }))
                .font_weight(650),
        )
}

pub(super) fn source(app: App, cx: &mut Context<'_>) -> Div {
    let c = app.colors;
    if crate::LOCAL_WEB {
        return row()
            .gap(px(8.))
            .child(icon("cloud", 16.))
            .child(text(t("home-web")));
    }
    let hovered = cx.signal(false);
    let button = menu_button(
        app,
        Menu::Source,
        row()
            .min_w(px(0.))
            .max_w(px(150.))
            .px(px(10.))
            .h(px(39.))
            .gap(px(8.))
            .rounded(px(9.))
            .on_hover(move |v, cx| cx.set(hovered, v))
            .bg(hovered.map(move |v| if *v { c.hover } else { c.panel }))
            .child_match(
                app.state.map(|s| s.source.as_ref().is_some_and(|w| w.team)),
                move |&team| {
                    Some(icon(if team { "users" } else { "monitor" }, 16.).text_color(c.muted))
                },
            )
            .child(
                text(app.state.map(|s| SharedString::from(s.source_label())))
                    .text_size(px(13.))
                    .truncate(),
            )
            .child(icon("chevron-down", 12.).text_color(c.muted)),
    );
    row()
        .min_w(px(0.))
        .child(button)
        .child(refresh_button(app, cx))
}

pub(super) fn action(
    app: App,
    cx: &mut Context<'_>,
    glyph: &'static str,
    label: &'static str,
    small: bool,
    primary: bool,
) -> Div {
    let c = app.colors;
    let hover = cx.signal(false);
    center()
        .h(px(44.))
        .label(t(label))
        .flex_shrink(0.)
        .gap(px(7.))
        .px(px(14.))
        .when(small, |b| b.w(px(44.)).px(px(0.)))
        .rounded(px(9.))
        .cursor_pointer()
        .on_hover(move |v, cx| cx.set(hover, v))
        .bg(hover.map(move |h| match (primary, *h) {
            (true, true) => alpha(c.accent, 218),
            (true, false) => c.accent,
            (false, true) => c.selected,
            (false, false) => c.input,
        }))
        .text_color(if primary { c.on_accent } else { c.accent })
        .child(icon(glyph, 17.))
        .when(!small, |b| {
            b.child(text(t(label)).text_size(px(13.)).font_weight(550))
        })
}

fn toolbar(app: App, cx: &mut Context<'_>, mode: Layout, section: Section) -> Div {
    let compact = mode.compact();
    let files = app.home;
    let inside = section.folder().is_some();
    let title = if inside {
        breadcrumbs(app, cx, compact)
    } else {
        let label = match section {
            Section::Recent => "home-recent",
            Section::Frames => "home-from-frames",
            Section::Files(_) => "my-files",
        };
        row().gap(px(10.)).flex_1().min_w(px(0.)).child(
            text(t(label))
                .font_weight(700)
                .text_size(px(if compact { 19. } else { 26. }))
                .truncate(),
        )
    };
    let search = search(app, cx);
    let mut actions = row()
        .gap(px(if compact { 6. } else { 10. }))
        .flex_shrink(0.);
    if matches!(section, Section::Files(_)) {
        actions = actions
            .child(ui::hint(
                t("folder-new"),
                action(
                    app,
                    cx,
                    "folder-plus",
                    "folder-new",
                    compact || inside,
                    false,
                )
                .on_click(move |cx| files.prompts.create(app, cx)),
            ))
            .child(super::sort::button(app, cx));
    }
    if section != Section::Frames {
        let small = compact || section != Section::Recent;
        actions = actions.child(ui::hint(
            t("open-document"),
            action(app, cx, "folder-open", "open-document", small, false)
                .on_click(move |cx| app.choose_file(cx)),
        ));
        if !app.home.is_phone() {
            actions = actions.child(ui::hint(
                t("new-document"),
                action(app, cx, "plus", "new-document", small, true)
                    .on_click(move |cx| app.new_tab(cx)),
            ));
        }
    }
    if compact {
        div()
            .items_stretch()
            .gap(px(10.))
            .child(row().gap(px(6.)).child(title).child(actions))
            .child(search)
    } else {
        row()
            .gap(px(14.))
            .child(title)
            .child(actions)
            .child(search.w(px(254.)))
    }
}

pub(super) fn search(app: App, cx: &mut Context<'_>) -> Div {
    let c = app.colors;
    let files = app.home;
    let focus = *cx.read(files.searching).expect("search opened")
        && search_text(cx.read(files.query).expect("query")).is_empty();
    ui::search_input(
        app,
        ui::text_input(app, files.query)
            .auto_focus(focus)
            .placeholder(t("home-search-library"))
            .on_change(move |_, cx| files.refresh(app, cx, 0)),
    )
    .h(px(44.))
    .min_w(px(0.))
    .bg(c.panel)
    .border(px(1.))
    .border_color(c.border)
    .when(files.is_phone(), |input| {
        input.rounded(px(22.)).border(px(0.)).bg(c.input)
    })
    .child(
        ui::button(cx, c, "x", 14.)
            .size(px(if files.is_phone() { 44. } else { 36. }))
            .label(t("home-clear-search"))
            .display(files.query.map(|q| show(!search_text(q).is_empty())))
            .on_click(move |cx| app.home.back(app, cx).map(|_| ())),
    )
}

pub(super) fn breadcrumbs(app: App, cx: &mut Context<'_>, compact: bool) -> Div {
    let c = app.colors;
    let home = app.home;
    let trail = home.trail;
    let current = home.section;
    row()
        .flex_1()
        .min_w(px(0.))
        .gap(px(6.))
        .child(
            ui::button(cx, c, "arrow-left", 17.)
                .size(px(if home.is_phone() { 44. } else { 32. }))
                .label(t("folder-up"))
                .on_click(move |cx| home.back(app, cx).map(|_| ())),
        )
        .when(!compact, |d| {
            d.child(
                row()
                    .cursor_pointer()
                    .gap(px(6.))
                    .text_color(c.muted)
                    .child(icon("folder", 16.))
                    .child(text(t(home.root_label())).text_size(px(14.)))
                    .on_click(move |cx| home.navigate(app, cx, Section::ROOT)),
            )
        })
        .child(
            row()
                .flex_1()
                .min_w(px(0.))
                .gap(px(6.))
                .keyed_children(trail, move |key| {
                    component(move |cx| {
                        let crumb = cx.read(key).expect("folder path").clone();
                        let last = cx.read(current).expect("folder").folder() == Some(crumb.id);
                        let path = trail.items(cx).expect("folder path");
                        let shown = last || (!compact && path.iter().rev().nth(1) == Some(&key));
                        row()
                            .display(show(shown))
                            .min_w(px(0.))
                            .gap(px(6.))
                            .when(!compact, |d| {
                                d.child(icon("chevron-right", 14.).text_color(c.muted))
                            })
                            .child(
                                text(crumb.name)
                                    .truncate()
                                    .font_weight(if last { 650 } else { 500 })
                                    .text_color(if last { c.text } else { c.muted })
                                    .text_size(px(if compact {
                                        17.
                                    } else if last {
                                        21.
                                    } else {
                                        14.
                                    })),
                            )
                            .when(!last, |d| {
                                d.cursor_pointer().on_click(move |cx| {
                                    home.navigate(app, cx, Section::Files(Some(crumb.id)))
                                })
                            })
                    })
                }),
        )
}

fn empty(app: App, cx: &mut Context<'_>, height: Signal<f32>) -> Div {
    let c = app.colors;
    let files = app.home;
    let label = cx
        .derived(move |r| {
            let key = if r.read(files.probe)?.is_some() {
                "home-indexing"
            } else if !search_text(r.read(files.query)?).is_empty() {
                "home-no-results"
            } else {
                match *r.read(files.section)? {
                    Section::Files(Some(_)) => "folder-empty",
                    Section::Frames => "home-no-frames",
                    _ if files.is_phone() => "home-empty-read",
                    _ => "home-empty",
                }
            };
            Ok(SharedString::from(t(key)))
        })
        .expect("empty library");
    let can_add = cx
        .derived(move |r| {
            Ok(r.read(files.section)?.folder().is_some()
                && search_text(r.read(files.query)?).is_empty())
        })
        .expect("empty folder");
    let empty = div()
        .display(files.total.map(|n| show(*n == 0)))
        .h(px(280.))
        .items_center()
        .justify_center()
        .gap(px(17.))
        .child(
            center()
                .size(px(60.))
                .rounded(px(17.))
                .bg(alpha(c.accent, 26))
                .child(icon("folder-open", 27.).text_color(c.accent)),
        )
        .child(text(label).text_size(px(15.)).font_weight(550))
        .child(
            text(t("folder-empty-hint"))
                .text_color(c.muted)
                .display(can_add.map(|v| show(*v))),
        )
        .child(
            action(app, cx, "folder-plus", "folder-bring", false, true)
                .when(files.is_phone(), |d| d.rounded(px(22.)))
                .display(can_add.map(|v| show(*v)))
                .on_click(move |cx| {
                    if let Some(id) = cx.read(files.section)?.folder() {
                        files.prompts.choose(app, cx, id)?;
                    }
                    Ok(())
                }),
        );
    if !files.is_phone() {
        return empty;
    }
    let can_open = cx
        .derived(move |r| {
            Ok(
                matches!(*r.read(files.section)?, Section::ROOT | Section::Frames)
                    && r.read(files.probe)?.is_none()
                    && search_text(r.read(files.query)?).is_empty(),
            )
        })
        .expect("empty phone workspace");
    empty
        .h(height.map(|h| px((h - 16.).clamp(190., 460.))))
        .child(
            action(app, cx, "folder-open", "phone-open", false, true)
                .display(can_open.map(|v| show(*v)))
                .rounded(px(22.))
                .on_click(move |cx| app.choose_file(cx)),
        )
}

fn pagination(app: App, cx: &mut Context<'_>, width: Signal<f32>, compact: bool) -> Div {
    let c = app.colors;
    let files = app.home;
    #[cfg(any(target_os = "android", target_family = "wasm"))]
    if files.is_phone() {
        return super::phone::pagination(app, cx, Some(width));
    }
    let size = files.section.map(|s| s.page_size(false));
    let range = cx
        .derived(move |r| {
            let page = *r.read(files.page)?;
            let total = *r.read(files.total)?;
            let size = r.read(files.section)?.page_size(false);
            Ok(SharedString::from(message(
                "home-page-range",
                &[
                    ("start", (page * size + 1).min(total).to_string()),
                    ("end", ((page + 1) * size).min(total).to_string()),
                    ("total", total.to_string()),
                ],
            )))
        })
        .expect("file range");
    let visible = cx
        .derived(move |r| Ok(*r.read(files.total)? > r.read(files.section)?.page_size(false)))
        .expect("file pagination");
    let pages = Pagination::from_items(files.total)
        .page_size(size)
        .page(files.page.map(|p| p + 1))
        .simple(compact)
        .on_page_change(move |p, cx| files.refresh(app, cx, p - 1))
        .style_with(|s| {
            s.gap = px(5.);
            s.icon_size = px(16.);
        })
        .item_style_with(move |s, kind, state| {
            let current = kind == PaginationItemKind::ActivePage;
            s.min_width = px(44.);
            s.height = px(44.);
            s.radius = px(7.);
            s.border_width = px(0.);
            s.bg = if current {
                alpha(c.accent, 34)
            } else if state.hovered && !state.disabled {
                c.hover
            } else {
                solor::rgba(0)
            }
            .into();
            s.fg = if current { c.accent } else { c.muted };
        });
    center()
        .display(visible.map(|v| show(*v)))
        .flex_shrink(0.)
        .border_t(px(1.))
        .border_color(c.border)
        .child(
            row()
                .w(width.map(|w| px(*w)))
                .py(px(10.))
                .gap(px(6.))
                .when(compact, |d| d.justify_center())
                .when(!compact, |d| {
                    d.justify_between()
                        .child(text(range).text_size(px(13.)).text_color(c.muted))
                })
                .child(pages),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phone_rotation_keeps_recent_projects_and_files_in_reach() {
        assert_eq!(Section::Recent.page_size(true) % 2, 0);
        assert_eq!(Section::Frames.page_size(true) % 2, 0);
        for (width, recent, files) in [
            (320., 1, 2),
            (412., 1, 2),
            (534., 1, 1),
            (640., 2, 2),
            (864., 2, 2),
            (960., 2, 2),
        ] {
            let layout = Layout::at(width, if width < 480. { 640. } else { 280. }, true);
            let available = layout.width(width);
            for (section, columns) in [
                (Section::Recent, recent),
                (Section::ROOT, files),
                (Section::Frames, recent),
            ] {
                let card = layout.card_size(available, 600., section, true).width;
                let used = columns as f32 * (card + layout.gap()) - layout.gap();
                assert!(used <= available && available - used < columns as f32);
            }
        }
        assert_eq!(Layout::at(534., 280., true), Layout::WidePhone);
        assert_eq!(Layout::at(534., 790., true), Layout::Compact);
        assert_eq!(Layout::at(534., 280., false), Layout::Compact);
        assert_eq!(Layout::at(800., 600., false), Layout::Tablet);
        assert_eq!(Layout::at(1280., 720., false), Layout::Bar);
    }

    #[test]
    fn cards_fit_the_list_above_the_pager_without_shrinking_touch_targets() {
        for (width, height, phone, section, rows) in [
            (320., 416., true, Section::Recent, 6.),
            (320., 416., true, Section::ROOT, 3.),
            (670., 204., true, Section::Recent, 3.),
            (670., 204., true, Section::Frames, 3.),
            (864., 232., true, Section::Recent, 3.),
            (800., 940., false, Section::Recent, 3.),
            (800., 940., false, Section::Frames, 8.),
            (1280., 482., false, Section::ROOT, 2.),
            (1280., 482., false, Section::Frames, 4.),
        ] {
            let layout = Layout::at(width, height, phone);
            let size = layout.card_size(layout.width(width), height, section, phone);
            assert!(size.height >= 60.);
            assert!(rows * size.height + (rows + 1.) * layout.gap() <= height);
        }
        assert!(
            Layout::WidePhone
                .card_size(640., 90., Section::Recent, true)
                .height
                >= 60.
        );
    }
}
