use crate::{
    app::{App, records},
    home,
    ui::{Menu, alpha, button, center, icon, menu_button, row},
};
use solor::{Context, Div, Instant, ScrollHandle, Styled, div, px, rgba, svg, text};
use solor_widgets::{TabStrip, TabStripHandle};
use std::{cell::Cell, path::PathBuf, time::Duration};

pub fn titlebar(app: App, cx: &mut Context<'_>) -> Div {
    let c = app.colors;
    let tabs = app.headers;
    let logo_hover = cx.signal(false);
    let home_hover = cx.signal(false);
    let active = cx
        .derived(move |r| {
            let Some(index) = r.read(app.state)?.active else {
                return Ok(None);
            };
            let Some(&item) = tabs.read_items(r)?.get(index) else {
                return Ok(None);
            };
            Ok(Some(r.read(item)?.id.clone()))
        })
        .expect("active tab");
    let handle = TabStripHandle::new();
    let last = Cell::new(None);
    let strip = TabStrip::new(tabs)
        .handle(&handle)
        .active(active)
        .on_select(move |id, cx| {
            let now = Instant::now();
            let double = last
                .replace(Some((id.clone(), now)))
                .is_some_and(|(prev, time)| {
                    prev == *id && now.duration_since(time) < Duration::from_millis(400)
                });
            if double && cx.read(active)?.as_ref() == Some(id) {
                last.set(None);
                return app
                    .records
                    .begin_rename(app, std::path::Path::new(id.as_str()), cx);
            }
            cx.focus(app.focus)?;
            cx.update_in_place(app.state, |studio| {
                let index = studio
                    .tabs
                    .iter()
                    .position(|tab| tab.file.path.to_string_lossy() == id.as_str());
                studio.activate(index);
            })
        })
        .on_reorder(move |from, to, cx| {
            tabs.move_item(from, to, cx)?;
            cx.update_in_place(app.state, |studio| studio.reorder(from, to))
        })
        .on_close(move |id, cx| app.close(cx, std::path::Path::new(id.as_str())))
        .on_add(move |cx| app.new_tab(cx))
        .render_tab(move |item, state, cx| {
            let header = tabs
                .item(*cx.read(state.index).expect("tab position"), cx)
                .expect("tab header");
            let path = PathBuf::from(item.id.as_str());
            let close_path = path.clone();
            let body = row()
                .w(state.width)
                .h(px(39.))
                .px(px(12.))
                .gap(px(8.))
                .text_color(
                    state
                        .selected
                        .map(move |active| if *active { c.text } else { c.muted }),
                )
                .child(icon("pen-tool", 13.))
                .child(
                    div().flex_1().min_w(px(0.)).child(
                        text(header.map(|h| h.title.clone()))
                            .text_size(px(12.))
                            .truncate(),
                    ),
                )
                .child(
                    text("·")
                        .text_color(c.accent)
                        .display(header.map(|h| crate::ui::show(h.dirty))),
                )
                .child(
                    button(cx, c, "x", 12.)
                        .size(px(20.))
                        .rounded(px(4.))
                        .on_pointer_down(|_, _| Ok(()))
                        .on_click(move |cx| app.close(cx, &close_path)),
                );
            records::menu(app, body, path, records::Source::Tab)
        })
        .hover_preview_delay(Duration::from_millis(420))
        .render_preview(move |tab, cx| {
            let file = cx.read(app.state).ok().and_then(|s| {
                s.tabs
                    .iter()
                    .find(|t| t.file.path.to_string_lossy() == tab.id.as_str())
            });
            div()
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
                        .child(text(tab.title.clone())),
                )
                .child(
                    home::preview(app, file.map(|tab| &tab.file), cx)
                        .w_full()
                        .h(px(168.)),
                )
        })
        .middle_click_close(true)
        .reorderable(true)
        .min_tab_width(px(118.))
        .max_tab_width(px(224.))
        .chrome_wings(true)
        .style_with(move |s| {
            s.root_bg = rgba(0).into();
            s.height = px(39.);
            s.tab_height = px(39.);
            s.root_gap = px(1.);
            s.track_gap = px(1.);
            s.track_padding_x = px(0.);
            s.root_padding_x = px(0.);
            s.tab_radius = px(8.);
            s.tab_rest.bg = rgba(0).into();
            s.tab_rest.fg = c.muted;
            s.tab_selected.bg = c.hover.into();
            s.tab_selected.fg = c.text;
            s.tab_hover.bg = c.panel.into();
            s.tab_hover.fg = c.muted;
            s.add_size = px(28.);
            s.add_radius = px(6.);
            s.add_rest.fg = c.text;
            s.add_rest.bg = rgba(0).into();
            s.add_hover.fg = c.text;
            s.add_hover.bg = c.selected.into();
            s.divider_width = px(0.);
            s.preview_width = px(302.);
            s.preview_radius = px(12.);
            s.preview_bg = c.surface.into();
            s.preview_border_color = c.border;
        });
    let (track, metrics) = ScrollHandle::with_metrics_signal(cx);
    let reveal = cx
        .derived(move |r| {
            Ok((
                r.read(active)?.clone(),
                r.read(metrics)?.map(|m| m.viewport.width),
            ))
        })
        .expect("selected tab and strip width");
    cx.subscribe(reveal, move |(id, _)| {
        if let Some(id) = id
            && let Err(error) = handle.scroll_to_tab(id)
        {
            log::warn!("Could not reveal selected tab: {error}");
        }
    })
    .expect("reveal selected tab");
    let home_background = cx
        .derived(move |r| {
            Ok(if r.read(active)?.is_none() {
                c.selected
            } else if *r.read(home_hover)? {
                alpha(c.text, 8)
            } else {
                rgba(0)
            })
        })
        .expect("home tab background");
    let home = center()
        .rounded(px(8.))
        .h(px(32.))
        .w(px(36.))
        .flex_shrink(0.)
        .cursor_pointer()
        .bg(home_background)
        .on_hover(move |over, cx| cx.set(home_hover, over))
        .text_color(active.map(move |a| if a.is_none() { c.accent } else { c.muted }))
        .child(icon("house", 17.))
        .on_click(move |cx| {
            cx.focus(app.focus)?;
            cx.update_in_place(app.state, |s| s.activate(None))
        });
    row()
        .h(px(46.))
        .flex_shrink(0.)
        .pl(px(10.))
        .pr(px(10.))
        .gap(px(6.))
        .border_b(px(1.))
        .border_color(alpha(c.text, 13))
        .child(menu_button(
            app,
            Menu::Application,
            center()
                .size(px(32.))
                .flex_shrink(0.)
                .rounded(px(8.))
                .bg(logo_hover.map(move |over| if *over { alpha(c.text, 8) } else { rgba(0) }))
                .on_hover(move |over, cx| cx.set(logo_hover, over))
                .child(svg("rovar-mark").w(px(26.)).h(px(25.)).preserve_colors()),
        ))
        .child(home)
        .child(
            div()
                .min_w(px(0.))
                .flex_1()
                .ml(px(2.))
                .mt(px(8.))
                .overflow_x_auto()
                .scrollbar_width(px(0.))
                .track_scroll(&track)
                .window_drag_region()
                .child(strip),
        )
        .child({
            let action = |cx: &mut Context<'_>, redo| {
                button(cx, c, if redo { "redo-2" } else { "undo-2" }, 14.)
                    .text_color(app.state.map(move |s| {
                        if s.editor().is_some_and(|e| {
                            if redo {
                                e.history.borrow().can_redo()
                            } else {
                                e.history.borrow().can_undo()
                            }
                        }) {
                            c.text
                        } else {
                            c.muted
                        }
                    }))
                    .on_click(move |cx| app.history(cx, redo))
            };
            // Keep the tab track the same width when the editor actions appear.
            row()
                .w(px(191.))
                .gap(px(4.))
                .child(div().flex_1().h_full().window_drag_region())
                .child(
                    row()
                        .display(active.map(|a| crate::ui::show(a.is_some())))
                        .gap(px(4.))
                        .child(action(cx, false))
                        .child(action(cx, true)),
                )
                .child(menu_button(
                    app,
                    Menu::Language,
                    row()
                        .h(px(30.))
                        .px(px(8.))
                        .gap(px(8.))
                        .child(icon("languages", 16.))
                        .child(icon("chevron-down", 12.)),
                ))
        })
}
