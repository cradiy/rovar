mod reader;
pub(crate) use reader::view;

use super::{
    Section,
    reading::visible,
    state::search_text,
    workspace::{action, brand, search, source},
};
use crate::{
    app::App,
    ui::{Menu, alpha, button, center, icon, menu_button, row},
};
use anyhow::Result;
use rovar_i18n::t;
use solor::{Context, Div, Signal, Styled, component, div, px, text};
use solor_widgets::BottomSheet;

#[cfg(target_os = "android")]
pub(super) fn is_phone() -> bool {
    // Use the device's smallest width so rotation doesn't unlock the editor.
    solor_platform::android::with_activity(|env, activity| {
        let resources = env
            .call_method(
                activity,
                "getResources",
                "()Landroid/content/res/Resources;",
                &[],
            )?
            .l()?;
        let config = env
            .call_method(
                &resources,
                "getConfiguration",
                "()Landroid/content/res/Configuration;",
                &[],
            )?
            .l()?;
        Ok(env.get_field(&config, "smallestScreenWidthDp", "I")?.i()? < 600)
    })
    .unwrap_or_else(|error| {
        log::warn!("Could not determine Android display width: {error:#}");
        true
    })
}

pub(crate) fn sheet(app: App, open: Signal<bool>) -> BottomSheet {
    let c = app.colors;
    BottomSheet::new(open)
        .show_close_button(false)
        .show_drag_handle(true)
        .style_with(move |style| {
            style.padding = px(17.);
            style.top_radius = px(20.);
            style.handle_bg = c.muted;
            style.fg = c.text;
            style.bg = c.panel;
            style.backdrop_bg = c.overlay;
            style.border_color = c.border;
        })
        .style_with_cx(move |style, r| {
            if *r.read(app.panels.viewport_height)? < 480. {
                style.padding = px(10.);
                style.gap = px(4.);
            }
            Ok(())
        })
        .on_close(move |cx| cx.focus(app.focus))
}

// Landscape IMEs can leave as little as one row above the keyboard. Change
// the flex direction in place so rotation preserves focus and composition.
pub(crate) fn name_form(app: App, title: String, field: Div, actions: Div) -> Div {
    use solor::style::FlexDirection;

    let width = app.panels.viewport_width;
    const INLINE: f32 = 520.;
    div()
        .items_stretch()
        .gap(px(12.))
        .child(
            text(title)
                .text_size(px(16.))
                .font_weight(650)
                .truncate()
                .display(width.map(|w| crate::ui::show(*w < INLINE))),
        )
        .child(
            div()
                .items_stretch()
                .flex_direction(width.map(|w| {
                    if *w >= INLINE {
                        FlexDirection::Row
                    } else {
                        FlexDirection::Column
                    }
                }))
                .gap(px(10.))
                .child(
                    field
                        .h(px(44.))
                        .flex_grow(width.map(|w| if *w >= INLINE { 1. } else { 0. })),
                )
                .child(actions),
        )
}

