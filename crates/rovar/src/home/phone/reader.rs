use super::{picker, visible};
use crate::{
    app::App,
    canvas::{self, render},
    home::frames::Board,
    ui::{alpha, button, center, icon, row, show},
};
use anyhow::Result;
use rovar_core::{geometry::point, presentation::scroll::State, viewport::Viewport};
use rovar_i18n::t;
use solor::{
    Context, Div, Signal, Styled, component, div,
    pointer::{TouchPanPhase, TouchPanResponse},
    px, text,
};
use solor_widgets::{ZoomState, ZoomView};

#[derive(Clone, Copy)]
struct Reader {
    app: App,
    pages: Signal<bool>,
    boards: Signal<bool>,
    index: Signal<usize>,
}

#[derive(Clone, PartialEq)]
struct Frame {
    board: Board,
    position: usize,
    count: usize,
}

pub(crate) fn view(app: App, cx: &mut Context<'_>) -> Div {
    let reader = Reader {
        app,
        pages: cx.signal(false),
        boards: cx.signal(false),
        index: cx.signal(0),
    };
    let active = cx
        .derived(move |r| {
            let wide = *r.read(app.panels.viewport_width)? >= 560.
                && *r.read(app.panels.viewport_height)? < 500.;
            let index = *r.read(reader.index)?;
            let frame = r.read(app.state)?.editor().and_then(|e| {
                let count = visible(e).count();
                let position = index.min(count.saturating_sub(1));
                let b = visible(e).nth(position)?;
                Some(Frame {
                    board: Board {
                        id: b.id,
                        name: b.name.clone(),
                        page: e.pages.active.clone(),
                        page_name: e.pages.current().page.name.clone(),
                    },
                    position,
                    count,
                })
            });
            Ok((frame, wide))
        })
        .expect("reader frame");
    div()
        .flex_1()
        .min_h(px(0.))
        .items_stretch()
        .child_match(active, move |(frame, wide)| {
            let frame = frame.clone();
            let wide = *wide;
            Some(component(move |cx| reader.layout(cx, frame.as_ref(), wide)))
        })
        .child(picker(app, reader.pages, None, move |index, cx| {
            let shaper = cx.text_shaper();
            let changed = cx.update_in_place(app.state, |s| -> Result<bool> {
                if let Some(e) = s.editor_mut()
                    && let Some(id) = e.pages.entries.get(index).map(|p| p.page.id.clone())
                    && id != e.pages.active
                {
                    e.switch_page(&id, canvas::measure(&shaper))?;
                    return Ok(true);
                }
                Ok(false)
            })??;
            if changed {
                cx.set(reader.index, 0)?;
            }
            cx.set(reader.pages, false)
        }))
        .child(picker(
            app,
            reader.boards,
            Some(reader.index),
            move |i, cx| {
                cx.set(reader.index, i)?;
                cx.set(reader.boards, false)
            },
        ))
}

