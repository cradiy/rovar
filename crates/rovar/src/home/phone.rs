mod library;
mod reader;
mod spaces;
#[cfg(target_os = "android")]
pub(super) use library::BOTTOM_BAR_HEIGHT;
pub(crate) use library::navigation;
pub(super) use library::{header, heading_height, list_heading};
pub(crate) use reader::view;

use super::reading::visible;
use crate::{
    app::App,
    ui::{alpha, button, center, icon, icons, row},
};
use anyhow::Result;
use rovar_i18n::t;
use solor::{Context, Div, Signal, Styled, div, px, text};
use solor_widgets::{BottomSheet, TextInput, sheet_gesture_exclusion};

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

pub(crate) fn landscape(app: App, cx: &mut Context<'_>) -> Signal<bool> {
    super::workspace::layout(app, cx)
        .derived(cx, |mode| *mode == super::workspace::Layout::WidePhone)
        .expect("phone orientation")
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

pub(crate) fn form_sheet(app: App, open: Signal<bool>) -> BottomSheet {
    // A landscape keyboard may leave room for just one row of controls.
    sheet(app, open).show_drag_handle(false).gap(px(0.))
}

// BottomSheet owns the scrolling viewport. Keep the full intrinsic height so
// its pan recognizer can hand off between scrolling the list and dismissal.
pub(crate) fn sheet_list(app: App, title: impl Into<solor::TextContent>) -> Div {
    let height = app.panels.viewport_height;
    div()
        .items_stretch()
        .flex_shrink(0.)
        .child(
            row()
                .mx(px(14.))
                .flex_shrink(0.)
                .h(height.map(|h| px(if *h < 340. { 22. } else { 44. })))
                .child(
                    text(title)
                        .flex_1()
                        .min_w(px(0.))
                        .font_weight(600)
                        .text_size(height.map(|h| px(if *h < 340. { 14. } else { 17. })))
                        .truncate(),
                ),
        )
        .child(
            div()
                .mx(px(14.))
                .mb(px(5.))
                .h(px(1.))
                .flex_shrink(0.)
                .display(height.map(|h| crate::ui::show(*h >= 340.)))
                .bg(app.colors.border),
        )
}

pub(crate) fn sheet_option(
    app: App,
    glyph: solor::EmbeddedSvg,
    label: impl Into<solor::TextContent>,
    selected: bool,
) -> Div {
    let c = app.colors;
    sheet_row(app, glyph, label, if selected { c.accent } else { c.muted }).when(selected, |r| {
        r.bg(c.selected)
            .text_color(c.on_selected)
            .child(icon(icons::CHECK, 18.).text_color(c.accent))
    })
}

fn sheet_row(
    app: App,
    glyph: solor::EmbeddedSvg,
    label: impl Into<solor::TextContent>,
    tint: solor::Rgba,
) -> Div {
    row()
        .flex_shrink(0.)
        .h(app
            .panels
            .viewport_height
            .map(|h| px(if *h < 340. { 44. } else { 54. })))
        .rounded(px(14.))
        .gap(px(14.))
        .px(px(14.))
        .cursor_pointer()
        .child(icon(glyph, 20.).text_color(tint))
        .child(
            text(label)
                .flex_1()
                .min_w(px(0.))
                .text_size(px(15.))
                .truncate(),
        )
}

pub(super) fn more_button(app: App, cx: &mut Context<'_>, open: Signal<bool>) -> Div {
    button(cx, app.colors, icons::ELLIPSIS, 20.)
        .size(px(44.))
        .rounded(px(22.))
        .text_color(app.colors.muted)
        .label(t("more-actions"))
        .on_click(move |cx| cx.set(open, true))
}

pub(super) fn action_sheet(
    app: App,
    open: Signal<bool>,
    title: impl Into<solor::TextContent> + Clone + 'static,
    actions: Vec<super::FileAction>,
) -> BottomSheet {
    let c = app.colors;
    sheet(app, open).content(move |_| {
        let mut panel = sheet_list(app, title.clone());
        for action in &actions {
            let activate = action.activate.clone();
            let tint = if action.destructive {
                c.danger
            } else {
                c.muted
            };
            panel = panel.child(
                sheet_row(app, action.glyph, action.label, tint)
                    .when(action.destructive, |row| row.text_color(c.danger))
                    .disabled(action.disabled.clone())
                    .opacity(action.disabled.clone().map(|v| if v { 0.4 } else { 1. }))
                    .on_click(move |cx| {
                        cx.set(open, false)?;
                        activate(cx)
                    }),
            );
        }
        panel
    })
}

pub(crate) fn sheet_input(app: App, input: TextInput) -> Div {
    let c = app.colors;
    // Let the editor own touches across the entire field, including padding.
    // A small vertical motion while placing the caret must not pull the sheet.
    sheet_gesture_exclusion(input.style_with(move |style, state| {
        crate::ui::input_style(style, c);
        style.height = px(44.).into();
        style.padding.left = px(13.);
        style.padding.right = px(13.);
        style.font_size = px(14.);
        style.bg = c.surface.into();
        style.radius = solor::style::Corners::all(px(9.));
        style.border_width = px(1.);
        style.border_fill = if state.focused { c.accent } else { c.border }.into();
    }))
    .min_w(px(0.))
    .flex_shrink(0.)
    .items_stretch()
}

// Landscape IMEs can leave as little as one row above the keyboard. Change
// the flex direction in place so rotation preserves focus and composition.
pub(crate) fn name_form(app: App, title: String, input: TextInput, actions: Div) -> Div {
    use solor::{Length, style::FlexDirection};

    let width = app.panels.viewport_width;
    const INLINE: f32 = 520.;
    div()
        .items_stretch()
        .flex_shrink(0.)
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
                    sheet_input(app, input)
                        .flex_basis(width.map(|w| {
                            if *w >= INLINE {
                                px(0.).into()
                            } else {
                                Length::Auto
                            }
                        }))
                        .flex_grow(width.map(|w| if *w >= INLINE { 1. } else { 0. })),
                )
                .child(actions),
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
            .when(inline, |r| {
                r.w(px(44.)).justify_center().display(
                    app.panels
                        .viewport_width
                        .map(|w| crate::ui::show(*w >= 700.)),
                )
            })
            .gap(px(6.))
            .cursor_pointer()
            .disabled(disabled)
            .text_color(disabled.map(move |off| if *off { alpha(c.muted, 105) } else { c.text }))
            .when(!next, |r| r.child(icon(icons::CHEVRON_LEFT, 16.)))
            .when(!inline, |r| r.child(text(label).text_size(px(13.))))
            .when(next, |r| r.child(icon(icons::CHEVRON_RIGHT, 16.)))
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
                        .h(px(44.))
                        .gap(px(if inline { 4. } else { 10. }))
                        .px(px(if inline { 8. } else { 15. }))
                        .label(t("home-page-jump"))
                        .rounded(px(22.))
                        .bg(c.input)
                        .cursor_pointer()
                        .child(text(position).font_weight(550).text_size(px(14.)))
                        .child(icon(icons::CHEVRON_DOWN, 15.).text_color(c.muted))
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
            .when(selected, |r| r.child(icon(icons::CHECK, 16.)))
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
                    button(cx, c, icons::X, 17.)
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
