//! System Back inside the workspace. Solor owns the IME, overlays and stacked pages.
use super::{App, comparison};
use crate::{canvas, home, present, ui};
use anyhow::Result;
use rovar_core::{presentation::scroll::State, tools::Tool};
use solor::{
    BackEdge, BackEvent, Context, Div, NavigationAction, SnapshotTransition,
    SnapshotTransitionSpec, Styled, component, div, px, snapshot_transition,
};
use solor_platform::{AppLifecycle, SystemBarAppearance, WindowHandle};
use std::{cell::Cell, time::Duration};

pub(super) fn observe_lifecycle(cx: &mut Context<'_>, tx: async_channel::Sender<super::Request>) {
    match solor_platform::observe_app_lifecycle(move |phase| {
        log::info!("Android app {phase:?}");
        if phase == AppLifecycle::Background {
            let _ = tx.try_send(super::Request::Flush);
            log::logger().flush();
        }
    }) {
        Ok(subscription) => subscription.bind_to(cx),
        Err(error) => log::warn!("Could not observe Android lifecycle: {error}"),
    }
}

pub(super) fn safe_area(
    app: App,
    cx: &mut Context<'_>,
    window: &WindowHandle,
    theme: super::appearance::Theme,
    content: Div,
) -> impl solor::IntoElement {
    let insets = cx.signal(window.insets().unwrap_or_default());
    let bars = cx
        .derived(move |r| {
            let safe = r.read(insets)?.safe_area;
            let width = *r.read(app.panels.viewport_width)? + (safe.left + safe.right).get();
            let height = *r.read(app.panels.viewport_height)? + (safe.top + safe.bottom).get();
            Ok(r.read(theme.current)?
                .system_bars(*r.read(theme.progress)?, width, height))
        })
        .expect("theme system bars");
    let display = window.clone();
    let update = move |&icons: &SystemBarAppearance| {
        if let Err(error) = display.set_system_bar_appearance(icons) {
            log::warn!("Could not set Android system bar appearance: {error}");
        }
    };
    update(cx.read(bars).expect("system bars"));
    cx.subscribe(bars, update).expect("system bar changes");
    let (tx, rx) = async_channel::bounded(1);
    window
        .observe_insets(move |value| {
            let _ = tx.force_send(value);
        })
        .bind_to(cx);
    cx.spawn(move |cx| async move {
        while let Ok(value) = rx.recv().await {
            cx.set(insets, value)?;
        }
        Ok(())
    })
    .detach();
    let phone = app.home.is_phone();
    let page = cx
        .derived(move |r| {
            let i = *r.read(insets)?;
            // The library handles search and dialogs locally. In the tablet
            // editor the smaller viewport still reveals the active text caret.
            let local_ime = phone
                || (i.ime.bottom > px(0.)
                    && r.read(app.state)?.tab().is_none()
                    && !app.settings_open(r)?);
            Ok(super::insets::page(i, local_ime))
        })
        .expect("page insets");
    solor_widgets::provide_window_insets(
        insets,
        div()
            .w_full()
            .h_full()
            .bg(if phone {
                app.colors.panel
            } else {
                app.colors.workspace
            })
            .pt(page.map(|i| i.top))
            .pr(page.map(|i| i.right))
            .pb(page.map(|i| i.bottom))
            .pl(page.map(|i| i.left))
            .child(content),
    )
}

pub(super) fn slide(window: &WindowHandle, action: NavigationAction) -> SnapshotTransitionSpec {
    let mut spec = solor_effects::page_slide_with_radius(action, px(24.));
    spec.duration = spec.duration.mul_f32(window.animation_scale());
    spec
}

struct Workspace {
    app: App,
    window: WindowHandle,
    player: SnapshotTransition,
    motion: SnapshotTransition,
    gesture: Cell<Option<Swipe>>,
    rollback: Cell<Option<Swipe>>,
}

pub(crate) enum Preview {
    Home,
    Editor,
    Frame(usize, Box<State>),
}

// Keep the editor mounted during a swipe. A successful return reuses the
// previewed library, while cancelling restores the same editor attachment.
pub(super) fn documents(app: App, cx: &mut Context<'_>, document: Div) -> Div {
    let home = cx
        .derived(move |r| {
            Ok(r.read(app.state)?.tab().is_none()
                || matches!(r.read(app.preview)?, Some(Preview::Home)))
        })
        .expect("library visibility");
    div()
        .flex_1()
        .min_h(px(0.))
        .bg(app.colors.workspace)
        .items_stretch()
        .child_when(home, move || component(move |cx| home::view(app, cx)))
        .child(
            document
                .flex_1()
                .min_h(px(0.))
                .items_stretch()
                .display(home.map(|v| ui::show(!v))),
        )
}

