use crate::{
    app::App,
    canvas::{self, render},
    document::{Asset, Canvas},
    ui::{button, icon, row},
};
use anyhow::Result;
use rovar_core::{
    document::{Document, Page},
    geometry::{Point, point},
    presentation::{
        Action, HoverExit, OverlaySettings, Trigger,
        scroll::{HoverRegion, Press, State},
    },
    viewport::{self, Viewport},
};
use solor::{
    Context, Div, SharedString, Styled, div,
    layout::{Origin, Size},
    pointer::PointerId,
    px, text,
};
use std::cell::Cell;

type Overlay = Option<(usize, OverlaySettings)>;

struct Hover {
    region: HoverRegion,
    root: usize,
    saved: Option<(Page<Asset>, Overlay)>,
}

pub struct Player {
    shaper: solor::TextShaper,
    editor: Canvas,
    frame: usize,
    history: Vec<usize>,
    overlay: Overlay,
    size: Cell<Size>,
    scroll: State,
    press: Option<(PointerId, Press<Asset>)>,
    hover: Option<Hover>,
    paragraphs: canvas::Cache,
}

pub fn start(app: App, cx: &mut Context<'_>) -> Result<()> {
    let Some(editor) = cx.read(app.state)?.editor() else {
        return Ok(());
    };
    let visible = |id: &usize| editor.board_by_id(*id).is_some_and(|b| !b.layer.hidden);
    let Some(frame) = editor
        .hierarchy
        .start
        .filter(visible)
        .or_else(|| editor.selected.filter(visible))
        .or_else(|| editor.scene_index().order.iter().copied().find(visible))
    else {
        return Ok(());
    };
    let shaper = cx.text_shaper();
    let mut page = editor.resolved_page(canvas::measure(&shaper))?;
    for binding in page.hierarchy.components.values_mut() {
        binding.master = false;
    }
    let (_, mut clone) = Canvas::open_document(Document::single(page));
    clone.pages.components = editor.pages.components.clone();
    clone.pages.component_sets = editor.pages.component_sets.clone();
    let mut player = Player {
        shaper,
        editor: clone,
        frame,
        overlay: None,
        history: Vec::new(),
        scroll: State::default(),
        size: Cell::default(),
        press: None,
        hover: None,
        paragraphs: Default::default(),
    };
    player.refresh();
    cx.focus(app.focus)?;
    cx.update_in_place(app.player, |p| *p = Some(player))
}
pub fn stop(app: App, cx: &mut Context<'_>) -> Result<()> {
    cx.update_in_place(app.player, |p| *p = None)?;
    cx.focus(app.focus)
}

impl Player {
    fn root(&self) -> usize {
        self.overlay.map_or(self.frame, |v| v.0)
    }
    fn refresh(&mut self) {
        self.scroll.active = true;
        self.scroll
            .refresh(&self.editor, Some([self.frame, self.root()]));
    }
    fn viewport(&self, root: usize) -> Viewport {
        let size = self.size.get();
        let (w, h) = (size.width.get(), size.height.get());
        let r = self
            .editor
            .board_by_id(self.frame)
            .expect("presentation frame")
            .rect;
        let mut view = Viewport::presentation(r, w, h);
        view.pan += point(w - r.width * view.zoom, h - r.height * view.zoom) * 0.5;
        if let Some((id, settings)) = self.overlay.filter(|(id, _)| *id == root)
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
    fn apply_page(&mut self, mut page: Page<Asset>) -> Result<()> {
        rovar_core::auto_layout::resolve_page(&mut page, canvas::measure(&self.shaper))?;
        self.editor.install_page(page, false, |text, _| {
            let mut editor = rovar_core::text::TextBuffer::default();
            editor.load_document_text(text);
            editor
        });
        Ok(())
    }
    fn perform(&mut self, action: Action<Asset>) -> Result<()> {
        for step in action.into_steps() {
            match step {
                Action::Navigate { target } if self.editor.board_by_id(target).is_some() => {
                    self.history.push(self.frame);
                    self.frame = target;
                    self.overlay = None;
                    self.hover = None;
                }
                Action::Back => {
                    if let Some(id) = self.history.pop() {
                        self.frame = id;
                        self.overlay = None;
                        self.hover = None;
                    }
                }
                Action::CloseOverlay => self.overlay = None,
                Action::OpenOverlay { target, settings }
                    if self.editor.board_by_id(target).is_some() =>
                {
                    self.overlay = Some((target, settings))
                }
                Action::ScrollTo { target } => self.scroll.scroll_to(&self.editor, target),
                Action::SetProperty { target, property } => {
                    let mut page = self.editor.capture_page(|buffer| buffer);
                    property.apply(&mut page, target)?;
                    self.apply_page(page)?;
                }
                _ => {}
            }
            self.refresh();
        }
        Ok(())
    }

    fn move_pointer(&mut self, screen: Point) -> Result<()> {
        let view = self.viewport(self.root());
        if let Some((_, press)) = &mut self.press {
            press.drag(&self.editor, &mut self.scroll, screen, view.zoom);
            return Ok(());
        }
        if let Some(hover) = &self.hover {
            if hover
                .region
                .contains(self.viewport(hover.root).unproject(screen))
            {
                return Ok(());
            }
            if let Some((page, overlay)) = self.hover.take().and_then(|h| h.saved) {
                self.apply_page(page)?;
                self.overlay = overlay;
                self.refresh();
            }
        }
        if let Some((source, action)) = self
            .editor
            .playback_action_at(self.hit(screen), Trigger::Hover)
            && let Some(region) = self.editor.hover_region(&self.scroll, source)
        {
            let saved = matches!(
                self.editor.hierarchy.interactions[&source].hover_exit,
                HoverExit::Restore
            )
            .then(|| (self.editor.capture_page(|editor| editor), self.overlay));
            self.hover = Some(Hover {
                region,
                saved,
                root: self.root(),
            });
            self.perform(action)?;
        }
        Ok(())
    }
    fn draw(&self, cx: &mut solor::PaintContext<'_>, images: &crate::media::Images) -> Result<()> {
        self.size.set(cx.size);
        let view = self.viewport(self.frame);
        render::present(
            cx,
            &self.editor,
            self.frame,
            view,
            &self.scroll,
            &self.paragraphs,
            images,
        )?;
        if let Some((id, settings)) = self.overlay {
            if settings.backdrop
                && let Some(rect) = self.editor.world_rect(self.frame)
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
                id,
                self.viewport(id),
                &self.scroll,
                &self.paragraphs,
                images,
            )?;
        }
        Ok(())
    }
}

