use super::*;
use presentation::{
    HoverExit, OverlayPosition,
    property::{Boolean, Property},
};

pub(super) fn label(action: &Action) -> (&'static str, solor::EmbeddedSvg) {
    match action {
        Action::SetProperty { .. } => ("prototype-set-property", icons::SLIDERS_HORIZONTAL),
        Action::ChangeVariant { .. } => ("prototype-variant-action", icons::DIAMOND),
        Action::Navigate { .. } => ("prototype-navigate", icons::ARROW_RIGHT),
        Action::OpenOverlay { .. } => ("prototype-open-overlay", icons::COPY),
        Action::CloseOverlay => ("prototype-close-overlay", icons::X),
        Action::Back => ("prototype-back", icons::ARROW_LEFT),
        Action::ScrollTo { .. } => ("prototype-scroll-to", icons::ARROW_DOWN_TO_LINE),
        Action::Media { .. } => ("prototype-media-control", icons::PLAY),
        Action::Multiple { .. } => ("prototype-actions", icons::PLUS),
    }
}

pub(super) const POSITIONS: [(OverlayPosition, &str); 3] = [
    (OverlayPosition::Center, "prototype-overlay-center"),
    (OverlayPosition::Bottom, "prototype-overlay-bottom"),
    (OverlayPosition::Right, "prototype-overlay-right"),
];

fn description(e: &Canvas, action: &Action) -> String {
    match action {
        Action::SetProperty { target, property } => {
            let setting = match property {
                Property::Visible(Boolean::Set(true)) => t("prototype-show").to_owned(),
                Property::Visible(Boolean::Set(false)) => t("prototype-hide").to_owned(),
                Property::Visible(Boolean::Toggle) => t("prototype-toggle").to_owned(),
                Property::Opacity(n) => {
                    format!("{} {}%", t(property.label()), field::decimal(n * 100.))
                }
                _ => t(property.label()).to_owned(),
            };
            format!("{} · {setting}", layers::label(e, *target))
        }
        Action::OpenOverlay { target, settings } => {
            let pos = POSITIONS
                .iter()
                .find(|(pos, _)| *pos == settings.position)
                .unwrap()
                .1;
            format!("{} · {}", layers::label(e, *target), t(pos))
        }
        Action::ChangeVariant { target } => {
            let id = target.to_string();
            e.pages
                .variant_set(&id)
                .map(|(_, set)| set.variants[&id].clone())
                .unwrap_or_else(|| t("prototype-missing-variant").to_owned())
        }
        Action::Media { target, command } => {
            format!("{} · {}", layers::label(e, *target), t(command.label()))
        }
        Action::Navigate { target } | Action::ScrollTo { target } => layers::label(e, *target),
        Action::Back | Action::CloseOverlay | Action::Multiple { .. } => String::new(),
    }
}

pub(super) fn scroll_targets(e: &Canvas) -> impl Iterator<Item = usize> + '_ {
    e.hierarchy
        .interactions
        .values()
        .any(|i| !i.scroll.is_none())
        .then(|| e.layer_ids())
        .into_iter()
        .flatten()
        .filter(|&id| e.scroll_target(id))
}

impl Panel {
    pub(super) fn choices(self, e: &Canvas) -> Vec<Action> {
        let mut options = vec![Action::SetProperty {
            target: self.source,
            property: Property::Visible(Boolean::Set(
                e.layer_info(self.source).is_some_and(|(s, _)| s.hidden),
            )),
        }];
        if let Some((target, _)) = e.prototype_variants(self.source).first() {
            options.push(Action::ChangeVariant { target: *target });
        }
        let frame = e.connection_frame(self.source, &e.scene_index());
        if let Some(b) = e.boards.iter().find(|b| b.id != frame).or(e.boards.first()) {
            options.push(Action::Navigate { target: b.id });
            options.push(Action::OpenOverlay {
                target: b.id,
                settings: Default::default(),
            });
        }
        options.extend([Action::Back, Action::CloseOverlay]);
        if let Some(target) = scroll_targets(e).next() {
            options.push(Action::ScrollTo { target });
        }
        if let Some(target) = e.prototype_media_targets().next() {
            options.push(Action::Media {
                target: target.id,
                command: presentation::MediaCommand::Play,
            });
        }
        options
    }

