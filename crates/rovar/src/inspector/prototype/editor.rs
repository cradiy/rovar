use super::*;
use presentation::OverlaySettings;

#[derive(Clone, Copy)]
pub(super) struct Step {
    pub panel: Panel,
    pub index: usize,
}

impl Step {
    pub fn field(self) -> ActionField {
        ActionField {
            source: self.panel.source,
            trigger: self.panel.trigger,
            index: self.index,
        }
    }

    pub fn action(self, e: &Canvas) -> Option<&Action> {
        self.panel.steps(e).get(self.index)
    }

    pub fn change(self, item: &mut Interaction, f: impl FnOnce(&mut Action)) {
        if let Some(a) = item.step_mut(self.panel.trigger, self.index) {
            f(a);
        }
    }

    pub fn edit(self, cx: &mut Context<'_>, f: impl FnOnce(&mut Action)) -> Result<()> {
        self.panel.edit(cx, |item| self.change(item, f))
    }

    fn remove(self, cx: &mut Context<'_>) -> Result<()> {
        self.panel.edit_steps(cx, |steps| {
            if self.index < steps.len() {
                steps.remove(self.index);
            }
        })?;
        let count = cx
            .read(self.panel.app.state)?
            .editor()
            .map_or(0, |e| self.panel.steps(e).len());
        if count == 0 {
            cx.set(self.panel.app.prototype.selected, None)?;
            self.panel.close(cx)
        } else {
            self.panel
                .open(cx, Popup::Action(self.index.min(count - 1)))
        }
    }

    fn move_to(self, cx: &mut Context<'_>, next: usize) -> Result<()> {
        let p = self.panel;
        let Some(e) = cx.read(p.app.state)?.editor() else {
            return Ok(());
        };
        if next >= p.steps(e).len() || next == self.index {
            return Ok(());
        }
        p.edit_steps(cx, |steps| steps.swap(self.index, next))?;
        p.open(cx, Popup::Action(next))
    }

