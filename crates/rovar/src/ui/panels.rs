use super::{alpha, button, hint, show};
use crate::{
    app::{App, Studio},
    assets::Scope,
};
use anyhow::Result;
use rovar_core::{
    panels::{Panels, Side},
    presentation::Trigger,
};
use rovar_i18n::t;
use solor::{
    Context, Div, ScrollHandle, Signal, Styled, div, layout::Origin, pointer::PointerId, px, rgba,
    style::Cursor,
};
use std::cell::{Cell, RefCell};
use uuid::Uuid;

// Restore mounted controls without notifying the canvas on each scroll or keystroke.
#[derive(Default)]
pub struct Cache {
    pub layer_offset: Cell<f64>,
    pub inspector_offset: Cell<Origin>,
    pub asset_search: RefCell<String>,
}

#[derive(Clone, Default, PartialEq)]
pub struct State {
    widths: Panels,
    left_collapsed: bool,
    assets: bool,
    pub pages_collapsed: bool,
    pub scope: Scope,
    pub prototype: bool,
    pub trigger: Trigger,
}

impl State {
    pub fn collapsed(&self, side: Side) -> bool {
        match side {
            Side::Left => self.left_collapsed,
            Side::Right => self.widths.right_collapsed,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Resize {
    tab: Uuid,
    pointer: PointerId,
    side: Side,
    start: f32,
    displayed: f32,
    limit: f32,
    width: f32,
}

#[derive(Clone, Copy)]
pub struct Controls {
    pub viewport_width: Signal<f32>,
    pub viewport_height: Signal<f32>,
    pub view: Signal<State>,
    resize: Signal<Option<Resize>>,
    pub resizing: Signal<bool>,
    pub insets: Signal<(f32, f32)>,
    pub assets: Signal<bool>,
}

impl Controls {
    pub fn new(cx: &mut Context<'_>, state: Signal<Studio>) -> (Self, ScrollHandle) {
        let (viewport, metrics) = ScrollHandle::with_metrics_signal(cx);
        let viewport_width = metrics
            .derived(cx, |m| m.map_or(1200., |v| v.viewport.width.get()))
            .expect("window width");
        let viewport_height = metrics
            .derived(cx, |m| m.map_or(800., |v| v.viewport.height.get()))
            .expect("window height");
        let resize = cx.signal(None::<Resize>);
        let view = cx
            .derived(move |r| {
                let Some(tab) = r.read(state)?.tab() else {
                    return Ok(State::default());
                };
                let mut view = tab.panels.clone();
                if let Some(metrics) = r.read(metrics)? {
                    view.widths.window_width = metrics.viewport.width.get();
                }
                if let Some(drag) = r.read(resize)?.filter(|d| d.tab == tab.token) {
                    view.widths.set(drag.side, drag.width);
                }
                Ok(view)
            })
            .expect("panel layout");
        let insets = view
            .derived(cx, |s| s.widths.canvas_insets(s.left_collapsed, false))
            .expect("canvas insets");
        let assets = view
            .derived(cx, |s| !s.left_collapsed && s.assets)
            .expect("asset panel visibility");
        let resizing = resize.derived(cx, Option::is_some).expect("panel resize");
        (
            Self {
                viewport_width,
                viewport_height,
                view,
                resize,
                resizing,
                insets,
                assets,
            },
            viewport,
        )
    }

    pub fn cancel(self, cx: &mut Context<'_>) -> Result<bool> {
        if cx.read(self.resize)?.is_none() {
            return Ok(false);
        }
        cx.set(self.resize, None)?;
        Ok(true)
    }
}

impl App {
    pub fn update_panels(
        self,
        cx: &mut Context<'_>,
        update: impl FnOnce(&mut State),
    ) -> Result<()> {
        cx.update_in_place(self.state, |s| {
            if let Some(tab) = s.active.and_then(|i| s.tabs.get_mut(i)) {
                update(&mut tab.panels);
            }
        })
    }

    pub fn show_assets(self, cx: &mut Context<'_>, visible: bool) -> Result<()> {
        self.update_panels(cx, |panels| {
            panels.left_collapsed = false;
            panels.assets = visible;
        })
    }

    pub fn show_scope(self, cx: &mut Context<'_>, scope: Scope) -> Result<()> {
        self.update_panels(cx, |s| {
            s.left_collapsed = false;
            s.assets = true;
            s.scope = scope;
        })
    }

    pub fn toggle_panel(self, side: Side, cx: &mut Context<'_>) -> Result<()> {
        self.update_panels(cx, |s| match side {
            Side::Left => s.left_collapsed = !s.left_collapsed,
            Side::Right => s.widths.right_collapsed = !s.widths.right_collapsed,
        })
    }
}

fn handle(app: App, cx: &mut Context<'_>, side: Side) -> Div {
    let hover = cx.signal(false);
    let resize = app.panels.resize;
    let active = cx
        .derived(move |r| Ok(*r.read(hover)? || r.read(resize)?.is_some_and(|d| d.side == side)))
        .expect("panel handle");
    div()
        .absolute()
        .top(px(16.))
        .bottom(px(16.))
        .w(px(6.))
        .when(side == Side::Left, |d| d.right(px(0.)))
        .when(side == Side::Right, |d| d.left(px(0.)))
        .rounded(px(3.))
        .cursor(Cursor::EwResize)
        .on_hover(move |over, cx| cx.set(hover, over))
        .bg(active.map(move |v| {
            if *v {
                alpha(app.colors.accent, 46)
            } else {
                rgba(0)
            }
        }))
        .on_pointer_down(move |event, cx| {
            let s = cx.read(app.state)?;
            if !event.is_primary_action() || s.gesture.drag.is_some() || app.sidebar_dragging(cx)? {
                return Ok(());
            }
            let Some(tab) = s.tab() else { return Ok(()) };
            let panels = &cx.read(app.panels.view)?.widths;
            let other = match side {
                Side::Left if panels.right_collapsed => 46.,
                Side::Left => panels.width(Side::Right),
                Side::Right => panels.width(Side::Left),
            };
            let displayed = panels.width(side);
            let drag = Resize {
                tab: tab.token,
                pointer: event.pointer_id(),
                side,
                start: event.sample.position.x.get(),
                displayed,
                limit: panels.limit(side, other),
                width: displayed,
            };
            cx.focus(app.focus)?;
            cx.capture_pointer();
            cx.set(resize, Some(drag))
        })
        .on_pointer_move(move |event, cx| {
            if let Some(mut d) = cx.read(resize)?.filter(|d| d.pointer == event.pointer_id()) {
                let dx = event.sample.position.x.get() - d.start;
                d.width = (d.displayed + if side == Side::Left { dx } else { -dx })
                    .clamp(side.minimum(), d.limit);
                cx.set(resize, Some(d))?;
            }
            Ok(())
        })
        .on_pointer_up(move |event, cx| {
            if event.is_primary_action()
                && let Some(d) = cx.read(resize)?.filter(|d| d.pointer == event.pointer_id())
            {
                cx.set(resize, None)?;
                if d.width != d.displayed
                    && cx.read(app.state)?.tab().is_some_and(|t| t.token == d.tab)
                {
                    app.update_panels(cx, |s| s.widths.set(d.side, d.width))?;
                }
            }
            Ok(())
        })
        .on_pointer_cancel(move |pointer, cx| {
            if cx.read(resize)?.is_some_and(|d| d.pointer == pointer) {
                cx.set(resize, None)?;
            }
            Ok(())
        })
}

fn surface(app: App, side: Side) -> Div {
    let c = app.colors;
    div()
        .absolute()
        .top(px(14.))
        .when(side == Side::Left, |d| d.left(px(14.)))
        .when(side == Side::Right, |d| d.right(px(14.)))
        .items_stretch()
        .border(px(1.))
        .border_color(alpha(c.text, 31))
        .shadow(super::floating_shadow())
        .rounded(px(20.))
        .p(px(8.))
        .bg(alpha(c.panel, 245))
        .backdrop_blur(px(32.))
        .overflow_hidden()
        .on_pointer_down(|_, _| Ok(()))
        .on_scroll(|_, _| Ok(()))
}

pub fn sidebar(app: App, cx: &mut Context<'_>, side: Side) -> Div {
    let layout = app.panels.view;
    surface(app, side)
        .bottom(px(18.))
        .display(layout.map(move |s| show(!s.collapsed(side))))
        .w(layout.map(move |s| px(s.widths.width(side))))
        .child(handle(app, cx, side))
}

pub fn expand(app: App, cx: &mut Context<'_>, side: Side) -> Div {
    let (icon, label) = match side {
        Side::Left => ("chevrons-right", "expand-sidebar"),
        Side::Right => ("chevrons-left", "expand-properties"),
    };
    let target = button(cx, app.colors, icon, 17.)
        .size(px(28.))
        .rounded(px(8.))
        .on_click(move |cx| app.toggle_panel(side, cx));
    surface(app, side)
        .size(px(46.))
        .display(app.panels.view.map(move |s| show(s.collapsed(side))))
        .child(hint(t(label), target))
}