pub(super) fn header(app: App, cx: &mut Context<'_>, section: Section, wide: bool) -> Div {
    let files = app.home;
    let c = app.colors;
    let header = div().items_stretch().gap(px(12.));
    let open = action(app, cx, "folder-open", "open-document", true, false)
        .on_click(move |cx| app.choose_file(cx));
    if section == Section::Recent {
        let my_files = action(app, cx, "folder", "my-files", wide, false)
            .on_click(move |cx| files.navigate(app, cx, Section::ROOT));
        let frames = action(app, cx, "play", "home-from-frames", true, false)
            .on_click(move |cx| files.navigate(app, cx, Section::Frames));
        if wide {
            return row()
                .gap(px(6.))
                .child(menu_button(
                    app,
                    Menu::Application,
                    center()
                        .size(px(44.))
                        .child(solor::svg("rovar-mark").size(px(25.)).preserve_colors()),
                ))
                .child(source(app, cx))
                .child(search(app, cx).flex_1())
                .child(my_files)
                .child(frames)
                .child(open)
                .child(pagination(app, cx, None));
        }
        let count = files
            .total
            .map(|n| solor::SharedString::from(n.to_string()));
        return header
            .child(
                row()
                    .justify_between()
                    .child(menu_button(app, Menu::Application, brand(true)))
                    .child(source(app, cx)),
            )
            .child(
                row()
                    .gap(px(9.))
                    .child(search(app, cx).flex_1())
                    .child(my_files),
            )
            .child(
                row()
                    .gap(px(8.))
                    .child(
                        text(t("home-recent"))
                            .font_weight(650)
                            .text_size(px(17.))
                            .min_w(px(0.))
                            .truncate(),
                    )
                    .child(
                        center()
                            .flex_shrink(0.)
                            .rounded(px(6.))
                            .h(px(22.))
                            .px(px(7.))
                            .bg(c.input)
                            .child(text(count).text_size(px(12.)).text_color(c.muted)),
                    )
                    .child(div().flex_1())
                    .child(frames)
                    .child(open),
            );
    }
    let folder = section.folder();
    let trail = files.trail.items(cx).expect("folder path");
    let parent = trail
        .iter()
        .rev()
        .nth(1)
        .map(|&key| cx.read(key).expect("parent folder").clone());
    let deeper = trail.len() > 2;
    let name = trail
        .last()
        .map(|&key| cx.read(key).expect("current folder").name.clone())
        .unwrap_or_else(|| {
            t(if section == Section::Frames {
                "home-from-frames"
            } else {
                "my-files"
            })
            .to_owned()
        });
    let back = button(cx, c, "arrow-left", 19.)
        .size(px(44.))
        .label(t("folder-up"))
        .on_click(move |cx| files.back(app, cx).map(|_| ()));
    let create = action(app, cx, "folder-plus", "folder-new", true, false)
        .on_click(move |cx| files.prompts.create(app, cx));
    let sort = menu_button(
        app,
        Menu::Sort,
        button(cx, c, "sliders-horizontal", 17.).size(px(44.)),
    );
    if wide {
        let heading = row()
            .gap(px(6.))
            .child(back)
            .child(
                text(name)
                    .text_size(px(17.))
                    .font_weight(650)
                    .truncate()
                    .min_w(px(0.))
                    .flex_1(),
            )
            .child(
                search(app, cx).w(app
                    .panels
                    .viewport_width
                    .map(|w| px((w - 484.).clamp(116., 180.)))),
            );
        return heading
            .when(section != Section::Frames, |d| {
                d.child(open).child(create).child(sort)
            })
            .child(pagination(app, cx, None));
    }
    // A landscape query stays visible after rotating back to portrait.
    let expanded = cx
        .derived(move |r| {
            Ok(*r.read(files.searching)? || !search_text(r.read(files.query)?).is_empty())
        })
        .expect("search visibility");
    let header = header
        .child(
            row()
                .gap(px(6.))
                .child(back)
                .child(
                    text(name.clone())
                        .flex_1()
                        .min_w(px(0.))
                        .text_size(px(19.))
                        .font_weight(650)
                        .truncate(),
                )
                .child(
                    text(t("home-read-only"))
                        .text_color(c.muted)
                        .text_size(px(12.)),
                )
                .when(section != Section::Frames, |r| r.child(open))
                .child(
                    button(cx, c, "search", 19.)
                        .size(px(44.))
                        .label(t("home-search-library"))
                        .on_click(move |cx| {
                            if *cx.read(expanded)? {
                                files.back(app, cx).map(|_| ())
                            } else {
                                cx.set(files.searching, true)
                            }
                        }),
                ),
        )
        .child_match(expanded, move |&active| {
            active.then(|| component(move |cx| search(app, cx)))
        });
    if section == Section::Frames {
        return header;
    }
    let recent = row()
        .justify_center()
        .flex_1()
        .h(px(44.))
        .gap(px(6.))
        .cursor_pointer()
        .text_color(c.muted)
        .child(icon("clock", 15.))
        .child(text(t("recent-files")).text_size(px(13.)))
        .on_click(move |cx| files.navigate(app, cx, Section::Recent));
    let path = row()
        .flex_1()
        .min_w(px(0.))
        .h(px(44.))
        .rounded(px(8.))
        .gap(px(7.))
        .text_color(c.accent)
        .when(folder.is_none(), |r| r.justify_center().bg(c.selected))
        .child(
            row()
                .h(px(44.))
                .min_w(px(0.))
                .gap(px(5.))
                .label(t("my-files"))
                .cursor_pointer()
                .when(parent.is_some(), |r| {
                    r.w(px(44.)).justify_center().child(icon("house", 17.))
                })
                .when(parent.is_none(), |r| {
                    r.child(icon("folder", 16.)).child(
                        text(t("my-files"))
                            .text_size(px(13.))
                            .font_weight(550)
                            .truncate(),
                    )
                })
                .on_click(move |cx| files.navigate(app, cx, Section::ROOT)),
        )
        .when_some(parent, |r, parent| {
            r.child(icon("chevron-right", 13.).text_color(c.muted))
                .child(
                    row()
                        .h(px(44.))
                        .min_w(px(0.))
                        .flex_1()
                        .cursor_pointer()
                        .label(parent.name.clone())
                        .when(deeper, |r| r.child(text("…").text_color(c.muted)))
                        .child(text(parent.name).text_size(px(13.)).truncate())
                        .on_click(move |cx| {
                            files.navigate(app, cx, Section::Files(Some(parent.id)))
                        }),
                )
        })
        .when(folder.is_some(), |r| {
            r.child(icon("chevron-right", 13.).text_color(c.muted))
                .child(
                    text(name)
                        .flex_1()
                        .min_w(px(0.))
                        .text_color(c.muted)
                        .text_size(px(13.))
                        .truncate(),
                )
        });
    header.child(
        row()
            .gap(px(7.))
            .when(folder.is_none(), |r| r.child(recent))
            .child(path)
            .child(create)
            .child(sort),
    )
}

