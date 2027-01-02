#[cfg(target_os = "android")]
mod android;
#[cfg(any(unix, windows))]
pub(crate) mod exit;
mod transition;
#[cfg(target_os = "android")]
pub(crate) use android::Back;

use crate::{
    app::App,
    canvas::{self, render},
    document::{Asset, Canvas, Tab},
    home::frames::Board,
    ui::{button, center, icon, icons, row},
};
use anyhow::Result;
use rovar_core::{
    document::Document,
    geometry::{Point, Rect, point},
    presentation::{
        Action, HoverExit, OverlaySettings, SceneChanges, Transition, Trigger,
        scroll::{HoverRegion, Press, State},
    },
    session::Recent,
    viewport::{self, Viewport},
};
use rovar_i18n::t;
use solor::{
    Context, Div, SharedString, SnapshotTransition, Styled, div,
    layout::{Origin, Size},
    pointer::PointerId,
    px, snapshot_transition,
    style::Cursor,
    text,
};
use std::{cell::Cell, collections::HashMap, rc::Rc};

#[derive(Clone, Copy, PartialEq)]
struct Overlay {
    id: usize,
    settings: OverlaySettings,
    transition: Transition,
}

struct Hover {
    region: HoverRegion,
    view: Viewport,
    root: usize,
    exit: HoverExit,
    transition: Transition,
    saved: Option<Snapshot>,
}

struct Snapshot {
    changes: Option<SceneChanges<Asset>>,
    frame: usize,
    history: Vec<usize>,
    overlay: Option<Overlay>,
    offsets: HashMap<usize, Point>,
    media: crate::media::Saved,
}

pub struct Player {
    #[cfg(any(unix, windows))]
    pub(crate) session: exit::Session,
    launch: Option<Launch>,
    shaper: solor::TextShaper,
    editor: Canvas,
    frame: usize,
    history: Vec<usize>,
    overlay: Option<Overlay>,
    size: Cell<Size>,
    pub(crate) fullscreen: bool,
    scroll: State,
    press: Option<(PointerId, Press<Asset>)>,
    hover: Option<Hover>,
    paragraphs: canvas::Cache,
    playback: crate::media::Playback,
}

#[derive(Clone)]
pub(crate) struct Launch {
    file: Recent,
    board: Option<Board>,
}

impl PartialEq for Launch {
    fn eq(&self, other: &Self) -> bool {
        self.file.path == other.file.path && self.board == other.board
    }
}

impl App {
    pub(crate) fn play_from_home(
        self,
        cx: &mut Context<'_>,
        file: Recent,
        board: Option<Board>,
    ) -> Result<()> {
        cx.focus(self.focus)?;
        cx.set(self.menu, None)?;
        cx.set(self.home.launch, Some(Launch { file, board }))
    }
}

impl Launch {
    // Play without opening an editor tab. If a project is already open, use
    // its live canvas so a preview includes changes still waiting to save.
    pub(crate) fn load(self, app: App, cx: &mut Context<'_>) -> Div {
        let shaper = cx.text_shaper();
        cx.spawn(move |cx| async move {
            let result = async {
                let (directory, local, playback, loaded) = cx.read(app.state, |s| {
                    (
                        s.library.directory.clone(),
                        s.library.servers.is_local(&self.file.path),
                        s.playback.separate(),
                        s.tabs
                            .iter()
                            .any(|tab| tab.file.path == self.file.path && tab.editor().is_some()),
                    )
                })?;
                let opened = if loaded {
                    None
                } else {
                    Some(Tab::open(self.file.clone(), &directory, local).await?)
                };
                let player = cx.read(app.state, |s| {
                    let tab = opened
                        .as_ref()
                        .or_else(|| s.tabs.iter().find(|t| t.file.path == self.file.path))
                        .ok_or_else(|| anyhow::anyhow!("{}", t("folder-missing")))?;
                    Player::prepare(tab, shaper, playback, Some(self.clone()), None)
                })??;
                player.ok_or_else(|| anyhow::anyhow!("{}", t("home-no-frames")))
            }
            .await;
            if !cx.read(app.home.launch, |pending| pending.as_ref() == Some(&self))? {
                return Ok(());
            }
            match result {
                Ok(player) => cx.update_in_place(app.player, |p| {
                    #[cfg(any(unix, windows))]
                    let player = {
                        let mut player = player;
                        if let Some(current) = p.as_ref().filter(|p| p.launch == player.launch) {
                            player.session = current.session.clone();
                        }
                        player
                    };
                    *p = Some(player);
                })?,
                Err(error) => cx.set(app.error, format!("{error:#}"))?,
            }
            cx.set(app.home.launch, None)
        });
        div()
            .absolute()
            .inset(px(0.))
            .items_stretch()
            .bg(app.colors.workspace)
            .child(crate::ui::loading(app.colors, cx))
            .child(
                button(cx, app.colors, icons::X, 18.)
                    .absolute()
                    .top(px(14.))
                    .right(px(14.))
                    .on_click(move |cx| cx.set(app.home.launch, None)),
            )
    }
}