    fn header(self, cx: &mut Context<'_>, kind: Signal<(&'static str, solor::EmbeddedSvg)>) -> Div {
        let p = self.panel;
        let app = p.app;
        let c = app.colors;
        let choices = cx
            .read(app.state)
            .ok()
            .and_then(|s| s.editor())
            .map(|e| p.choices(e))
            .unwrap_or_default();
        let mut options: Vec<_> = choices
            .iter()
            .map(|action| {
                let key = actions::label(action).0;
                SelectOption::new(key, t(key))
            })
            .collect();
        options.insert(
            1.min(options.len()),
            SelectOption::new("prototype-none", t("prototype-none")),
        );
        let value = kind.map(|k| Some(SharedString::from(k.0)));
        let select = field::plain_select(app, value, options).on_change(move |v, cx| {
            if v.as_str() == "prototype-none" {
                return self.remove(cx);
            }
            if let Some(action) = choices.iter().find(|a| actions::label(a).0 == v.as_str()) {
                self.edit(cx, |old| {
                    if actions::label(old).0 != v.as_str() {
                        *old = action.clone();
                    }
                })?;
            }
            Ok(())
        });
        row()
            .flex_shrink(0.)
            .gap(px(8.))
            .h(px(58.))
            .px(px(12.))
            .border_b(px(1.))
            .border_color(c.border)
            .child(icon(kind.map(|k| k.1.name()), 16.).text_color(c.accent))
            .child(div().flex_1().min_w(px(0.)).child(select))
            .child(
                button(cx, c, icons::X, 15.)
                    .text_color(c.muted)
                    .on_click(move |cx| p.close(cx)),
            )
    }

    fn footer(self, cx: &mut Context<'_>) -> Div {
        let p = self.panel;
        let c = p.app.colors;
        let mut footer = row()
            .flex_shrink(0.)
            .px(px(12.))
            .h(px(46.))
            .gap(px(2.))
            .border_t(px(1.))
            .border_color(c.border)
            .child(
                row()
                    .gap(px(8.))
                    .cursor_pointer()
                    .h(px(30.))
                    .text_size(px(11.))
                    .child(icon(icons::TRASH_2, 14.))
                    .child(text(t("prototype-remove-action")).text_color(c.danger))
                    .on_click(move |cx| self.remove(cx)),
            )
            .child(div().flex_1());
        for (glyph, label, next) in [
            (
                icons::ARROW_UP,
                "prototype-move-up",
                self.index.saturating_sub(1),
            ),
            (icons::ARROW_DOWN, "prototype-move-down", self.index + 1),
        ] {
            footer = footer.child(crate::ui::hint(
                t(label),
                button(cx, c, glyph, 14.)
                    .text_color(c.muted)
                    .opacity(p.app.state.map(move |s| {
                        if next != self.index && s.editor().is_some_and(|e| next < p.steps(e).len())
                        {
                            1.
                        } else {
                            0.36
                        }
                    }))
                    .on_click(move |cx| self.move_to(cx, next)),
            ));
        }
        footer
    }

    fn overlay(self, cx: &mut Context<'_>) -> Div {
        let app = self.panel.app;
        let settings = app
            .state
            .derived(cx, move |s| match s.editor().and_then(|e| self.action(e)) {
                Some(Action::OpenOverlay { settings, .. }) => *settings,
                _ => OverlaySettings::default(),
            })
            .expect("overlay settings");
        let current = settings.map(|s| {
            actions::POSITIONS
                .iter()
                .find(|(pos, _)| *pos == s.position)
                .map(|(_, key)| SharedString::from(*key))
        });
        let position = field::select(
            app,
            current,
            actions::POSITIONS.map(|(_, key)| SelectOption::new(key, t(key))),
        )
        .on_change(move |v, cx| {
            self.edit(cx, |a| {
                if let Action::OpenOverlay { settings, .. } = a
                    && let Some((pos, _)) = actions::POSITIONS
                        .iter()
                        .find(|(_, key)| *key == v.as_str())
                {
                    settings.position = *pos;
                }
            })
        });
        let mut body = div()
            .items_stretch()
            .gap(px(8.))
            .child(caption(app, "prototype-overlay-position"))
            .child(position);
        for (outside, key) in [
            (false, "prototype-overlay-backdrop"),
            (true, "prototype-overlay-outside"),
        ] {
            let enabled = settings
                .derived(cx, move |s| {
                    if outside {
                        s.dismiss_outside
                    } else {
                        s.backdrop
                    }
                })
                .expect("overlay");
            body = body.child(field::toggle(app, t(key), enabled, move |v, cx| {
                self.edit(cx, |a| {
                    if let Action::OpenOverlay { settings, .. } = a {
                        if outside {
                            settings.dismiss_outside = v
                        } else {
                            settings.backdrop = v
                        }
                    }
                })
            }));
        }
        body
    }

    fn controls(self, cx: &mut Context<'_>, key: &'static str) -> Div {
        let p = self.panel;
        let app = p.app;
        let empty = div();
        if key == "prototype-set-property" {
            return property::view(self, cx);
        }
        let Some(e) = cx.read(app.state).ok().and_then(|s| s.editor()) else {
            return empty;
        };
        let mut body = div().items_stretch().p(px(16.)).pb(px(24.)).gap(px(7.));
        let options: Vec<SelectOption> = match key {
            "prototype-variant-action" => {
                body = body.child(caption(app, "prototype-variant-target"));
                e.prototype_variants(p.source)
                    .into_iter()
                    .map(|(id, name)| SelectOption::new(id.to_string(), name))
                    .collect()
            }
            "prototype-navigate" | "prototype-open-overlay" => {
                body = body.child(caption(app, "prototype-frame-target"));
                e.boards
                    .iter()
                    .map(|b| SelectOption::new(b.id.to_string(), b.name.clone()))
                    .collect()
            }
            "prototype-scroll-to" => {
                body = body.child(caption(app, "prototype-element-target"));
                actions::scroll_targets(e)
                    .map(|id| SelectOption::new(id.to_string(), layers::label(e, id)))
                    .collect()
            }
            "prototype-media-control" => {
                body = body.child(caption(app, "prototype-video-target"));
                e.prototype_media_targets()
                    .map(|s| SelectOption::new(s.id.to_string(), layers::label(e, s.id)))
                    .collect()
            }
            _ => return empty,
        };
        let current = app.state.map(move |s| {
            Some(SharedString::from(match self.action(s.editor()?)? {
                Action::ChangeVariant { target } => target.to_string(),
                Action::Navigate { target }
                | Action::OpenOverlay { target, .. }
                | Action::Media { target, .. }
                | Action::ScrollTo { target } => target.to_string(),
                _ => return None,
            }))
        });
        body = body.child(
            field::select(app, current, options).on_change(move |v, cx| {
                if key == "prototype-media-control" {
                    return media::choose_target(self, v.as_str().parse()?, cx);
                }
                self.edit(cx, |action| match action {
                    Action::ChangeVariant { target } => {
                        if let Ok(id) = v.as_str().parse() {
                            *target = id
                        }
                    }
                    Action::Navigate { target }
                    | Action::OpenOverlay { target, .. }
                    | Action::ScrollTo { target } => {
                        if let Ok(id) = v.as_str().parse() {
                            *target = id
                        }
                    }
                    _ => {}
                })
            }),
        );
        if key == "prototype-open-overlay" {
            body = body.child(self.overlay(cx).mt(px(8.)));
        } else if key == "prototype-media-control" {
            body = body.child(media::controls(self, cx).mt(px(8.)));
        }
        body
    }
}

pub(super) fn view(panel: Panel, cx: &mut Context<'_>, index: usize) -> Div {
    let step = Step { panel, index };
    let c = panel.app.colors;
    let kind = panel
        .app
        .state
        .derived(cx, move |s| {
            s.editor()
                .and_then(|e| step.action(e))
                .map_or(("prototype-none", icons::PLUS), actions::label)
        })
        .expect("step type");
    ui::popup(c)
        .w(px(306.))
        .bg(c.surface)
        .child(step.header(cx, kind))
        .child_match(kind, move |&(key, _)| {
            Some(component(move |cx| step.controls(cx, key)))
        })
        .child(step.footer(cx))
}