fn pos(p: Origin) -> Point {
    point(p.x.get(), p.y.get())
}
pub fn view(app: App, cx: &mut Context<'_>) -> Div {
    let c = app.colors;
    let player = app.player;
    div()
        .absolute()
        .inset(px(0.))
        .top(px(46.))
        .items_stretch()
        .bg(c.workspace)
        .on_pointer_down(|_, _| Ok(()))
        .child(
            row()
                .h(px(52.))
                .px(px(18.))
                .justify_center()
                .bg(c.panel)
                .gap(px(10.))
                .child(icon("play", 16.).text_color(c.accent))
                .child(
                    text(player.map(|p| {
                        SharedString::from(
                            p.as_ref()
                                .and_then(|p| p.editor.board_by_id(p.frame))
                                .map(|b| b.name.clone())
                                .unwrap_or_default(),
                        )
                    }))
                    .font_weight(500),
                )
                .child(
                    button(cx, c, "x", 16.)
                        .absolute()
                        .right(px(12.))
                        .on_click(move |cx| stop(app, cx)),
                ),
        )
        .child(
            div()
                .flex_1()
                .min_h(px(0.))
                .overflow_hidden()
                .paint(move |cx| {
                    if let Some(p) = cx.read(player)? {
                        p.draw(cx, cx.read(app.images)?)
                    } else {
                        Ok(())
                    }
                })
                .on_pointer_down(move |event, cx| {
                    if !event.is_primary_action() {
                        return Ok(());
                    }
                    cx.capture_pointer();
                    cx.update_in_place(player, |p| {
                        let Some(p) = p.as_mut() else { return };
                        let screen = pos(event.content_position());
                        let view = p.viewport(p.root());
                        let world = view.unproject(screen);
                        if let Some((root, settings)) = p.overlay
                            && settings.dismiss_outside
                            && p.editor
                                .world_rect(root)
                                .is_some_and(|r| !r.contains(world))
                        {
                            p.overlay = None;
                            p.refresh();
                            return;
                        }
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
                    cx.update_in_place(player, |p| match p {
                        Some(p) => p.move_pointer(pos(event.content_position())),
                        None => Ok(()),
                    })?
                })
                .on_pointer_up(move |event, cx| {
                    cx.update_in_place(player, |p| {
                        if let Some(p) = p
                            && let Some((_, press)) =
                                p.press.take_if(|(id, _)| *id == event.pointer_id())
                        {
                            let screen = pos(event.content_position());
                            if let Some((_, action)) = press.click(screen, || {
                                p.editor.playback_action_at(p.hit(screen), Trigger::Click)
                            }) {
                                p.perform(action)?;
                            }
                        }
                        Ok(())
                    })?
                })
                .on_pointer_cancel(move |_, cx| {
                    cx.update_in_place(player, |p| {
                        if let Some(p) = p {
                            p.press = None;
                        }
                    })
                })
                .on_scroll(move |event, cx| {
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
        )
}