pub fn start(app: App, cx: &mut Context<'_>) -> Result<()> {
    if let Some(launch) = cx.read(app.player)?.as_ref().and_then(|p| p.launch.clone()) {
        return app.play_from_home(cx, launch.file, launch.board);
    }
    let Some(tab) = cx.read(app.state)?.tab().filter(|tab| !tab.deleted) else {
        return Ok(());
    };
    let playback = cx.read(app.state)?.playback.separate();
    let Some(player) = Player::prepare(
        tab,
        cx.text_shaper(),
        playback,
        None,
        cx.read(app.player)?.as_ref(),
    )?
    else {
        return Ok(());
    };
    cx.update_in_place(app.state, |s| s.playback.clear())?;
    cx.set(app.menu, None)?;
    cx.focus(app.focus)?;
    cx.update_in_place(app.player, |p| *p = Some(player))
}

impl Player {
    fn prepare(
        tab: &Tab,
        shaper: solor::TextShaper,
        playback: crate::media::Playback,
        launch: Option<Launch>,
        _current: Option<&Self>,
    ) -> Result<Option<Self>> {
        let Some(editor) = tab.editor() else {
            return Ok(None);
        };
        #[cfg(any(unix, windows))]
        let session = exit::Session::start(tab.token, _current.map(|p| &p.session));
        let requested = launch.as_ref().and_then(|l| l.board.as_ref());
        let visible = |id: &usize| editor.board_by_id(*id).is_some_and(|b| !b.layer.hidden);
        let default_frame = || {
            editor
                .hierarchy
                .start
                .filter(visible)
                .or_else(|| editor.selected.filter(visible))
                .or_else(|| editor.scene_index().order.iter().copied().find(visible))
        };
        let (frame, parked) = if let Some(board) = requested {
            let Some(index) = editor.pages.index(&board.page) else {
                return Ok(None);
            };
            (
                board.id,
                (board.page != editor.pages.active).then_some(index),
            )
        } else if let Some(frame) = default_frame() {
            (frame, None)
        } else if launch.is_some() {
            // A project can open on a blank page with playable frames on other pages.
            let Some(target) =
                editor
                    .pages
                    .entries
                    .iter()
                    .enumerate()
                    .find_map(|(index, entry)| {
                        let page = &entry.page;
                        if page.id == editor.pages.active {
                            return None;
                        }
                        let start = page.hierarchy.start.filter(|&id| {
                            page.boards.iter().any(|b| b.id == id && !b.layer.hidden)
                        });
                        let id = start.or_else(|| {
                            page.boards.iter().find(|b| !b.layer.hidden).map(|b| b.id)
                        })?;
                        Some((id, Some(index)))
                    })
            else {
                return Ok(None);
            };
            target
        } else {
            return Ok(None);
        };
        let mut page = if let Some(index) = parked {
            let mut page = editor.pages.entries[index].page.clone();
            rovar_core::auto_layout::resolve_page(&mut page, canvas::measure(&shaper))?;
            page
        } else {
            editor.resolved_page(canvas::measure(&shaper))?
        };
        if !page.boards.iter().any(|b| b.id == frame && !b.layer.hidden) {
            return Ok(None);
        }
        for binding in page.hierarchy.components.values_mut() {
            binding.master = false;
        }
        let (_, mut clone) = Canvas::open_document(Document::single(page));
        clone.pages.components = editor.pages.components.clone();
        clone.pages.component_sets = editor.pages.component_sets.clone();
        let mut player = Player {
            #[cfg(any(unix, windows))]
            session,
            launch,
            playback,
            shaper,
            editor: clone,
            frame,
            overlay: None,
            history: Vec::new(),
            scroll: State::default(),
            size: Cell::default(),
            fullscreen: false,
            press: None,
            hover: None,
            paragraphs: Default::default(),
        };
        player.refresh();
        Ok(Some(player))
    }
}
fn stop(app: App, cx: &mut Context<'_>, motion: &SnapshotTransition) -> Result<()> {
    motion.cancel(cx)?;
    cx.set(app.home.launch, None)?;
    cx.update_in_place(app.player, |p| *p = None)?;
    cx.focus(app.focus)
}