// In landscape the same six items need the full height below the header.
// Moving pagination there preserves the page number when rotating the phone.
pub(super) fn pagination(app: App, cx: &mut Context<'_>, footer: Option<Signal<f32>>) -> Div {
    let inline = footer.is_none();
    let c = app.colors;
    let files = app.home;
    let open = cx.signal(false);
    let count = cx
        .derived(move |r| {
            let size = r.read(files.section)?.page_size(true);
            Ok(r.read(files.total)?.div_ceil(size))
        })
        .expect("phone file pages");
    let at_end = cx
        .derived(move |r| Ok(*r.read(files.page)? + 1 >= *r.read(count)?))
        .expect("last page");
    let position = cx
        .derived(move |r| {
            Ok(solor::SharedString::from(format!(
                "{}  /  {}",
                *r.read(files.page)? + 1,
                r.read(count)?
            )))
        })
        .expect("current page");
    let select = move |page, cx: &mut Context<'_>| {
        cx.set(open, false)?;
        files.refresh(app, cx, page)
    };
    let at_start = files.page.derived(cx, |p| *p == 0).expect("first page");
    let step = |next: bool| {
        let disabled = if next { at_end } else { at_start };
        let label = t(if next {
            "home-page-next"
        } else {
            "home-page-previous"
        });
        row()
            .label(label)
            .h(px(46.))
            .when(inline, |r| r.w(px(44.)).justify_center())
            .gap(px(6.))
            .cursor_pointer()
            .disabled(disabled)
            .text_color(disabled.map(move |off| if *off { alpha(c.muted, 105) } else { c.text }))
            .when(!next, |r| r.child(icon("chevron-left", 16.)))
            .when(!inline, |r| r.child(text(label).text_size(px(13.))))
            .when(next, |r| r.child(icon("chevron-right", 16.)))
            .on_click(move |cx| {
                let current = *cx.read(files.page)?;
                select(
                    if next {
                        current + 1
                    } else {
                        current.saturating_sub(1)
                    },
                    cx,
                )
            })
    };
    center()
        .display(count.map(|&n| crate::ui::show(n > 1)))
        .flex_shrink(0.)
        .child(
            row()
                .when_some(footer, |r, width| {
                    r.w(width.map(|w| px(*w)))
                        .border_t(px(1.))
                        .border_color(c.border)
                        .py(px(6.))
                })
                .justify_between()
                .child(step(false))
                .child(
                    center()
                        .h(px(41.))
                        .gap(px(if inline { 4. } else { 10. }))
                        .px(px(if inline { 8. } else { 15. }))
                        .label(t("home-page-jump"))
                        .rounded(px(10.))
                        .bg(c.input)
                        .cursor_pointer()
                        .child(text(position).font_weight(550).text_size(px(14.)))
                        .child(icon("chevron-down", 15.).text_color(c.muted))
                        .on_click(move |cx| cx.set(open, true)),
                )
                .child(step(true)),
        )
        .child(sheet(app, open).content(move |cx| {
            let len = *cx.read(count).expect("page count");
            let current = *cx.read(files.page).expect("current page");
            choices(
                app,
                cx,
                open,
                Choices {
                    heading: "home-page-jump",
                    current,
                    count: len,
                    columns: if inline { 8 } else { 5 },
                },
                move |i| rovar_i18n::message("page-default-name", &[("id", (i + 1).to_string())]),
                select,
            )
        }))
}