    pub(super) fn edit_steps(
        self,
        cx: &mut Context<'_>,
        f: impl FnOnce(&mut Vec<Action>),
    ) -> Result<()> {
        self.edit(cx, |item| item.edit_steps(self.trigger, f))
    }

    pub(super) fn add_menu(self, cx: &mut Context<'_>) -> Div {
        let c = self.app.colors;
        let mut menu = ui::popup(c).w(px(230.)).p(px(6.)).bg(c.surface);
        let Some(e) = cx.read(self.app.state).ok().and_then(|s| s.editor()) else {
            return menu;
        };
        let choices = self.choices(e);
        let mut group = "";
        for action in choices {
            let (key, glyph) = label(&action);
            let section = match action {
                Action::SetProperty { .. } | Action::ChangeVariant { .. } => "prototype-add-change",
                Action::Media { .. } => "prototype-add-media",
                _ => "prototype-add-navigation",
            };
            if group != section {
                group = section;
                menu = menu.child(caption(self.app, group).h(px(24.)).px(px(8.)));
            }
            let hover = cx.signal(false);
            menu = menu.child(
                row()
                    .h(px(28.))
                    .gap(px(10.))
                    .px(px(8.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .bg(hover.map(move |v| if *v { c.hover } else { rgba(0) }))
                    .on_hover(move |v, cx| cx.set(hover, v))
                    .child(icon(glyph, 13.))
                    .child(text(t(key)))
                    .on_click(move |cx| {
                        let index = cx
                            .read(self.app.state)?
                            .editor()
                            .map_or(0, |e| self.steps(e).len());
                        self.edit_steps(cx, |steps| steps.push(action.clone()))?;
                        self.open(cx, Popup::Action(index))
                    }),
            );
        }
        menu
    }

    fn card(self, cx: &mut Context<'_>, index: usize) -> Div {
        let c = self.app.colors;
        let state = self.app.state;
        let kind = state
            .derived(cx, move |s| {
                s.editor()
                    .and_then(|e| self.steps(e).get(index))
                    .map_or(("prototype-none", icons::PLUS), label)
            })
            .expect("action type");
        let summary = state
            .derived(cx, move |s| {
                let Some(e) = s.editor() else {
                    return SharedString::default();
                };
                SharedString::from(
                    self.steps(e)
                        .get(index)
                        .map(|a| description(e, a))
                        .unwrap_or_default(),
                )
            })
            .expect("action summary");
        let open = self
            .app
            .menu
            .derived(cx, move |p| self.showing(Popup::Action(index), *p))
            .expect("selected action");
        let hover = cx.signal(false);
        let bg = cx
            .derived(move |r| {
                Ok(if *r.read(open)? {
                    c.selected
                } else if *r.read(hover)? {
                    c.surface
                } else {
                    rgba(0)
                })
            })
            .expect("action background");
        let symbol = kind.derived(cx, |kind| kind.1.name()).expect("action icon");
        self.anchor(
            row()
                .h(px(56.))
                .px(px(8.))
                .gap(px(10.))
                .flex_shrink(0.)
                .border_l(px(2.))
                .rounded(px(6.))
                .bg(bg)
                .border_color(open.map(move |v| if *v { c.accent } else { rgba(0) }))
                .on_hover(move |v, cx| cx.set(hover, v))
                .child(
                    icon(symbol, 16.)
                        .text_color(open.map(move |v| if *v { c.accent } else { c.muted })),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .gap(px(3.))
                        .child(text(kind.map(|k| t(k.0))).font_weight(500).truncate())
                        .child(
                            row().display(summary.map(|s| show(!s.is_empty()))).child(
                                text(summary)
                                    .text_size(px(11.))
                                    .text_color(c.muted)
                                    .truncate(),
                            ),
                        ),
                )
                .child(text("⋯").text_color(c.muted)),
            Popup::Action(index),
        )
    }

    fn hover_exit(self, cx: &mut Context<'_>) -> Div {
        let mut options = vec![
            SelectOption::new("restore", t("prototype-hover-restore")),
            SelectOption::new("keep", t("prototype-hover-keep")),
        ];
        if let Some(e) = cx.read(self.app.state).ok().and_then(|s| s.editor()) {
            options.extend(
                e.prototype_variants(self.source)
                    .into_iter()
                    .map(|(id, name)| {
                        SelectOption::new(
                            id.to_string(),
                            rovar_i18n::message("prototype-change-variant", &[("name", name)]),
                        )
                    }),
            );
        }
        let current = self.app.state.map(move |s| {
            Some(SharedString::from(
                match s
                    .editor()
                    .and_then(|e| self.item(e))
                    .map(|i| i.hover_exit)
                    .unwrap_or_default()
                {
                    HoverExit::Restore => "restore".to_owned(),
                    HoverExit::Keep => "keep".to_owned(),
                    HoverExit::ChangeVariant { target } => target.to_string(),
                },
            ))
        });
        row()
            .justify_between()
            .child(caption(self.app, "prototype-hover-exit"))
            .child(
                div().w(px(166.)).child(
                    field::select(self.app, current, options)
                        .placeholder(t("prototype-missing-variant"))
                        .on_change(move |v, cx| {
                            let exit = match v.as_str() {
                                "restore" => HoverExit::Restore,
                                "keep" => HoverExit::Keep,
                                id => HoverExit::ChangeVariant {
                                    target: id.parse()?,
                                },
                            };
                            self.edit(cx, |i| i.hover_exit = exit)
                        }),
                ),
            )
    }

    pub(super) fn actions(self, cx: &mut Context<'_>) -> Div {
        let app = self.app;
        let c = app.colors;
        let count = app
            .state
            .derived(cx, move |s| s.editor().map_or(0, |e| self.steps(e).len()))
            .expect("action count");
        let filled = count.derived(cx, |n| *n != 0).expect("has actions");
        div()
            .items_stretch()
            .gap(px(4.))
            .flex_shrink(0.)
            .child(
                row()
                    .h(px(24.))
                    .gap(px(6.))
                    .child(heading("prototype-actions"))
                    .child(
                        text(count.map(|n| SharedString::from(n.to_string())))
                            .text_color(c.muted)
                            .text_size(px(11.)),
                    )
                    .child(div().flex_1())
                    .child_match(filled, move |&yes| {
                        yes.then(|| {
                            component(move |cx| {
                                self.anchor(
                                    button(cx, c, icons::PLUS, 15.)
                                        .size(px(26.))
                                        .text_color(c.muted),
                                    Popup::Add,
                                )
                            })
                        })
                    }),
            )
            .child_match(filled, move |&yes| {
                (!yes).then(|| {
                    self.anchor(
                        ui::center()
                            .h(px(34.))
                            .rounded(px(7.))
                            .bg(c.input)
                            .text_color(c.accent)
                            .gap(px(8.))
                            .child(icon(icons::PLUS, 14.))
                            .child(text(t("prototype-add-action"))),
                        Popup::Add,
                    )
                })
            })
            .child(
                div()
                    .items_stretch()
                    .flex_shrink(0.)
                    .keyed_children(count, move |i| component(move |cx| self.card(cx, i))),
            )
            .child_match(filled, move |&yes| {
                yes.then(|| {
                    component(move |cx| {
                        div()
                            .items_stretch()
                            .gap(px(10.))
                            .mt(px(10.))
                            .child(transition::summary(self))
                            .when(self.trigger == Trigger::Hover, |el| {
                                el.child(self.hover_exit(cx))
                            })
                    })
                })
            })
    }
}