pub fn escape(app: App, cx: &mut Context<'_>, motion: &SnapshotTransition) -> Result<()> {
    if let Some(overlay) = cx.read(app.player)?.as_ref().and_then(|p| p.overlay) {
        animate(app, cx, motion, overlay.transition, Player::close_overlay)
    } else {
        #[cfg(target_os = "android")]
        if cx.read(app.player)?.as_ref().is_some_and(|p| p.fullscreen) {
            return Back::Controls.commit(app, cx, motion);
        }
        stop(app, cx, motion)
    }
}

fn fit(rect: Rect, size: Size, fullscreen: bool) -> Viewport {
    let (w, h) = (size.width.get(), size.height.get());
    let mut view = if fullscreen {
        Viewport::fit_board(rect, w, h)
    } else {
        Viewport::presentation(rect, w, h)
    };
    view.pan += point(w - rect.width * view.zoom, h - rect.height * view.zoom) * 0.5;
    view
}

impl Player {
    fn close_overlay(&mut self) -> Result<()> {
        self.hover = None;
        self.press = None;
        self.overlay = None;
        self.refresh();
        Ok(())
    }

    fn previous(&mut self) -> Result<()> {
        self.hover = None;
        self.press = None;
        self.perform(self.frame, Action::Back, Transition::Instant)
    }

    fn root(&self) -> usize {
        self.overlay.map_or(self.frame, |v| v.id)
    }
    fn refresh(&mut self) {
        self.scroll.active = true;
        self.scroll
            .refresh(&self.editor, Some([self.frame, self.root()]));
        self.playback
            .retain(&self.editor, |id| self.scroll.nodes.contains_key(&id));
    }
    fn frame_view(&self, frame: usize) -> (Viewport, Rect) {
        let r = self
            .editor
            .board_by_id(frame)
            .expect("presentation frame")
            .rect;
        (fit(r, self.size.get(), self.fullscreen), r)
    }
    fn viewport(&self, root: usize) -> Viewport {
        let (mut view, r) = self.frame_view(self.frame);
        if let Some(Overlay { id, settings, .. }) = self.overlay.filter(|o| o.id == root)
            && let Some(rect) = self.editor.world_rect(id)
        {
            let (overlay, zoom) = viewport::overlay(
                r.width * view.zoom,
                r.height * view.zoom,
                view.zoom,
                rect,
                settings.position,
            );
            let top = view.project(r.origin()) + overlay.origin();
            view = Viewport::board(rect, zoom);
            view.pan += top;
        }
        view
    }
    fn hit(&self, screen: Point) -> Option<usize> {
        let root = self.root();
        self.editor
            .playback_target(&self.scroll, root, self.viewport(root).unproject(screen))
    }
    fn perform(
        &mut self,
        source: usize,
        action: Action<Asset>,
        transition: Transition,
    ) -> Result<()> {
        if let Some(mut changes) = self
            .editor
            .prototype_changes(source, action.steps(), || self.editor.capture_page(|t| t))?
        {
            rovar_core::auto_layout::resolve_page(
                &mut changes.page,
                canvas::measure(&self.shaper),
            )?;
            self.editor.apply_live_page(changes.page);
            self.editor.raised = changes.raised;
            self.refresh();
        }
        for step in action.into_steps() {
            match step {
                Action::Navigate { target }
                    if self
                        .editor
                        .board_by_id(target)
                        .is_some_and(|b| !b.layer.hidden) =>
                {
                    if self.frame != target {
                        self.history.push(self.frame);
                        self.frame = target;
                    }
                    self.overlay = None;
                }
                Action::Back => {
                    self.overlay = None;
                    if let Some(id) = self.history.pop() {
                        self.frame = id;
                    }
                }
                Action::CloseOverlay => self.overlay = None,
                Action::OpenOverlay { target, settings }
                    if self
                        .editor
                        .board_by_id(target)
                        .is_some_and(|b| !b.layer.hidden) =>
                {
                    self.overlay = Some(Overlay {
                        id: target,
                        settings,
                        transition,
                    })
                }
                Action::ScrollTo { target } => self.scroll.scroll_to(&self.editor, target),
                Action::Media { target, command } => {
                    if let Some(asset) = self
                        .editor
                        .shapes
                        .iter()
                        .find(|s| s.id == target)
                        .and_then(|s| s.asset.as_ref())
                    {
                        self.playback.command(target, asset, command);
                    }
                    continue;
                }
                _ => continue,
            }
            self.refresh();
        }
        Ok(())
    }