fn picker(
    app: App,
    open: Signal<bool>,
    board: Option<Signal<usize>>,
    select: impl Fn(usize, &mut Context<'_>) -> Result<()> + Copy + 'static,
) -> BottomSheet {
    sheet(app, open).content(move |cx| {
        let Some(e) = cx.read(app.state).expect("workspace").editor() else {
            return div();
        };
        let (heading, current, titles): (_, _, Vec<_>) = if let Some(board) = board {
            (
                "prototype-frame-target",
                *cx.read(board).expect("frame index"),
                visible(e).map(|b| b.name.clone()).collect(),
            )
        } else {
            (
                "pages",
                e.pages.index(&e.pages.active).unwrap_or(0),
                e.pages
                    .entries
                    .iter()
                    .map(|p| p.page.name.clone())
                    .collect(),
            )
        };
        choices(
            app,
            cx,
            open,
            Choices {
                heading,
                current,
                count: titles.len(),
                columns: 1,
            },
            move |i| titles[i].clone(),
            select,
        )
    })
}

struct Choices {
    heading: &'static str,
    current: usize,
    count: usize,
    columns: usize,
}

fn choices(
    app: App,
    cx: &mut Context<'_>,
    open: Signal<bool>,
    Choices {
        heading,
        current,
        count,
        columns,
    }: Choices,
    title: impl Fn(usize) -> String + 'static,
    select: impl Fn(usize, &mut Context<'_>) -> Result<()> + Copy + 'static,
) -> Div {
    let c = app.colors;
    let scroll = solor::ListScrollHandle::new();
    let rows = count.div_ceil(columns);
    scroll.scroll_to(current / columns, solor::ScrollAlignment::Nearest);
    let choice = move |index| {
        let selected = index == current;
        let item = row()
            .h(px(46.))
            .flex_1()
            .min_w(px(0.))
            .rounded(px(10.))
            .cursor_pointer()
            .on_click(move |cx| select(index, cx));
        if columns > 1 {
            return item
                .label(title(index))
                .justify_center()
                .bg(if selected { c.accent } else { c.surface })
                .text_color(if selected { c.on_accent } else { c.text })
                .child(text((index + 1).to_string()).font_weight(600));
        }
        item.gap(px(10.))
            .px(px(14.))
            .bg(if selected { c.selected } else { c.surface })
            .text_color(if selected { c.accent } else { c.text })
            .child(text(title(index)).flex_1().min_w(px(0.)).truncate())
            .when(selected, |r| r.child(icon("check", 16.)))
    };
    let list = solor::uniform_list(rows, px(51.), move |line| {
        let mut cells = row().gap(px(6.)).w_full();
        for col in 0..columns {
            let index = line * columns + col;
            cells = cells.child(if index < count {
                choice(index)
            } else {
                div().flex_1()
            });
        }
        cells
    })
    .scroll_handle(&scroll)
    .w_full()
    .h_full();
    div()
        .items_stretch()
        .gap(px(14.))
        .min_h(px(0.))
        .child(
            row()
                .justify_between()
                .child(text(t(heading)).text_size(px(17.)).font_weight(600))
                .child(
                    button(cx, c, "x", 17.)
                        .size(px(36.))
                        .on_click(move |cx| cx.set(open, false)),
                ),
        )
        .child(super::picker_viewport(
            app,
            &scroll,
            list,
            51. * rows.min(7) as f32,
            |_| 136.,
        ))
}