impl Reader {
    fn layout(self, cx: &mut Context<'_>, frame: Option<&Frame>, wide: bool) -> Div {
        let app = self.app;
        let c = app.colors;
        let title = app.state.map(|s| {
            solor::SharedString::from(s.tab().map(|t| t.file.title.clone()).unwrap_or_default())
        });
        let mut heading = div()
            .flex_1()
            .min_w(px(0.))
            .items_stretch()
            .child(text(title).text_size(px(16.)).font_weight(600).truncate());
        if wide && let Some(f) = frame {
            heading = heading.child(
                text(f.board.name.clone())
                    .text_size(px(12.))
                    .text_color(c.muted)
                    .truncate(),
            );
        }
        let mut header = row()
            .bg(c.panel)
            .px(px(10.))
            .h(px(if wide { 52. } else { 55. }))
            .gap(px(8.))
            .flex_shrink(0.)
            .child(
                button(cx, c, "arrow-left", 19.)
                    .size(px(44.))
                    .label(t("close"))
                    .on_click(move |cx| app.close_current(cx, false)),
            )
            .child(heading)
            .child(
                row()
                    .rounded(px(15.))
                    .px(px(10.))
                    .h(px(28.))
                    .gap(px(5.))
                    .bg(c.selected)
                    .text_color(c.accent)
                    .label(t("home-read-only"))
                    .child(icon("eye", 14.))
                    .when(!wide, |r| {
                        r.child(text(t("home-read-only")).text_size(px(12.)))
                    }),
            );
        if wide {
            if let Some(f) = frame.filter(|f| f.count > 1) {
                header = header.child(self.navigation(cx, f, true));
            }
            header = header.child(self.tools(frame, true));
        }
        let mut body = div().flex_1().min_h(px(0.)).items_stretch().child(header);
        if let Some(f) = frame {
            if !wide {
                body = body.child(
                    row()
                        .h(px(38.))
                        .px(px(19.))
                        .gap(px(10.))
                        .text_color(c.muted)
                        .child(text(f.board.name.clone()).flex_1().min_w(px(0.)).truncate())
                        .child(text(f.counter())),
                );
            }
            body = body.child(self.picture(cx, f, wide));
            if !wide && f.count > 1 {
                body = body.child(self.navigation(cx, f, false));
            }
        } else {
            body = body.child(
                center()
                    .flex_1()
                    .child(text(t("home-no-frames")).text_color(c.muted)),
            );
        }
        if !wide {
            body = body.pb(px(12.)).child(self.tools(frame, false));
        }
        body
    }

    fn tools(self, frame: Option<&Frame>, wide: bool) -> Div {
        let app = self.app;
        let c = app.colors;
        let board = frame.map(|f| f.board.clone());
        let tool = |glyph, label| {
            center()
                .h(px(46.))
                .label(t(label))
                .cursor_pointer()
                .gap(px(6.))
                .child(icon(glyph, 18.))
                .when(wide, |b| b.w(px(46.)))
                .when(!wide, |b| {
                    b.flex_1()
                        .child(text(t(label)).text_size(px(13.)).font_weight(550))
                })
        };
        row()
            .flex_shrink(0.)
            .gap(px(5.))
            .when(!wide, |r| {
                r.mx(px(16.))
                    .h(px(58.))
                    .bg(c.panel)
                    .border(px(1.))
                    .border_color(c.border)
                    .rounded(px(17.))
                    .p(px(6.))
            })
            .child(tool("files", "pages").on_click(move |cx| cx.set(self.pages, true)))
            .child(div().w(px(1.)).h(px(20.)).bg(c.border))
            .child(
                tool("frame", "prototype-frame-target")
                    .disabled(frame.is_none())
                    .opacity(if frame.is_some() { 1. } else { 0.4 })
                    .on_click(move |cx| cx.set(self.boards, true)),
            )
            .child(
                tool("play", "play")
                    .rounded(px(12.))
                    .text_color(c.on_accent)
                    .bg(alpha(c.accent, if frame.is_some() { 255 } else { 80 }))
                    .disabled(frame.is_none())
                    .on_click(move |cx| {
                        let Some(tab) = cx.read(app.state)?.tab() else {
                            return Ok(());
                        };
                        app.play_from_home(cx, tab.file.clone(), board.clone())
                    }),
            )
    }