    fn enter(&mut self, source: usize, action: Action<Asset>) -> Result<()> {
        let Some(region) = self.editor.hover_region(&self.scroll, source) else {
            return Ok(());
        };
        let changes = action
            .steps()
            .iter()
            .any(|a| matches!(a, Action::SetProperty { .. } | Action::ChangeVariant { .. }))
            .then(|| SceneChanges {
                page: self.editor.capture_page(|t| t),
                raised: self.editor.raised.clone(),
            });
        let hover = Hover {
            region,
            view: self.viewport(self.root()),
            root: self.editor.prototype_component(source).unwrap_or(source),
            exit: self.editor.hierarchy.interactions[&source].hover_exit,
            transition: self.editor.hierarchy.interactions[&source].hover_transition,
            saved: Some(Snapshot {
                changes,
                frame: self.frame,
                history: self.history.clone(),
                overlay: self.overlay,
                offsets: self.scroll.offsets.clone(),
                media: self
                    .playback
                    .save(action.steps().iter().filter_map(|a| match a {
                        Action::Media { target, .. } => Some(*target),
                        _ => None,
                    })),
            }),
        };
        self.perform(source, action, hover.transition)?;
        self.hover = Some(hover);
        Ok(())
    }

    fn restore(&mut self, saved: Snapshot) {
        if let Some(changes) = saved.changes {
            self.editor.apply_live_page(changes.page);
            self.editor.raised = changes.raised;
        }
        self.frame = saved.frame;
        self.history = saved.history;
        self.overlay = saved.overlay;
        self.scroll.restore_offsets(saved.offsets);
        self.playback.restore(saved.media);
        self.refresh();
    }

    fn leave(&mut self) -> Result<()> {
        if let Some(hover) = self.hover.take()
            && let Some(saved) = hover.saved
            && hover.exit != HoverExit::Keep
        {
            self.restore(saved);
            if let HoverExit::ChangeVariant { target } = hover.exit {
                self.perform(
                    hover.root,
                    Action::ChangeVariant { target },
                    hover.transition,
                )?;
            }
        }
        Ok(())
    }

    fn click(
        &mut self,
        source: usize,
        action: Action<Asset>,
        transition: Transition,
    ) -> Result<()> {
        let source = self.editor.prototype_component(source).unwrap_or(source);
        // A click in the destination commits a hovered navigation. Otherwise
        // discard temporary edits and keep the entry latch until pointer exit.
        if let Some(saved) = self.hover.as_mut().and_then(|hover| hover.saved.take())
            && saved.frame == self.frame
            && saved.overlay == self.overlay
        {
            self.restore(saved);
        }
        self.perform(source, action, transition)
    }

