mod actions;
mod editor;
mod media;
mod property;
mod transition;

use super::{
    App, Canvas, button, field, heading, icon, icons, properties::selected, row, show, ui,
};
use crate::{document::Asset, layers};
use anyhow::Result;
use rovar_core::presentation::{self, ScrollAxis, Trigger};
use rovar_i18n::t;
use solor::{
    AnchorHandle, AnchorOptions, Context, Div, Overlay, OverlayPlacement, ParentElement,
    SharedString, Signal, Styled, component, div, px, rgba, text,
};
use solor_widgets::{Select, SelectOption};
use std::hash::{DefaultHasher, Hash, Hasher};

type Interaction = presentation::Interaction<Asset>;
type Action = presentation::Action<Asset>;

#[derive(Clone, PartialEq)]
struct SelectedStep {
    page: (std::path::PathBuf, String),
    source: usize,
    trigger: Trigger,
    step: usize,
}

#[derive(Clone, Copy)]
pub(crate) struct Prototype {
    pub enabled: Signal<bool>,
    pub trigger: Signal<Trigger>,
    selected: Signal<Option<SelectedStep>>,
}

impl Prototype {
    pub fn new(cx: &mut Context<'_>, panels: Signal<ui::panels::State>) -> Self {
        Self {
            enabled: panels.derived(cx, |s| s.prototype).expect("prototype mode"),
            trigger: panels
                .derived(cx, |s| s.trigger)
                .expect("prototype trigger"),
            selected: cx.signal(None),
        }
    }