    fn navigation(self, cx: &mut Context<'_>, frame: &Frame, wide: bool) -> Div {
        let c = self.app.colors;
        let i = frame.position;
        let count = frame.count;
        let mut arrow = |glyph, label, next| {
            button(cx, c, glyph, 18.)
                .size(px(44.))
                .label(t(label))
                .opacity(if next == i { 0.25 } else { 1. })
                .disabled(next == i)
                .on_click(move |cx| cx.set(self.index, next))
        };
        let marker = if wide {
            center()
                .min_w(px(50.))
                .child(text(frame.counter()).text_color(c.muted))
        } else {
            let start = i.saturating_sub(3).min(count.saturating_sub(7));
            center().gap(px(5.)).children(
                (start..(start + 7).min(count))
                    .map(|n| {
                        div()
                            .rounded(px(4.))
                            .h(px(5.))
                            .w(px(if n == i { 17. } else { 5. }))
                            .bg(if n == i { c.accent } else { c.border })
                    })
                    .collect::<Vec<_>>(),
            )
        };
        center()
            .h(px(44.))
            .gap(px(if wide { 2. } else { 12. }))
            .child(arrow(
                "chevron-left",
                "home-page-previous",
                i.saturating_sub(1),
            ))
            .child(
                marker
                    .h(px(44.))
                    .cursor_pointer()
                    .label(t("prototype-frame-target"))
                    .on_click(move |cx| cx.set(self.boards, true)),
            )
            .child(arrow(
                "chevron-right",
                "home-page-next",
                (i + 1).min(count - 1),
            ))
    }
    fn picture(self, cx: &mut Context<'_>, frame: &Frame, wide: bool) -> Div {
        let app = self.app;
        let id = frame.board.id;
        let mut scroll = State::default();
        scroll.active = true;
        let Some(editor) = cx.read(app.state).expect("workspace").editor() else {
            return div().flex_1();
        };
        let Some(rect) = editor.world_rect(id) else {
            return div().flex_1();
        };
        scroll.refresh(editor, Some([id, id]));
        let cache = canvas::Cache::default();
        let source = render::size(rect.width.max(1.), rect.height.max(1.));
        let zoom = ZoomState::new(cx, source).expect("frame dimensions");
        let state = zoom.state_signal();
        // ZoomView handles gestures and pan limits. Project the scene at the
        // requested scale so text and vector tiles use the full pixel density.
        let picture = div().w_full().h_full().overflow_hidden().paint(move |cx| {
            let Some(editor) = cx.read(app.state)?.editor() else {
                return Ok(());
            };
            let (w, h) = (cx.size.width.get(), cx.size.height.get());
            if w <= 0. || h <= 0. {
                return Ok(());
            }
            let inspect = cx.read(state)?;
            let scale = (w / source.width.get()).min(h / source.height.get()) * inspect.zoom;
            let mut view = Viewport::board(rect, scale);
            view.pan += point(
                (w - rect.width * scale) * 0.5 + inspect.offset.x.get(),
                (h - rect.height * scale) * 0.5 + inspect.offset.y.get(),
            );
            let images = cx.read(app.images)?;
            images.begin_frame(view);
            let media = crate::media::Surface {
                images,
                playback: None,
                colors: app.colors,
            };
            render::present(cx, editor, id, view, &scroll, &cache, media)
        });
        let position = frame.position;
        let count = frame.count;
        div()
            .relative()
            .flex_1()
            .min_h(px(0.))
            .items_stretch()
            .px(px(16.))
            .py(px(if wide { 8. } else { 6. }))
            .child(
                picture.child(
                    ZoomView::new(zoom.clone(), div())
                        .variant("plain")
                        .accessible_label(frame.board.name.clone()),
                ),
            )
            .child(
                button(cx, app.colors, "scan", 18.)
                    .size(px(44.))
                    .absolute()
                    .top(px(10.))
                    .right(px(20.))
                    .label(t("zoom-fit"))
                    .bg(app.colors.panel)
                    .display(state.map(|s| show(s.zoom > 1.)))
                    .on_click(move |cx| zoom.reset(cx).map(|_| ())),
            )
            // ZoomView owns drags while magnified. Only a completed, single-finger
            // horizontal swipe at fit may advance the frame.
            .on_touch_pan(move |event, cx| {
                if count < 2 || cx.read(state)?.zoom > 1. {
                    return Ok(TouchPanResponse::Ignore);
                }
                let dx = (event.sample.position.x - event.start.x).get();
                let dy = (event.sample.position.y - event.start.y).get();
                if event.phase == TouchPanPhase::End && dx.abs() > 46. && dx.abs() > dy.abs() {
                    let next = if dx > 0. {
                        position.saturating_sub(1)
                    } else {
                        (position + 1).min(count - 1)
                    };
                    cx.set(self.index, next)?;
                }
                Ok(TouchPanResponse::Pending)
            })
    }
}

impl Frame {
    fn counter(&self) -> String {
        format!("{} / {}", self.position + 1, self.count)
    }
}