    fn move_pointer(&mut self, screen: Point) -> Result<()> {
        if let Some(hover) = &self.hover {
            if hover.region.contains(hover.view.unproject(screen)) {
                return Ok(());
            }
            self.leave()?;
        }
        if let Some((source, action)) = self
            .editor
            .playback_action_at(self.hit(screen), Trigger::Hover)
        {
            self.enter(source, action)?;
        }
        Ok(())
    }
    fn draw(&self, cx: &mut solor::PaintContext<'_>, app: App) -> Result<()> {
        self.size.set(cx.size);
        let current = (self.frame, self.overlay, &self.scroll);
        #[cfg(target_os = "android")]
        let current = match cx.read(app.preview)? {
            Some(crate::app::Preview::Frame(id, scroll)) => (*id, None, scroll.as_ref()),
            _ => current,
        };
        let (frame, overlay, scroll) = current;
        let (view, _) = self.frame_view(frame);
        let images = cx.read(app.images)?;
        images.begin_frame(view);
        let media = crate::media::Surface {
            images,
            playback: Some(&self.playback),
            colors: app.colors,
        };
        render::present(
            cx,
            &self.editor,
            Some(frame),
            view,
            scroll,
            &self.paragraphs,
            media,
        )?;
        if let Some(Overlay { id, settings, .. }) = overlay {
            if settings.backdrop
                && let Some(rect) = self.editor.world_rect(frame)
            {
                let r = render::project(view, rect);
                cx.fill_rect(
                    render::origin(r.origin()),
                    render::size(r.width, r.height),
                    solor::rgba(0x00000066),
                )?;
            }
            render::present(
                cx,
                &self.editor,
                Some(id),
                self.viewport(id),
                &self.scroll,
                &self.paragraphs,
                media,
            )?;
        }
        Ok(())
    }
}

fn pos(p: Origin) -> Point {
    point(p.x.get(), p.y.get())
}

fn animate(
    app: App,
    cx: &mut Context<'_>,
    controller: &SnapshotTransition,
    transition: Transition,
    change: impl FnOnce(&mut Player) -> Result<()> + 'static,
) -> Result<()> {
    let commit = move |cx: &mut Context<'_>| {
        cx.update_in_place(app.player, |player| {
            if let Some(p) = player
                && let Err(error) = change(p)
            {
                log::warn!("Could not apply prototype action: {error:#}");
            }
        })
    };
    if transition == Transition::Instant {
        controller.cancel(cx)?;
        return commit(cx);
    }
    controller.start(cx, transition::spec(transition), commit)
}