#[derive(Clone, Copy, PartialEq)]
enum Target {
    Loading,
    Player(present::Back),
    Sidebar,
    Menu,
    Scrub,
    Search,
    Library(home::Section),
    Input,
    Drawer(rovar_core::panels::Side),
    Crop,
    Tool,
    Comparison,
    Selection,
    Home(uuid::Uuid),
}

impl Target {
    fn current(app: App, cx: &Context<'_>) -> Result<Option<Self>> {
        let s = cx.read(app.state)?;
        let g = &s.gesture;
        let target = if cx.read(app.home.launch)?.is_some() {
            Self::Loading
        } else if let Some(p) = cx.read(app.player)? {
            Self::Player(p.back())
        } else if app.sidebar_dragging(cx)? {
            Self::Sidebar
        } else if cx.read(app.menu)?.is_some() {
            Self::Menu
        } else if s.scrub.is_some() {
            Self::Scrub
        } else if s.tab().is_none() && cx.read(app.home.settings_origin)?.is_some() {
            Self::Library(*cx.read(app.home.section)?)
        } else if s.tab().is_none()
            && (*cx.read(app.home.searching)? || !cx.read(app.home.query)?.text().is_empty())
        {
            Self::Search
        } else if s.tab().is_none() && *cx.read(app.home.section)? != app.home.initial() {
            Self::Library(*cx.read(app.home.section)?)
        } else if *cx.read(app.typing)? || g.text.is_some() || g.inline.is_some() {
            Self::Input
        } else if app.home.is_phone() {
            return Ok(s.tab().map(|tab| Self::Home(tab.token)));
        } else if g.crop.is_some() {
            Self::Crop
        } else if let Some(side) = cx.read(app.panels.view)?.open_drawer() {
            Self::Drawer(side)
        } else if s.comparison.is_some() && g.idle() {
            Self::Comparison
        } else if !g.idle()
            || s.editor()
                .is_some_and(|e| e.vector_edit.is_some() || e.tools.active(false) != Tool::Move)
        {
            Self::Tool
        } else if s
            .editor()
            .or_else(|| s.review_editor())
            .is_some_and(|e| e.single_selection().is_some() || !e.multi_selection.is_empty())
        {
            Self::Selection
        } else {
            return Ok(s.tab().map(|tab| Self::Home(tab.token)));
        };
        Ok(Some(target))
    }

    fn commit(self, app: App, cx: &mut Context<'_>, player: &SnapshotTransition) -> Result<()> {
        match self {
            Self::Player(back) => back.commit(app, cx, player),
            Self::Sidebar => app.cancel_sidebar_drag(cx).map(|_| ()),
            Self::Menu => {
                app.paint.cancel(app, cx)?;
                app.paint.dismiss(app, cx)
            }
            Self::Scrub => {
                app.paint.cancel(app, cx)?;
                app.paint.sync(app, cx)
            }
            Self::Loading => cx.set(app.home.launch, None),
            Self::Search | Self::Library(_) => app.home.back(app, cx).map(|_| ()),
            Self::Input => cx.focus(app.focus),
            Self::Drawer(side) => app.toggle_panel(side, cx),
            Self::Crop => canvas::crop::finish(app, cx, false),
            Self::Tool => canvas::escape(app, cx),
            Self::Comparison => comparison::back(app, cx),
            Self::Selection => cx.update_in_place(app.state, |s| {
                if let Some(e) = s.editor_mut() {
                    e.select_layer(None);
                } else if let Some(e) = s.review_editor_mut() {
                    e.select_layer(None);
                }
            }),
            Self::Home(_) if app.home.is_phone() => app.close_current(cx, false),
            Self::Home(_) => {
                app.save(cx)?;
                app.select_tab(cx, None)
            }
        }
    }

    fn preview(self, app: App, cx: &Context<'_>) -> Result<Option<Preview>> {
        Ok(match self {
            Self::Home(_) => Some(Preview::Home),
            Self::Player(present::Back::Editor) => Some(Preview::Editor),
            Self::Player(_) => cx
                .read(app.player)?
                .as_ref()
                .and_then(present::Player::preview_back)
                .map(|(id, scroll)| Preview::Frame(id, Box::new(scroll))),
            _ => None,
        })
    }
}

