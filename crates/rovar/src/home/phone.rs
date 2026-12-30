use super::{
    Section,
    frames::Board,
    workspace::{action, brand, search, source},
};
use crate::{
    app::App,
    canvas::{self, render},
    document::Canvas,
    ui::{Menu, alpha, button, center, icon, menu_button, row},
};
use anyhow::Result;
use rovar_core::presentation::scroll::State;
use rovar_i18n::t;
use solor::{Context, Div, Signal, Styled, component, div, px, text};
use solor_widgets::BottomSheet;
use std::{cell::Cell, rc::Rc};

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
    if section == Section::Recent {
        let my_files = action(app, cx, "folder", "my-files", false, false)
            .on_click(move |cx| files.navigate(app, cx, Section::ROOT));
        let frames = action(app, cx, "play", "home-from-frames", true, false)
            .on_click(move |cx| files.navigate(app, cx, Section::Frames));
        let open = action(app, cx, "folder-open", "open-document", true, false)
            .on_click(move |cx| app.choose_file(cx));
        if wide {
            return row()
                .gap(px(9.))
                .child(menu_button(app, Menu::Application, brand(true)))
                .child(source(app, cx))
                .child(search(app, cx).flex_1())
                .child(my_files)
                .child(frames)
                .child(open);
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
    let title = cx.read(app.state).expect("workspace");
    let name = folder
        .and_then(|id| {
            title
                .library
                .session
                .borrow()
                .folders
                .get(title.source_id(), id)
                .map(|f| f.name.clone())
        })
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
        .on_click(move |cx| files.back(app, cx).map(|_| ()));
    let create = action(app, cx, "folder-plus", "folder-new", !wide, false)
        .on_click(move |cx| files.prompts.create(app, cx));
    let sort = menu_button(
        app,
        Menu::Sort,
        button(cx, c, "sliders-horizontal", 17.).size(px(44.)),
    );
    if wide {
        let heading = row()
            .gap(px(9.))
            .child(back)
            .child(
                text(name)
                    .text_size(px(17.))
                    .font_weight(650)
                    .truncate()
                    .min_w(px(0.))
                    .flex_1(),
            )
            .child(search(app, cx).w(px(230.)));
        return heading.when(section != Section::Frames, |d| d.child(create).child(sort));
    }
    let header = header
        .child(
            row()
                .gap(px(9.))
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
                .child(
                    button(cx, c, "search", 19.)
                        .size(px(44.))
                        .on_click(move |cx| {
                            if *cx.read(files.searching)? {
                                files.back(app, cx).map(|_| ())
                            } else {
                                cx.set(files.searching, true)
                            }
                        }),
                ),
        )
        .child_match(files.searching, move |&active| {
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
                .gap(px(5.))
                .cursor_pointer()
                .child(icon("folder", 16.))
                .child(text(t("my-files")).text_size(px(13.)).font_weight(550))
                .on_click(move |cx| files.navigate(app, cx, Section::ROOT)),
        )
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

pub(crate) fn view(app: App, cx: &mut Context<'_>) -> Div {
    let c = app.colors;
    let title = app.state.map(|s| {
        solor::SharedString::from(s.tab().map(|t| t.file.title.clone()).unwrap_or_default())
    });
    let page = app
        .state
        .derived(cx, |s| s.editor().map(|e| e.pages.active.clone()))
        .expect("reader page");
    let pages = cx.signal(false);
    div()
        .flex_1()
        .min_h(px(0.))
        .items_stretch()
        .child(
            row()
                .bg(c.panel)
                .px(px(10.))
                .h(px(55.))
                .gap(px(10.))
                .flex_shrink(0.)
                .child(
                    button(cx, c, "arrow-left", 19.)
                        .size(px(42.))
                        .on_click(move |cx| app.close_current(cx, false)),
                )
                .child(
                    text(title)
                        .flex_1()
                        .min_w(px(0.))
                        .text_size(px(16.))
                        .font_weight(600)
                        .truncate(),
                )
                .child(
                    row()
                        .rounded(px(15.))
                        .px(px(10.))
                        .h(px(28.))
                        .gap(px(5.))
                        .bg(c.selected)
                        .text_color(c.accent)
                        .child(icon("eye", 14.))
                        .child(text(t("home-read-only")).text_size(px(12.))),
                ),
        )
        .child_match(page, move |page| {
            page.as_ref()
                .map(|_| component(move |cx| reader(app, cx, pages)))
        })
        .child(picker(app, pages, None, move |index, cx| {
            let shaper = cx.text_shaper();
            cx.update_in_place(app.state, |s| -> Result<()> {
                if let Some(e) = s.editor_mut()
                    && let Some(id) = e.pages.entries.get(index).map(|p| p.page.id.clone())
                {
                    e.switch_page(&id, canvas::measure(&shaper))?;
                }
                Ok(())
            })??;
            cx.set(pages, false)
        }))
}

fn visible(
    editor: &Canvas,
) -> impl Iterator<Item = &rovar_core::shape::Artboard<crate::document::Asset>> {
    editor.boards.iter().filter(|board| !board.layer.hidden)
}

pub(super) fn pagination(app: App, cx: &mut Context<'_>, width: Signal<f32>) -> Div {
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
        row()
            .h(px(46.))
            .gap(px(6.))
            .cursor_pointer()
            .disabled(disabled)
            .text_color(disabled.map(move |off| if *off { alpha(c.muted, 105) } else { c.text }))
            .when(!next, |r| r.child(icon("chevron-left", 16.)))
            .child(
                text(t(if next {
                    "home-page-next"
                } else {
                    "home-page-previous"
                }))
                .text_size(px(13.)),
            )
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
                .w(width.map(|w| px(*w)))
                .border_t(px(1.))
                .border_color(c.border)
                .py(px(6.))
                .justify_between()
                .child(step(false))
                .child(
                    center()
                        .h(px(41.))
                        .gap(px(10.))
                        .px(px(15.))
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
}

fn choices(
    app: App,
    cx: &mut Context<'_>,
    open: Signal<bool>,
    Choices {
        heading,
        current,
        count,
    }: Choices,
    title: impl Fn(usize) -> String + 'static,
    select: impl Fn(usize, &mut Context<'_>) -> Result<()> + Copy + 'static,
) -> Div {
    let c = app.colors;
    let scroll = solor::ListScrollHandle::new();
    scroll.scroll_to(current, solor::ScrollAlignment::Nearest);
    let list = solor::uniform_list(count, px(51.), move |index| {
        let selected = index == current;
        row()
            .gap(px(10.))
            .px(px(14.))
            .h(px(46.))
            .rounded(px(10.))
            .bg(if selected { c.selected } else { c.surface })
            .text_color(if selected { c.accent } else { c.text })
            .cursor_pointer()
            .child(text(title(index)).flex_1().min_w(px(0.)).truncate())
            .when(selected, |r| r.child(icon("check", 16.)))
            .on_click(move |cx| select(index, cx))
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
            51. * count.min(7) as f32,
            |_| 136.,
        ))
}
fn reader(app: App, cx: &mut Context<'_>, pages: Signal<bool>) -> Div {
    let c = app.colors;
    let boards = cx.signal(false);
    let index = cx.signal(0usize);
    let active = cx
        .derived(move |r| {
            let i = *r.read(index)?;
            Ok(r.read(app.state)?.editor().and_then(|e| {
                let count = visible(e).count();
                let board = visible(e).nth(i.min(count.saturating_sub(1)))?;
                Some((board.id, board.name.clone(), i.min(count - 1), count))
            }))
        })
        .expect("reader frame");
    let start = Rc::new(Cell::new(None));
    let end = start.clone();
    let surface = div()
        .flex_1()
        .min_h(px(0.))
        .items_stretch()
        .child_match(active, move |board| {
            let Some((id, name, i, count)) = board.clone() else {
                return Some(
                    center()
                        .flex_1()
                        .child(text(t("home-no-frames")).text_color(c.muted)),
                );
            };
            Some(
                div()
                    .flex_1()
                    .min_h(px(0.))
                    .items_stretch()
                    .child(
                        row()
                            .h(px(38.))
                            .px(px(22.))
                            .gap(px(10.))
                            .text_color(c.muted)
                            .child(
                                text(format!("{:02}  ·  {name}", i + 1))
                                    .flex_1()
                                    .min_w(px(0.))
                                    .truncate(),
                            )
                            .child(text(format!("{} / {count}", i + 1))),
                    )
                    .child(component(move |cx| picture(app, cx, id)))
                    .child(
                        center()
                            .h(px(34.))
                            .gap(px(16.))
                            .child(
                                div()
                                    .size(px(32.))
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .opacity(if i > 0 { 1. } else { 0.25 })
                                    .child(icon("arrow-left", 16.))
                                    .on_click(move |cx| cx.set(index, i.saturating_sub(1))),
                            )
                            .child(
                                center().gap(px(5.)).children(
                                    (0..count.min(7))
                                        .map(move |n| {
                                            let selected = n
                                                == i.saturating_sub(
                                                    i.saturating_sub(3)
                                                        .min(count.saturating_sub(7)),
                                                );
                                            div()
                                                .rounded(px(4.))
                                                .h(px(5.))
                                                .w(px(if selected { 17. } else { 5. }))
                                                .bg(if selected { c.accent } else { c.border })
                                        })
                                        .collect::<Vec<_>>(),
                                ),
                            )
                            .child(
                                div()
                                    .size(px(32.))
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .opacity(if i + 1 < count { 1. } else { 0.25 })
                                    .child(icon("arrow-right", 16.))
                                    .on_click(move |cx| cx.set(index, (i + 1).min(count - 1))),
                            ),
                    ),
            )
        })
        .on_pointer_down(move |event, cx| {
            if event.is_primary_action() {
                start.set(Some((event.pointer_id(), event.content_position())));
                cx.capture_pointer();
            }
            Ok(())
        })
        .on_pointer_up(move |event, cx| {
            if let Some((pointer, origin)) = end.take()
                && pointer == event.pointer_id()
                && let Some((_, _, i, total)) = *cx.read(active)?
            {
                let delta = event.content_position();
                let dx = delta.x.get() - origin.x.get();
                let dy = delta.y.get() - origin.y.get();
                if dx.abs() > 46. && dx.abs() > dy.abs() {
                    cx.set(
                        index,
                        if dx > 0. {
                            i.saturating_sub(1)
                        } else {
                            (i + 1).min(total - 1)
                        },
                    )?;
                }
            }
            Ok(())
        });
    let tool = |glyph, label| {
        center()
            .h(px(46.))
            .flex_1()
            .cursor_pointer()
            .gap(px(6.))
            .child(icon(glyph, 17.))
            .child(text(t(label)).text_size(px(13.)).font_weight(550))
    };
    div()
        .flex_1()
        .min_h(px(0.))
        .items_stretch()
        .pb(px(12.))
        .child(surface)
        .child(
            row()
                .mx(px(16.))
                .h(px(58.))
                .bg(c.panel)
                .border(px(1.))
                .border_color(c.border)
                .rounded(px(17.))
                .flex_shrink(0.)
                .p(px(6.))
                .gap(px(5.))
                .child(tool("files", "pages").on_click(move |cx| cx.set(pages, true)))
                .child(div().w(px(1.)).h(px(20.)).bg(c.border))
                .child(
                    tool("frame", "prototype-frame-target")
                        .disabled(active.map(Option::is_none))
                        .on_click(move |cx| cx.set(boards, true)),
                )
                .child(
                    tool("play", "play")
                        .rounded(px(12.))
                        .text_color(c.on_accent)
                        .bg(active
                            .map(move |b| alpha(c.accent, if b.is_some() { 255 } else { 80 })))
                        .disabled(active.map(Option::is_none))
                        .on_click(move |cx| {
                            let Some((id, name, _, _)) = cx.read(active)?.clone() else {
                                return Ok(());
                            };
                            let Some(tab) = cx.read(app.state)?.tab() else {
                                return Ok(());
                            };
                            let Some(e) = tab.editor() else {
                                return Ok(());
                            };
                            let board = Board {
                                page: e.pages.active.clone(),
                                page_name: e.pages.current().page.name.clone(),
                                id,
                                name,
                            };
                            app.play_from_home(cx, tab.file.clone(), Some(board))
                        }),
                ),
        )
        .child(picker(app, boards, Some(index), move |i, cx| {
            cx.set(index, i)?;
            cx.set(boards, false)
        }))
}

fn picture(app: App, cx: &Context<'_>, id: usize) -> Div {
    let mut scroll = State::default();
    scroll.active = true;
    if let Some(editor) = cx.read(app.state).expect("workspace").editor() {
        scroll.refresh(editor, Some([id, id]));
    }
    let cache = canvas::Cache::default();
    div().flex_1().min_h(px(0.)).paint(move |cx| {
        let Some(editor) = cx.read(app.state)?.editor() else {
            return Ok(());
        };
        let Some(rect) = editor.world_rect(id) else {
            return Ok(());
        };
        let view = crate::present::fit(rect, cx.size);
        let images = cx.read(app.images)?;
        images.begin_frame(view);
        let media = crate::media::Surface {
            images,
            playback: None,
            colors: app.colors,
        };
        render::present(cx, editor, id, view, &scroll, &cache, media)
    })
}
