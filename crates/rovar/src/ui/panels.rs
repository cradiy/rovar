use super::{alpha, button, hint, icons, show};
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
    drawer: Option<Side>,
    compact: bool,
    assets: bool,
    pub pages_collapsed: bool,
    pub scope: Scope,
    pub prototype: bool,
    pub trigger: Trigger,
}

impl State {
    // Only the derived view changes with orientation. The tab keeps separate
    // preferences for its two persistent panels and its single compact drawer.
    fn layout(mut self, width: f32, mobile: bool) -> Self {
        self.widths.window_width = width;
        self.compact = mobile && width < 1040.;
        if self.compact {
            self.left_collapsed = self.drawer != Some(Side::Left);
            self.widths.right_collapsed = self.drawer != Some(Side::Right);
        }
        self
    }

    #[cfg(any(target_os = "android", test))]
    pub(crate) fn open_drawer(&self) -> Option<Side> {
        self.drawer.filter(|_| self.compact)
    }

    fn toggle(&mut self, side: Side, compact: bool) {
        if compact {
            self.drawer = (self.drawer != Some(side)).then_some(side);
        } else {
            match side {
                Side::Left => self.left_collapsed = !self.left_collapsed,
                Side::Right => self.widths.right_collapsed = !self.widths.right_collapsed,
            }
        }
    }

    fn width(&self, side: Side) -> f32 {
        if self.compact {
            self.widths
                .preferred(side)
                .min((self.widths.window_width - 96.).max(side.minimum()))
        } else {
            self.widths.width(side)
        }
    }

    fn insets(&self) -> (f32, f32) {
        if self.compact {
            let inset = |side| {
                if self.collapsed(side) {
                    74.
                } else {
                    self.width(side) + 28.
                }
            };
            (inset(Side::Left), inset(Side::Right))
        } else {
            self.widths.canvas_insets(self.left_collapsed, false)
        }
    }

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
    pub fn new(cx: &mut Context<'_>, state: Signal<Studio>, mobile: bool) -> (Self, ScrollHandle) {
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
                let mut view = tab.panels.clone().layout(*r.read(viewport_width)?, mobile);
                if let Some(drag) = r.read(resize)?.filter(|d| d.tab == tab.token) {
                    view.widths.set(drag.side, drag.width);
                }
                Ok(view)
            })
            .expect("panel layout");
        let insets = view.derived(cx, State::insets).expect("canvas insets");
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

    fn show_left(self, cx: &mut Context<'_>, visible: bool, scope: Option<Scope>) -> Result<()> {
        let compact = cx.read(self.panels.view)?.compact;
        self.update_panels(cx, |panels| {
            if compact {
                panels.drawer = Some(Side::Left);
            } else {
                panels.left_collapsed = false;
            }
            panels.assets = visible;
            if let Some(scope) = scope {
                panels.scope = scope;
            }
        })
    }

    pub fn show_assets(self, cx: &mut Context<'_>, visible: bool) -> Result<()> {
        self.show_left(cx, visible, None)
    }

    pub fn show_scope(self, cx: &mut Context<'_>, scope: Scope) -> Result<()> {
        self.show_left(cx, true, Some(scope))
    }

    pub fn toggle_panel(self, side: Side, cx: &mut Context<'_>) -> Result<()> {
        let compact = cx.read(self.panels.view)?.compact;
        self.update_panels(cx, |s| s.toggle(side, compact))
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
        .display(app.panels.view.map(|s| show(!s.compact)))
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
    let mut panel = surface(app, side).bottom(px(18.));
    if app.home.mobile() {
        let bottom = cx
            .derived(move |r| {
                let s = r.read(layout)?;
                let room = s.widths.window_width / 2. - s.width(side) - 14.;
                Ok(if !s.compact && room >= 226. {
                    18.
                } else if r.read(app.nodes)?.is_some() {
                    166.
                } else {
                    94.
                })
            })
            .expect("toolbar clearance");
        panel = panel.bottom(bottom.map(|v| px(*v)));
    }
    panel
        .display(layout.map(move |s| show(!s.collapsed(side))))
        .w(layout.map(move |s| px(s.width(side))))
        .child(handle(app, cx, side))
}

pub fn expand(app: App, cx: &mut Context<'_>, side: Side) -> Div {
    let touch = app.home.mobile();
    let (icon, label) = match side {
        Side::Left => (
            if touch {
                icons::LAYERS
            } else {
                icons::CHEVRONS_RIGHT
            },
            "expand-sidebar",
        ),
        Side::Right => (
            if touch {
                icons::SLIDERS_HORIZONTAL
            } else {
                icons::CHEVRONS_LEFT
            },
            "expand-properties",
        ),
    };
    let target = button(cx, app.colors, icon, if touch { 21. } else { 17. })
        .size(px(if touch { 44. } else { 28. }))
        .label(t(label))
        .rounded(px(8.))
        .on_click(move |cx| app.toggle_panel(side, cx));
    surface(app, side)
        .size(px(46.))
        .when(touch, |d| d.p(px(0.)).rounded(px(14.)))
        .display(app.panels.view.map(move |s| show(s.collapsed(side))))
        .child(hint(t(label), target))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn narrow_tablet_drawers_preserve_each_tabs_wide_panel_choices() {
        let mut tab = State::default();
        let narrow = tab.clone().layout(800., true);
        assert!(narrow.collapsed(Side::Left) && narrow.collapsed(Side::Right));
        tab.toggle(Side::Left, false);
        tab.toggle(Side::Left, true);
        let layers = tab.clone().layout(800., true);
        assert!(!layers.collapsed(Side::Left) && layers.collapsed(Side::Right));
        assert_eq!(layers.insets(), (308., 74.));
        tab.toggle(Side::Right, true);
        let inspector = tab.clone().layout(800., true);
        assert!(inspector.collapsed(Side::Left) && !inspector.collapsed(Side::Right));
        tab.toggle(Side::Right, true);
        assert!(tab.clone().layout(800., true).open_drawer().is_none());
        let wide = tab.layout(1280., true);
        assert!(wide.collapsed(Side::Left) && !wide.collapsed(Side::Right));
        let desktop = State::default().layout(840., false);
        assert!(!desktop.collapsed(Side::Left) && !desktop.collapsed(Side::Right));
    }
}