#[derive(Clone, Copy)]
struct Swipe {
    target: Target,
    duration: Duration,
    start: f32,
    limit: f32,
}

pub(super) fn bind(
    app: App,
    cx: &mut Context<'_>,
    window: &WindowHandle,
    player: SnapshotTransition,
    root: Div,
) -> Div {
    if !app.home.is_phone() {
        observe_tablet_size(app, cx, window);
    }
    // Exiting playback (including a remote exit) also restores the system bars.
    let fullscreen = app
        .player
        .derived(cx, |p| p.as_ref().is_some_and(|p| p.fullscreen))
        .expect("presentation mode");
    let display = window.clone();
    cx.subscribe(fullscreen, move |&active| {
        if let Err(error) = display.set_fullscreen(active) {
            log::warn!("Could not update presentation fullscreen mode: {error}");
        }
    })
    .expect("presentation system bars");
    // Autofocused inputs don't receive a tap on the text field. Request the
    // IME only on entry so Back can hide it without ending the edit.
    let keyboard = window.clone();
    cx.subscribe(app.typing, move |&focused| {
        if focused && let Err(error) = keyboard.set_soft_keyboard_visible(true) {
            log::warn!("Could not show the keyboard for text input: {error}");
        }
    })
    .expect("Android keyboard request");
    let enabled = cx
        .derived(move |r| {
            Ok(!app.settings_open(r)?
                && (r.read(app.state)?.tab().is_some()
                    || r.read(app.player)?.is_some()
                    || r.read(app.home.launch)?.is_some()
                    || r.read(app.home.settings_origin)?.is_some()
                    || *r.read(app.typing)?
                    || *r.read(app.home.searching)?
                    || !r.read(app.home.query)?.text().is_empty()
                    || *r.read(app.home.section)? != app.home.initial()
                    || r.read(app.menu)?.is_some()))
        })
        .expect("workspace back");
    let motion = SnapshotTransition::new(cx);
    let workspace = Workspace {
        app,
        window: window.clone(),
        player,
        motion: motion.clone(),
        gesture: Cell::new(None),
        rollback: Cell::new(None),
    };
    snapshot_transition(motion.clone(), root.inert(motion.active_signal()))
        .flex_1()
        .min_h(px(0.))
        .on_back(enabled, move |event, cx| workspace.handle(event, cx))
}

pub(super) fn editor_surface(app: App, cx: &mut Context<'_>, surface: Div) -> Div {
    let insets = solor_widgets::resolve_window_insets(cx, None);
    let cover = cx
        .derived(move |r| {
            let overlap = super::insets::keyboard_overlap(r.read(insets)?);
            if overlap > px(0.) {
                let g = &r.read(app.state)?.gesture;
                if g.text.is_some() || g.inline.is_some() {
                    return Ok(overlap);
                }
            }
            Ok(px(0.))
        })
        .expect("canvas keyboard overlap");
    // Let Solor reveal the focused caret in the temporarily smaller viewport.
    // This scroll offset is independent of document pan and collapses on Back.
    div()
        .absolute()
        .inset(px(0.))
        .overflow_y_scroll()
        .child(surface.bottom(cover.map(|d| px(0.) - *d)))
}

fn observe_tablet_size(app: App, cx: &mut Context<'_>, window: &WindowHandle) {
    use rovar_core::geometry::point;

    let workspace = cx
        .derived(move |r| {
            let size = point(
                *r.read(app.panels.viewport_width)?,
                *r.read(app.panels.viewport_height)?,
            );
            let ready = r.read(app.state)?.tab().filter(|t| t.editor().is_some());
            Ok(ready.map(|tab| (tab.token, size)))
        })
        .expect("tablet workspace size");
    let (tx, rx) = async_channel::bounded(1);
    let window = window.clone();
    cx.subscribe(workspace, move |&ready| {
        let Some((token, size)) = ready else {
            return;
        };
        // The IME temporarily occludes the workspace. Keep the last unobscured
        // measurement so opening a keyboard doesn't move the drawing.
        if size.x > 0.
            && size.y > 0.
            && !window
                .insets()
                .is_some_and(|i| i.ime.bottom > i.safe_area.bottom)
        {
            let _ = tx.force_send((token, size));
        }
    })
    .expect("tablet resize");
    cx.spawn(move |cx| async move {
        while let Ok((token, size)) = rx.recv().await {
            let insets = cx.read(app.panels.insets, |i| *i)?;
            cx.update_in_place(app.state, |s| {
                if s.tab().is_some_and(|tab| tab.token == token)
                    && let Some(editor) = s.editor_mut()
                {
                    let canvas = point(size.x, size.y - crate::chrome::HEIGHT);
                    editor.frame_new_pages(canvas, insets);
                    if editor.resize_page_views(size) {
                        s.schedule_save();
                    }
                }
            })?;
        }
        Ok(())
    })
    .detach();
}

