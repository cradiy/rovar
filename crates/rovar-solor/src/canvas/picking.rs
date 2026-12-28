use crate::{
    app::App,
    layers,
    ui::{alpha, icon, row},
};
use anyhow::Result;
use rovar_i18n::t;
use solor::{
    AnchorHandle, AnchorOptions, Context, Div, ListScrollHandle, Overlay, OverlayAlignment,
    OverlayPlacement, ParentElement, ScrollAlignment, Signal, SignalVec, Styled, component, div,
    keyboard::Key, px, rgba, text, uniform_list,
};
use solor_widgets::{MenuItem, ThemedScrollbar, Tooltip, TooltipSide};
use std::time::Duration;

const ROW: f32 = 32.;

#[derive(Clone, Copy)]
pub struct LayerPicker {
    pub(super) context: Signal<bool>,
    hits: SignalVec<usize>,
    empty: Signal<bool>,
    pub open: Signal<bool>,
    pub(super) preview: Signal<Option<(usize, usize)>>,
}

impl LayerPicker {
    pub fn new(cx: &mut Context<'_>) -> Self {
        let hits = cx.signal_vec([]);
        Self {
            context: cx.signal(false),
            hits,
            empty: cx
                .derived(move |r| Ok(hits.read_items(r)?.is_empty()))
                .expect("layers at pointer"),
            open: cx.signal(false),
            preview: cx.signal(None),
        }
    }

    pub(super) fn prepare(self, cx: &mut Context<'_>, ids: Vec<usize>) -> Result<()> {
        self.hits.splice(0..self.hits.items(cx)?.len(), ids, cx)
    }

    pub(super) fn command(self) -> MenuItem {
        MenuItem::action(t("select-layer"), move |cx| cx.set(self.open, true))
            .icon("layers")
            .keep_open(true)
            .shortcut("›")
            .disabled(self.empty)
    }

    pub(super) fn attach(self, app: App, panel: Div) -> Div {
        let anchor = AnchorHandle::new();
        let list = Overlay::new(self.open, move || component(move |cx| self.list(app, cx)))
            .anchored(
                anchor,
                AnchorOptions::new()
                    .placement(OverlayPlacement::Right)
                    .alignment(OverlayAlignment::Start)
                    .gap(px(0.))
                    .viewport_padding(px(8.))
                    .flip(true)
                    .clamp(true),
            )
            .restore_focus(true)
            .dismiss_on_escape(true)
            .dismiss_on_outside_pointer(false)
            .on_dismiss(move |cx| self.dismiss(cx));
        panel.track_anchor(anchor).overlay(list)
    }

    fn dismiss(self, cx: &mut Context<'_>) -> Result<()> {
        cx.set(self.preview, None)?;
        cx.set(self.open, false)
    }

    pub fn finish(self, cx: &mut Context<'_>) -> Result<()> {
        self.dismiss(cx)?;
        self.prepare(cx, Vec::new())?;
        cx.set(self.context, false)
    }

    fn select(self, app: App, cx: &mut Context<'_>, id: usize) -> Result<()> {
        if !cx
            .read(app.state)?
            .editor()
            .is_some_and(|e| e.layer_editable(id))
        {
            return Ok(());
        }
        cx.update_in_place(app.state, |s| {
            if let Some(e) = s.editor_mut() {
                super::select(e, id, false);
                e.reveal_layer(id);
            }
        })?;
        self.finish(cx)?;
        cx.focus(app.focus)
    }

    fn list(self, app: App, cx: &mut Context<'_>) -> Div {
        let count = self.hits.items(cx).expect("layer candidates").len();
        let scroll = ListScrollHandle::new();
        let reveal = scroll.clone();
        let c = app.colors;
        let list = uniform_list(count, px(ROW), move |i| {
            component(move |cx| self.item(app, cx, i))
        })
        .scroll_handle(&scroll)
        .w_full()
        .h_full();
        div()
            .relative()
            .w(px(238.))
            .h(px(12. + count.min(10) as f32 * ROW))
            .p(px(5.))
            .rounded(px(12.))
            .bg(alpha(c.panel, 222))
            .backdrop_blur(px(20.))
            .border(px(1.))
            .border_color(alpha(c.accent, 69))
            .focusable()
            .auto_focus()
            .on_blur(move |cx| self.dismiss(cx))
            .on_key_down(move |event, cx| {
                let current = *cx.read(self.preview)?;
                match event.key {
                    Key::ArrowDown | Key::ArrowUp | Key::Home | Key::End => {
                        let at = current.map(|(index, _)| index);
                        let index = match event.key {
                            Key::Home => 0,
                            Key::End => count - 1,
                            Key::ArrowUp => (at.unwrap_or(0) + count - 1) % count,
                            _ => (at.map_or(0, |i| i + 1)) % count,
                        };
                        let id = *cx.read(self.hits.item(index, cx)?)?;
                        cx.set(self.preview, Some((index, id)))?;
                        reveal.scroll_to(index, ScrollAlignment::Nearest);
                    }
                    Key::Enter => {
                        if let Some((_, id)) = current {
                            self.select(app, cx, id)?;
                        }
                    }
                    Key::Escape | Key::ArrowLeft => self.dismiss(cx)?,
                    _ => return Ok(()),
                }
                cx.prevent_default();
                Ok(())
            })
            .child(list)
            .when(count > 10, |panel| {
                panel.child(
                    ThemedScrollbar::for_list(&scroll)
                        .variant("thin")
                        .overlay_vertical(px(5.), px(5.), px(2.)),
                )
            })
    }

    fn item(self, app: App, cx: &mut Context<'_>, index: usize) -> Tooltip {
        let c = app.colors;
        let item = self.hits.item(index, cx).expect("layer candidate");
        let id = *cx.read(item).expect("candidate ID");
        let e = cx
            .read(app.state)
            .expect("workspace")
            .editor()
            .expect("canvas");
        let name = layers::label(e, id);
        let path = e
            .ancestors(id)
            .into_iter()
            .rev()
            .map(|a| layers::label(e, a))
            .collect::<Vec<_>>()
            .join(" / ");
        let details = if path.is_empty() {
            name.clone()
        } else {
            format!("{path} / {name}")
        };
        let locked = !e.layer_editable(id);
        let selected = e.is_selected(id);
        let symbol = layers::symbol(e, id);
        let mut body = row()
            .w_full()
            .h(px(ROW))
            .px(px(10.))
            .gap(px(10.))
            .rounded(px(6.))
            .text_color(if locked { c.muted } else { c.text })
            .bg(self.preview.map(move |focus| {
                if *focus == Some((index, id)) {
                    alpha(c.accent, 40)
                } else {
                    rgba(0)
                }
            }))
            .on_hover(move |over, cx| {
                if over || *cx.read(self.preview)? == Some((index, id)) {
                    cx.set(self.preview, over.then_some((index, id)))?;
                }
                Ok(())
            })
            .child(icon(symbol, 15.))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .items_stretch()
                    .child(text(name).text_size(px(12.)).truncate())
                    .when(!path.is_empty(), |el| {
                        el.child(text(path).text_size(px(10.)).text_color(c.muted).truncate())
                    }),
            );
        if locked || selected {
            body = body.child(icon(if locked { "lock" } else { "check" }, 13.));
        }
        if !locked {
            body = body
                .cursor_pointer()
                .on_click(move |cx| self.select(app, cx, id));
        }
        crate::ui::hint(details, body)
            .side(TooltipSide::Right)
            .show_delay(Duration::from_millis(900))
    }
}