    pub fn connection(
        self,
        cx: &Context<'_>,
        studio: &crate::app::Studio,
        source: usize,
        world: rovar_core::geometry::Point,
    ) -> Result<Option<presentation::connections::Connection<Asset>>> {
        let Some(e) = studio.editor() else {
            return Ok(None);
        };
        let trigger = *cx.read(self.trigger)?;
        let step = cx
            .read(self.selected)?
            .as_ref()
            .filter(|s| {
                s.source == source
                    && s.trigger == trigger
                    && studio.editing_page().as_ref() == Some(&s.page)
            })
            .map_or(0, |s| s.step);
        Ok(Some(presentation::connections::Connection::new(
            e,
            source,
            trigger,
            step,
            world,
            || e.capture_page(|buffer| buffer),
        )))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Popup {
    Add,
    Action(usize),
    Transition,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct ActionField {
    pub source: usize,
    pub trigger: Trigger,
    pub index: usize,
}

impl ActionField {
    pub fn menu(self) -> ui::Menu {
        ui::Menu::Prototype(self.source, self.trigger, Popup::Action(self.index))
    }

    pub fn property(self, e: &Canvas) -> Option<(usize, &presentation::property::Property<Asset>)> {
        if selected(e) != Some(self.source) {
            return None;
        }
        let item = e.hierarchy.interactions.get(&self.source)?;
        match item.action(self.trigger)?.steps().get(self.index)? {
            Action::SetProperty { target, property } => Some((*target, property)),
            _ => None,
        }
    }

    pub fn edit(self, e: &mut Canvas, f: impl FnOnce(&mut presentation::paint::Paint<Asset>)) {
        if selected(e) != Some(self.source) {
            return;
        }
        e.edit_interaction(self.source, |item| {
            if let Some(Action::SetProperty { property, .. }) =
                item.step_mut(self.trigger, self.index)
                && let Some(paint) = property.paint_mut()
            {
                f(paint);
            }
        });
    }
}

#[derive(Clone, Copy)]
struct Panel {
    app: App,
    source: usize,
    trigger: Trigger,
}

impl Panel {
    fn item(self, e: &Canvas) -> Option<&Interaction> {
        e.hierarchy.interactions.get(&self.source)
    }

    fn steps(self, e: &Canvas) -> &[Action] {
        self.item(e)
            .and_then(|i| i.action(self.trigger))
            .map_or(&[], Action::steps)
    }

    fn change(self, e: &mut Canvas, f: impl FnOnce(&mut Interaction)) {
        if selected(e) == Some(self.source) {
            e.edit_interaction(self.source, f);
        }
    }

    fn edit(self, cx: &mut Context<'_>, f: impl FnOnce(&mut Interaction)) -> Result<()> {
        self.app.edit(cx, |e| self.change(e, f))
    }

    fn close(self, cx: &mut Context<'_>) -> Result<()> {
        cx.set(self.app.menu, None)?;
        cx.focus(self.app.focus)
    }

    fn menu(self, popup: Popup) -> ui::Menu {
        ui::Menu::Prototype(self.source, self.trigger, popup)
    }

    fn showing(self, popup: Popup, menu: Option<ui::Menu>) -> bool {
        let wanted = self.menu(popup);
        menu == Some(wanted)
            || matches!(menu, Some(ui::Menu::Picker(f)) if f.action().is_some_and(|a| a.menu() == wanted))
    }

    fn open(self, cx: &mut Context<'_>, popup: Popup) -> Result<()> {
        if let Popup::Action(step) = popup {
            let selected = cx
                .read(self.app.state)?
                .editing_page()
                .map(|page| SelectedStep {
                    page,
                    source: self.source,
                    trigger: self.trigger,
                    step,
                });
            cx.set(self.app.prototype.selected, selected)?;
        }
        cx.set(self.app.menu, Some(self.menu(popup)))
    }

    fn anchor(self, el: Div, popup: Popup) -> Div {
        let menu = self.menu(popup);
        let anchor = AnchorHandle::new();
        let position = AnchorOptions::new().viewport_padding(px(12.));
        let position = match popup {
            Popup::Add => position.gap(px(6.)).alignment(solor::OverlayAlignment::End),
            Popup::Action(_) => position.placement(OverlayPlacement::Left).gap(px(28.)),
            Popup::Transition => position.placement(OverlayPlacement::Left).gap(px(116.)),
        };
        let overlay = Overlay::new(
            self.app.menu.map(move |p| self.showing(popup, *p)),
            move || {
                component(move |cx| match popup {
                    Popup::Add => self.add_menu(cx),
                    Popup::Action(index) => editor::view(self, cx, index),
                    Popup::Transition => transition::view(self, cx),
                })
            },
        )
        .anchored(anchor, position)
        .dismiss_on_escape(cfg!(target_os = "android"))
        .consume_outside_pointer(false)
        .ignore_declarer_on_outside_pointer(true)
        .on_dismiss(move |cx| cx.set(self.app.menu, None));
        el.track_anchor(anchor)
            .cursor_pointer()
            .on_click(move |cx| {
                cx.focus(self.app.focus)?;
                if *cx.read(self.app.menu)? == Some(menu) {
                    self.close(cx)
                } else {
                    self.open(cx, popup)
                }
            })
            .overlay(overlay)
    }

    fn behavior(self, cx: &mut Context<'_>) -> Div {
        let app = self.app;
        let c = app.colors;
        let mut body = section(app)
            .gap(px(16.))
            .child(heading("prototype-behavior"));
        let axes = [
            ("prototype-scroll-none", ScrollAxis::None),
            ("prototype-scroll-vertical", ScrollAxis::Vertical),
            ("prototype-scroll-horizontal", ScrollAxis::Horizontal),
            ("prototype-scroll-both", ScrollAxis::Both),
        ];
        let current = app.state.map(move |s| {
            let axis = s
                .editor()
                .and_then(|e| self.item(e))
                .map_or(ScrollAxis::None, |i| i.scroll);
            axes.iter()
                .find(|(_, a)| *a == axis)
                .map(|(key, _)| SharedString::from(*key))
        });
        let axis = field::select(
            app,
            current,
            axes.map(|(key, _)| SelectOption::new(key, t(key))),
        )
        .on_change(move |value, cx| {
            if let Some((_, axis)) = axes.into_iter().find(|(key, _)| *key == value.as_str()) {
                self.edit(cx, |item| item.scroll = axis)?;
            }
            Ok(())
        });
        body = body.child(
            row()
                .justify_between()
                .display(app.state.map(move |s| {
                    show(s.editor().is_some_and(|e| {
                        e.hierarchy.layouts.contains_key(&self.source)
                            || e.board_by_id(self.source).is_some()
                    }))
                }))
                .child(text(t("prototype-scroll")).text_color(c.muted))
                .child(div().w(px(136.)).child(axis)),
        );
        for (fixed, key) in [(true, "prototype-fixed"), (false, "prototype-pass-through")] {
            let enabled = app
                .state
                .derived(cx, move |s| {
                    s.editor()
                        .and_then(|e| self.item(e))
                        .is_some_and(|item| if fixed { item.fixed } else { item.pass_through })
                })
                .expect("prototype behavior");
            body = body.child(field::toggle(app, t(key), enabled, move |v, cx| {
                self.edit(cx, |item| {
                    if fixed {
                        item.fixed = v
                    } else {
                        item.pass_through = v
                    }
                })
            }));
        }
        body
    }
}

fn section(app: App) -> Div {
    div()
        .items_stretch()
        .flex_shrink(0.)
        .border_t(px(1.))
        .border_color(app.colors.border)
        .py(px(18.))
        .gap(px(14.))
}

fn caption(app: App, key: &'static str) -> Div {
    row()
        .h(px(16.))
        .text_size(px(11.))
        .text_color(app.colors.muted)
        .child(text(t(key)))
}

fn starting_frame(app: App, cx: &mut Context<'_>) -> Select {
    let mut frames = vec![SelectOption::new("auto", t("prototype-auto"))];
    if let Some(e) = cx.read(app.state).ok().and_then(|s| s.editor()) {
        frames.extend(
            e.boards
                .iter()
                .map(|b| SelectOption::new(b.id.to_string(), b.name.clone())),
        );
    }
    let current = app.state.map(|s| {
        Some(SharedString::from(
            s.editor()
                .and_then(|e| e.hierarchy.start)
                .map_or_else(|| "auto".into(), |id| id.to_string()),
        ))
    });
    field::select(app, current, frames).on_change(move |value, cx| {
        app.edit(cx, |e| {
            let frame = value
                .as_str()
                .parse::<usize>()
                .ok()
                .filter(|id| e.board_by_id(*id).is_some());
            if e.hierarchy.start != frame {
                let before = e.snapshot_hierarchy();
                e.hierarchy.start = frame;
                e.history.borrow_mut().record(vec![before], None);
            }
        })
    })
}

fn interaction(app: App, cx: &mut Context<'_>, source: usize, trigger: Signal<Trigger>) -> Div {
    let c = app.colors;
    let p = Panel {
        app,
        source,
        trigger: Trigger::Click,
    };
    let master = app
        .state
        .derived(cx, move |s| {
            Some(s.editor()?.hierarchy.components.get(&source)?.master)
        })
        .expect("source role");
    let mut tabs = row().bg(c.workspace).rounded(px(7.)).p(px(2.)).gap(px(2.));
    for (kind, label) in [
        (Trigger::Click, "prototype-click"),
        (Trigger::Hover, "prototype-hover"),
    ] {
        let active = trigger
            .derived(cx, move |current| *current == kind)
            .expect("active trigger");
        tabs = tabs.child(
            ui::segment(cx, c, active, None, t(label))
                .rounded(px(5.))
                .h(px(25.))
                .border(px(0.))
                .text_color(c.text)
                .child(
                    div()
                        .size(px(5.))
                        .rounded(px(3.))
                        .bg(c.accent)
                        .display(app.state.map(move |s| {
                            show(
                                s.editor()
                                    .and_then(|e| p.item(e))
                                    .and_then(|i| i.action(kind))
                                    .is_some(),
                            )
                        })),
                )
                .on_click(move |cx| {
                    p.close(cx)?;
                    app.update_panels(cx, |s| s.trigger = kind)
                }),
        );
    }
    div()
        .items_stretch()
        .flex_shrink(0.)
        .child(
            section(app)
                .child(
                    row()
                        .gap(px(8.))
                        .min_h(px(22.))
                        .child(
                            icon(
                                master.map(|m| {
                                    if m.is_some() {
                                        icons::DIAMOND.name()
                                    } else {
                                        icons::MOUSE_POINTER_2.name()
                                    }
                                }),
                                15.,
                            )
                            .text_color(c.accent),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .gap(px(4.))
                                .child(
                                    text(app.state.map(move |s| {
                                        SharedString::from(
                                            s.editor()
                                                .map(|e| layers::label(e, source))
                                                .unwrap_or_default(),
                                        )
                                    }))
                                    .font_weight(600)
                                    .truncate(),
                                )
                                .child_match(master, move |m| {
                                    m.map(|main| {
                                        caption(
                                            app,
                                            if main {
                                                "prototype-main-component"
                                            } else {
                                                "prototype-instance"
                                            },
                                        )
                                    })
                                }),
                        ),
                )
                .child(tabs)
                .child_match(trigger, move |&trigger| {
                    Some(component(move |cx| Panel { trigger, ..p }.actions(cx)))
                }),
        )
        .child(p.behavior(cx))
}

pub fn view(app: App, cx: &mut Context<'_>) -> Div {
    let frames = app
        .state
        .derived(cx, |s| {
            let mut key = DefaultHasher::new();
            if let Some(e) = s.editor() {
                for board in &e.boards {
                    (board.id, &board.name).hash(&mut key);
                }
            }
            key.finish()
        })
        .expect("prototype frame choices");
    let source = app
        .state
        .derived(cx, |s| Some((s.editing_page()?, selected(s.editor()?)?)))
        .expect("prototype source");
    let trigger = app.prototype.trigger;
    div()
        .items_stretch()
        .flex_1()
        .min_h(px(0.))
        .overflow_y_scroll()
        .px(px(8.))
        .child(
            div()
                .items_stretch()
                .flex_shrink(0.)
                .gap(px(6.))
                .pt(px(12.))
                .pb(px(18.))
                .child(caption(app, "prototype-start"))
                .child_match(frames, move |_| {
                    Some(component(move |cx| starting_frame(app, cx)))
                }),
        )
        .child_match(source, move |source| {
            let id = source.as_ref().map(|(_, id)| *id);
            Some(component(move |cx| match id {
                Some(id) => interaction(app, cx, id, trigger),
                None => section(app).child(ui::empty(
                    app.colors,
                    icons::MOUSE_POINTER_2,
                    t("prototype-select"),
                )),
            }))
        })
}