impl Workspace {
    fn start(&self, target: Target, edge: Option<BackEdge>, cx: &mut Context<'_>) -> Result<Swipe> {
        let mut swipe = Swipe {
            target,
            duration: Duration::ZERO,
            start: 0.,
            limit: 1.,
        };
        let Some(edge) = edge.filter(|_| self.window.animation_scale() > 0.) else {
            return Ok(swipe);
        };
        let Some(preview) = target.preview(self.app, cx)? else {
            return Ok(swipe);
        };
        let spec = if matches!(target, Target::Player(present::Back::Overlay(_))) {
            solor_effects::CrossFade::new()
                .duration(Duration::from_millis(180).mul_f32(self.window.animation_scale()))
                .into_spec()
        } else {
            // Solor's right-edge preset reserves the second half for the final fade.
            if edge == BackEdge::Right {
                swipe.limit = 0.5;
            }
            slide(
                &self.window,
                NavigationAction::Pop {
                    edge: Some(edge),
                    interactive: true,
                },
            )
        };
        swipe.duration = spec.duration;
        let destination = self.app.preview;
        self.motion.start_interactive(cx, spec, move |cx| {
            cx.update_in_place(destination, |p| *p = Some(preview))
        })?;
        Ok(swipe)
    }

    fn handle(&self, event: BackEvent, cx: &mut Context<'_>) -> Result<()> {
        let motion = &self.motion;
        match event {
            BackEvent::Started { edge } => {
                let Some(target) = Target::current(self.app, cx)? else {
                    return Ok(());
                };
                // During rollback the live subtree is already the destination.
                // Reuse the outgoing snapshot and its original progress range.
                if let Some(mut swipe) = self.gesture.take().or(self.rollback.take())
                    && motion.is_active()
                    && cx.read(self.app.preview)?.is_some()
                    && swipe.target == target
                {
                    swipe.start = *cx.read(motion.progress_signal())?;
                    motion.set_progress(cx, swipe.start)?;
                    self.gesture.set(Some(swipe));
                } else {
                    self.gesture.set(Some(self.start(target, edge, cx)?));
                }
            }
            BackEvent::Progress { progress } => {
                if let Some(swipe) = self.gesture.get().filter(|s| !s.duration.is_zero()) {
                    motion
                        .set_progress(cx, swipe.start + (swipe.limit - swipe.start) * progress)?;
                }
            }
            BackEvent::Committed | BackEvent::Cancelled => {
                let preview = self.app.preview;
                let reset = move |cx: &mut Context<'_>| cx.update_in_place(preview, |p| *p = None);
                let swipe = self.gesture.take();
                let animated = swipe.filter(|s| !s.duration.is_zero());
                // A hardware button may commit without a preceding Started.
                // A swipe must never transfer to a newly exposed target.
                if event == BackEvent::Committed
                    && let Some(target) = Target::current(self.app, cx)?
                    && swipe.is_none_or(|s| s.target == target)
                {
                    target.commit(self.app, cx, &self.player)?;
                    if let Some(swipe) = animated
                        && cx.read(preview)?.is_some()
                    {
                        let remaining = 1. - *cx.read(motion.progress_signal())?;
                        reset(cx)?;
                        motion.finish(cx, swipe.duration.mul_f32(remaining))?;
                    } else if animated.is_some() || motion.is_active() {
                        // A deferred capture would install a preview after the real navigation.
                        motion.cancel(cx)?;
                        reset(cx)?;
                    }
                } else if let Some(swipe) = animated {
                    let progress = *cx.read(motion.progress_signal())?;
                    self.rollback.set(Some(swipe));
                    motion.revert(cx, swipe.duration.mul_f32(progress), reset)?;
                }
            }
        }
        Ok(())
    }
}