fn toolbar(app: App, cx: &mut Context<'_>, motion: &SnapshotTransition) -> Div {
    let c = app.colors;
    let touch = app.home.mobile();
    let control = |cx: &mut Context<'_>, glyph: solor::EmbeddedSvg, label: &'static str| {
        button(cx, c, glyph, if touch { 19. } else { 16. })
            .label(t(label))
            .when(touch, |b| b.size(px(44.)))
    };
    let back = motion.clone();
    let restart = motion.clone();
    let close = motion.clone();
    let frame = cx
        .derived(move |r| {
            let Some(p) = r.read(app.player)? else {
                return Ok((SharedString::default(), false));
            };
            let current = (p.frame, !p.history.is_empty());
            #[cfg(target_os = "android")]
            let current = match r.read(app.preview)? {
                Some(crate::app::Preview::Frame(id, _)) if *id != p.frame => {
                    (*id, p.history.len() > 1)
                }
                _ => current,
            };
            let (id, can_back) = current;
            let name = p
                .editor
                .board_by_id(id)
                .map(|b| b.name.clone())
                .unwrap_or_default();
            Ok((SharedString::from(name), can_back))
        })
        .expect("presentation title and history");
    let previous = control(cx, icons::ARROW_LEFT, "prototype-back")
        .disabled(frame.map(|f| !f.1))
        .on_click(move |cx| animate(app, cx, &back, Transition::Instant, Player::previous));
    let restart = control(cx, icons::ROTATE_CCW, "prototype-restart").on_click(move |cx| {
        restart.cancel(cx)?;
        start(app, cx)
    });
    let close = control(cx, icons::X, "close").on_click(move |cx| stop(app, cx, &close));
    #[cfg(target_os = "android")]
    let fullscreen = control(cx, icons::SCAN, "menu-fullscreen").on_click(move |cx| {
        cx.update_in_place(app.player, |p| {
            if let Some(p) = p {
                p.fullscreen = true;
                p.press = None;
            }
        })
    });
    let title = text(frame.map(|f| f.0.clone())).min_w(px(0.)).truncate();
    let bar = row()
        .h(px(if touch { 56. } else { 52. }))
        .px(px(if touch { 6. } else { 12. }))
        .flex_shrink(0.)
        .bg(c.panel)
        .gap(px(if touch { 4. } else { 12. }))
        .border_b(px(1.))
        .border_color(c.border);
    #[cfg(target_os = "android")]
    let bar = bar.display(
        app.player
            .map(|p| crate::ui::show(!p.as_ref().is_some_and(|p| p.fullscreen))),
    );
    if app.home.is_phone() {
        let bar = bar
            .px(px(10.))
            .child(close)
            .child(
                title
                    .flex_1()
                    .ml(px(4.))
                    .text_size(px(16.))
                    .font_weight(600),
            )
            .child(previous.display(frame.map(|f| crate::ui::show(f.1))))
            .child(restart);
        #[cfg(target_os = "android")]
        let bar = bar.child(fullscreen);
        return bar;
    }
    let bar = bar
        .child(
            row()
                .p(px(3.))
                .gap(px(2.))
                .rounded(px(9.))
                .bg(c.input)
                .child(previous.opacity(frame.map(|f| if f.1 { 1. } else { 0.35 })))
                .child(div().w(px(1.)).h(px(14.)).bg(c.border))
                .child(crate::ui::hint(t("prototype-restart"), restart)),
        )
        .child(
            center()
                .flex_1()
                .min_w(px(0.))
                .gap(px(8.))
                .child(
                    center()
                        .size(px(24.))
                        .rounded(px(6.))
                        .bg(c.selected)
                        .child(icon(icons::PLAY, 12.).text_color(c.accent)),
                )
                .child(title.font_weight(500)),
        );
    #[cfg(target_os = "android")]
    let bar = bar.child(fullscreen);
    bar.child(close)
}

pub fn view(app: App, cx: &mut Context<'_>, motion: SnapshotTransition) -> Div {
    let player = app.player;
    #[cfg(any(unix, windows))]
    let notice = exit::notice(app, motion.clone());
    let cursor = cx.signal(Cursor::Default);
    let on_down = motion.clone();
    let on_move = motion.clone();
    let on_exit = motion.clone();
    let on_click = motion.clone();
    let pointer = Rc::new(Cell::new(None));
    let exit_pointer = pointer.clone();
    let surface = div().flex_1().min_h(px(0.)).paint(move |cx| {
        if let Some(p) = cx.read(player)? {
            p.draw(cx, app)
        } else {
            Ok(())
        }
    });
    let view = div()
        .flex_1()
        .min_h(px(0.))
        .items_stretch()
        .child(toolbar(app, cx, &motion))
        .child(
            snapshot_transition(motion, surface)
                .flex_1()
                .min_h(px(0.))
                .overflow_hidden()
                .cursor(cursor)
                .on_pointer_down(move |event, cx| {
                    if !event.is_primary_action() {
                        return Ok(());
                    }
                    cx.capture_pointer();
                    let screen = pos(event.content_position());
                    let Some(p) = cx.read(player)?.as_ref() else {
                        return Ok(());
                    };
                    let view = p.viewport(p.root());
                    let world = view.unproject(screen);
                    if let Some(overlay) = p.overlay
                        && overlay.settings.dismiss_outside
                        && p.editor
                            .world_rect(overlay.id)
                            .is_some_and(|r| !r.contains(world))
                    {
                        return escape(app, cx, &on_down);
                    }
                    cx.update_in_place(player, |p| {
                        let Some(p) = p.as_mut() else { return };
                        let hit = p.hit(screen);
                        let bar = p.scroll.bar_at(p.root(), view.zoom, world);
                        let press = Press::new(
                            screen,
                            p.editor.playback_action_at(hit, Trigger::Click),
                            p.editor.playback_scroll_containers(&p.scroll, hit),
                            bar,
                        );
                        p.press = Some((event.pointer_id(), press));
                    })
                })
                .on_pointer_move(move |event, cx| {
                    let screen = pos(event.content_position());
                    pointer.set(Some(screen));
                    let Some(p) = cx.read(player)?.as_ref() else {
                        return Ok(());
                    };
                    if p.press.is_some() {
                        let zoom = p.viewport(p.root()).zoom;
                        return cx.update_in_place(player, |p| {
                            if let Some(p) = p
                                && let Some((_, press)) = &mut p.press
                            {
                                press.drag(&p.editor, &mut p.scroll, screen, zoom);
                            }
                        });
                    }
                    let mut interactive = false;
                    let mut entering = None;
                    if let Some(hit) = p.hit(screen) {
                        for (_, item) in p.editor.playback_interactions(hit) {
                            interactive |= item.click.is_some();
                            if item.hover.is_some() && entering.is_none() {
                                entering = Some(item.hover_transition);
                            }
                        }
                    }
                    let transition = match &p.hover {
                        Some(h) if h.region.contains(h.view.unproject(screen)) => None,
                        Some(h) if h.saved.is_some() && h.exit != HoverExit::Keep => {
                            Some(h.transition)
                        }
                        Some(_) => Some(entering.unwrap_or_default()),
                        None => entering,
                    };
                    cx.set(
                        cursor,
                        if interactive || entering.is_some() {
                            Cursor::Pointer
                        } else {
                            Cursor::Default
                        },
                    )?;
                    if let Some(transition) = transition {
                        let latest = pointer.clone();
                        animate(app, cx, &on_move, transition, move |p| match latest.get() {
                            Some(pos) => p.move_pointer(pos),
                            None => p.leave(),
                        })?;
                    }
                    Ok(())
                })
                .on_hover(move |over, cx| {
                    if !over {
                        exit_pointer.set(None);
                        if let Some(p) = cx.read(player)?.as_ref()
                            && p.press.is_none()
                            && let Some(h) = &p.hover
                        {
                            let transition = if h.saved.is_some() && h.exit != HoverExit::Keep {
                                h.transition
                            } else {
                                Transition::Instant
                            };
                            animate(app, cx, &on_exit, transition, Player::leave)?;
                        }
                    }
                    Ok(())
                })
                .on_pointer_up(move |event, cx| {
                    let screen = pos(event.content_position());
                    let clicked = cx.update_in_place(player, |p| {
                        let p = p.as_mut()?;
                        let (_, press) = p.press.take_if(|(id, _)| *id == event.pointer_id())?;
                        let (source, action) = press.click(screen, || {
                            p.editor.playback_action_at(p.hit(screen), Trigger::Click)
                        })?;
                        let tr = p
                            .editor
                            .hierarchy
                            .interactions
                            .get(&source)?
                            .click_transition;
                        Some((source, action, tr))
                    })?;
                    if let Some((source, action, tr)) = clicked {
                        animate(app, cx, &on_click, tr, move |p| p.click(source, action, tr))?;
                    }
                    Ok(())
                })
                .on_pointer_cancel(move |_, cx| {
                    cx.update_in_place(player, |p| {
                        if let Some(p) = p {
                            p.press = None;
                        }
                    })
                })
                .on_scroll(move |event, cx| {
                    if event.pointer.sample.modifiers.control {
                        return Ok(());
                    }
                    cx.update_in_place(player, |p| {
                        if let Some(p) = p {
                            let hit = p.hit(pos(event.pointer.content_position()));
                            let containers = p.editor.playback_scroll_containers(&p.scroll, hit);
                            let delta = point(event.delta.x.get(), event.delta.y.get())
                                / p.viewport(p.root()).zoom;
                            p.scroll.scroll_by(&p.editor, &containers, delta);
                        }
                    })
                }),
        );
    #[cfg(any(unix, windows))]
    let view = view.child(notice);
    view
}
