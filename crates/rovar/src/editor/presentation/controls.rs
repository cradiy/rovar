use super::*;
use crate::scene::presentation::property::Boolean;
use uic::components::dropdown::{DropdownPlacement, dropdown};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Menu {
    Action,
    AddAction,
    Target,
    MediaControl,
}

pub(super) fn action_label(action: &Option<Action>) -> &'static str {
    match action {
        None => "prototype-none",
        Some(Action::Navigate { .. }) => "prototype-navigate",
        Some(Action::OpenOverlay { .. }) => "prototype-open-overlay",
        Some(Action::CloseOverlay) => "prototype-close-overlay",
        Some(Action::Back) => "prototype-back",
        Some(Action::ChangeVariant { .. }) => "prototype-variant-action",
        Some(Action::Media { .. }) => "prototype-media-control",
        Some(Action::SetProperty { .. }) => "prototype-set-property",
        Some(Action::ScrollTo { .. }) => "prototype-scroll-to",
        Some(Action::Multiple { .. }) => "prototype-actions",
    }
}

impl Workspace {
    pub(super) fn set_start(
        &mut self,
        start: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.preview_read_only()
            || self.hierarchy.start == start
            || start.is_some_and(|id| !self.boards.iter().any(|b| b.id == id))
        {
            return;
        }
        self.suspend(window, cx);
        let before = self.snapshot_hierarchy();
        self.hierarchy.start = start;
        self.history.borrow_mut().record(vec![before], None);
        cx.notify();
    }

    pub(super) fn set_click(
        &mut self,
        id: usize,
        action: Option<Action>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_prototype_action(id, Trigger::Click, action, window, cx);
    }

    pub(in crate::editor) fn set_prototype_action(
        &mut self,
        id: usize,
        trigger: Trigger,
        action: Option<Action>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.preview_read_only()
            || !self.layer_editable(id)
            || self.prototype_action(id, trigger) == action
            || action.as_ref().is_some_and(|a| {
                a.remap(|target| {
                    match a {
                        Action::SetProperty { property, .. } => {
                            property.supports(&self.snapshot_page(cx), target)
                        }
                        Action::ScrollTo { .. } => self.layer_ids().contains(&target),
                        Action::Media { command, .. } => self
                            .shapes
                            .iter()
                            .any(|s| s.id == target && command.supports(s.kind)),
                        _ => self.boards.iter().any(|b| b.id == target),
                    }
                    .then_some(target)
                })
                .is_none()
            })
            || matches!(action, Some(Action::ChangeVariant { target }) if !self.prototype_variants(id).iter().any(|(id, _)| *id == target))
        {
            return;
        }
        let mut actions = self
            .hierarchy
            .interactions
            .get(&id)
            .and_then(|i| i.get(trigger))
            .map_or_else(Vec::new, Action::into_steps);
        let index = self.prototype_action_index(id, trigger).min(actions.len());
        if let Some(action) = action {
            if index == actions.len() {
                actions.push(action);
            } else {
                actions[index] = action;
            }
        } else if index < actions.len() {
            actions.remove(index);
        }
        self.write_prototype_actions(id, trigger, actions, window, cx);
    }

    pub(in crate::editor) fn presentation_controls(
        &self,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let ids = self.selection_ids();
        let selected = (ids.len() == 1).then(|| *ids.first().unwrap());
        let mut section = div()
            .id("prototype-controls")
            .debug_selector(|| "prototype-controls".into())
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .child(
                div()
                    .mx(px(16.))
                    .pt(px(12.))
                    .pb(px(18.))
                    .flex_shrink_0()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(authoring::caption(t("prototype-start")))
                    .child(self.presentation_menu(None, Menu::Action, cx)),
            );
        if let Some(id) = selected {
            let trigger = self.presentation.trigger;
            let action = self
                .hierarchy
                .interactions
                .get(&id)
                .and_then(|i| i.get(trigger));
            section = section
                .child(
                    authoring::section()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .child(
                                    icon(
                                        if self.hierarchy.components.contains_key(&id) {
                                            GpuiIcons::LucideDiamond
                                        } else {
                                            GpuiIcons::LucideMousePointer2
                                        },
                                        15.,
                                    )
                                    .text_color(ACCENT.color()),
                                )
                                .child(
                                    div()
                                        .min_w_0()
                                        .flex_1()
                                        .flex()
                                        .flex_col()
                                        .gap(px(4.))
                                        .child(
                                            div()
                                                .text_size(px(12.))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .truncate()
                                                .child(self.layer_name(id, cx)),
                                        )
                                        .when_some(
                                            self.hierarchy.components.get(&id),
                                            |el, binding| {
                                                el.child(authoring::caption(t(if binding.master {
                                                    "prototype-main-component"
                                                } else {
                                                    "prototype-instance"
                                                })))
                                            },
                                        ),
                                ),
                        )
                        .child(
                            div()
                                .p(px(2.))
                                .rounded(px(7.))
                                .bg(Color::Workspace.color())
                                .flex()
                                .gap(px(2.))
                                .children([Trigger::Click, Trigger::Hover].map(|trigger| {
                                    let key = if trigger == Trigger::Click {
                                        "prototype-click"
                                    } else {
                                        "prototype-hover"
                                    };
                                    div()
                                        .id(key)
                                        .debug_selector(move || key.into())
                                        .flex_1()
                                        .h(px(26.))
                                        .rounded(px(5.))
                                        .text_size(px(12.))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .gap(px(6.))
                                        .cursor_pointer()
                                        .bg(if self.presentation.trigger == trigger {
                                            Color::Selected.color()
                                        } else {
                                            Color::Transparent.color()
                                        })
                                        .child(t(key))
                                        .when(
                                            self.hierarchy
                                                .interactions
                                                .get(&id)
                                                .and_then(|i| i.get(trigger))
                                                .is_some(),
                                            |el| {
                                                el.child(
                                                    div()
                                                        .size(px(5.))
                                                        .rounded_full()
                                                        .bg(ACCENT.color()),
                                                )
                                            },
                                        )
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.commit_transition_duration(window, cx);
                                            this.close_action_editor(window, cx);
                                            this.presentation
                                                .transition_editor
                                                .update(cx, |state, cx| state.close(window, cx));
                                            this.cancel_gesture(window, cx);
                                            this.presentation.trigger = trigger;
                                            cx.notify();
                                        }))
                                })),
                        )
                        .child(self.action_cards(id, trigger, cx))
                        .when(
                            action.is_some()
                                && !matches!(
                                    action,
                                    Some(Action::Media { .. } | Action::ScrollTo { .. })
                                ),
                            |el| el.child(self.transition_summary(id, trigger, cx)),
                        )
                        .when(trigger == Trigger::Hover && action.is_some(), |el| {
                            el.child(self.hover_exit_controls(id, cx))
                        }),
                )
                .child(self.prototype_scroll_controls(id, cx));
        } else {
            section = section.child(
                div()
                    .p(px(14.))
                    .text_size(px(12.))
                    .text_color(MUTED.color())
                    .child(t("prototype-select")),
            );
        }
        section
    }

    pub(super) fn action_editor(
        &self,
        id: usize,
        trigger: Trigger,
        action: Option<Action>,
        cx: &mut Context<Self>,
    ) -> Div {
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .when(
                matches!(
                    action,
                    Some(
                        Action::Navigate { .. }
                            | Action::OpenOverlay { .. }
                            | Action::ChangeVariant { .. }
                            | Action::Media { .. }
                            | Action::SetProperty { .. }
                            | Action::ScrollTo { .. }
                    )
                ),
                |el| {
                    el.child(div().text_size(px(11.)).text_color(MUTED.color()).child(t(
                        if matches!(action, Some(Action::ChangeVariant { .. })) {
                            "prototype-variant-target"
                        } else if matches!(action, Some(Action::Media { .. })) {
                            "prototype-video-target"
                        } else if matches!(
                            action,
                            Some(Action::SetProperty { .. } | Action::ScrollTo { .. })
                        ) {
                            "prototype-element-target"
                        } else {
                            "prototype-frame-target"
                        },
                    )))
                    .child(self.presentation_menu(
                        Some(id),
                        Menu::Target,
                        cx,
                    ))
                },
            )
            .child(self.overlay_controls(id, trigger, cx))
            .children(self.media_action_controls(id, trigger, action.clone(), cx))
            .children(self.property_action_controls(id, trigger, &action, cx))
    }

    pub(super) fn presentation_menu(
        &self,
        source: Option<usize>,
        menu: Menu,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let target_menu = menu == Menu::Target;
        let control_menu = menu == Menu::MediaControl;
        let add = menu == Menu::AddAction;
        let index = if add {
            7
        } else if control_menu {
            5
        } else if target_menu {
            4
        } else {
            usize::from(source.is_some())
        };
        let trigger = self.presentation.trigger;
        let action = source.and_then(|id| self.prototype_action(id, trigger));
        let target = if source.is_none() {
            self.hierarchy.start
        } else if let Some(
            Action::Navigate { target }
            | Action::OpenOverlay { target, .. }
            | Action::Media { target, .. }
            | Action::SetProperty { target, .. }
            | Action::ScrollTo { target },
        ) = action
        {
            Some(target)
        } else {
            None
        };
        let empty = t(if source.is_none() {
            "prototype-auto"
        } else {
            "prototype-none"
        });
        let label = if control_menu && let Some(Action::Media { command, .. }) = action {
            t(media::label(command)).to_owned()
        } else if source.is_some() && !target_menu {
            t(action_label(&action)).to_owned()
        } else if let Some(Action::ChangeVariant { target }) = action {
            self.pages
                .component_sets
                .values()
                .find_map(|set| set.variants.get(&target.to_string()))
                .cloned()
                .unwrap_or_else(|| t("prototype-missing-variant").into())
        } else if let Some(
            Action::Media { target, .. }
            | Action::SetProperty { target, .. }
            | Action::ScrollTo { target },
        ) = action
        {
            self.layer_name(target, cx)
        } else {
            target
                .and_then(|id| self.boards.iter().find(|b| b.id == id))
                .map_or_else(|| empty.to_owned(), |b| b.name.clone())
        };
        let mut options = Vec::new();
        if source.is_none() {
            options.push((0usize, empty.to_owned(), None));
        }
        if source.is_none()
            || (target_menu
                && !matches!(
                    action,
                    Some(
                        Action::ChangeVariant { .. }
                            | Action::Media { .. }
                            | Action::SetProperty { .. }
                            | Action::ScrollTo { .. }
                    )
                ))
        {
            options.extend(
                self.boards
                    .iter()
                    .filter(|b| !b.layer.hidden)
                    .enumerate()
                    .map(|(i, b)| {
                        (
                            i + 2,
                            b.name.clone(),
                            Some(match action {
                                Some(Action::OpenOverlay { settings, .. }) => Action::OpenOverlay {
                                    target: b.id,
                                    settings,
                                },
                                _ => Action::Navigate { target: b.id },
                            }),
                        )
                    }),
            );
        }
        if let Some(source) = source {
            let variants = self.prototype_variants(source);
            if control_menu && let Some(Action::Media { target, command }) = action {
                options.extend(
                    media::COMMANDS
                        .into_iter()
                        .enumerate()
                        .filter(|(_, default)| {
                            self.shapes
                                .iter()
                                .any(|s| s.id == target && default.supports(s.kind))
                        })
                        .map(|(key, default)| {
                            let command = if media::label(default) == media::label(command) {
                                command
                            } else {
                                default
                            };
                            (
                                key,
                                t(media::label(command)).to_owned(),
                                Some(Action::Media { target, command }),
                            )
                        }),
                );
            } else if target_menu && matches!(action, Some(Action::ScrollTo { .. })) {
                options.extend(
                    self.prototype_scroll_targets(cx)
                        .into_iter()
                        .enumerate()
                        .map(|(i, (target, name))| (i, name, Some(Action::ScrollTo { target }))),
                );
            } else if target_menu && let Some(Action::SetProperty { ref property, .. }) = action {
                let page = self.snapshot_page(cx);
                options.extend(
                    self.prototype_property_targets(cx)
                        .into_iter()
                        .enumerate()
                        .map(|(i, (target, name))| {
                            let property = if property.supports(&page, target) {
                                property.clone()
                            } else {
                                crate::scene::presentation::property::Property::Visible(
                                    Boolean::Set(true),
                                )
                            };
                            (i, name, Some(Action::SetProperty { target, property }))
                        }),
                );
            } else if target_menu && let Some(Action::Media { command, .. }) = action {
                options.extend(self.prototype_media(cx).into_iter().enumerate().map(
                    |(i, (target, name))| {
                        let command = if self
                            .shapes
                            .iter()
                            .any(|s| s.id == target && command.supports(s.kind))
                        {
                            command
                        } else {
                            MediaCommand::Toggle
                        };
                        (i, name, Some(Action::Media { target, command }))
                    },
                ));
            } else if target_menu && matches!(action, Some(Action::ChangeVariant { .. })) {
                options.extend(
                    variants.into_iter().enumerate().map(|(i, (target, name))| {
                        (i, name, Some(Action::ChangeVariant { target }))
                    }),
                );
            } else if !target_menu {
                let property_action = match &action {
                    Some(action @ Action::SetProperty { .. }) => action.clone(),
                    _ => Action::SetProperty {
                        target: source,
                        property: crate::scene::presentation::property::Property::Visible(
                            Boolean::Set(false),
                        ),
                    },
                };
                options.push((
                    7,
                    t("prototype-set-property").to_owned(),
                    Some(property_action),
                ));
                if let Some((target, _)) = self.prototype_scroll_targets(cx).first() {
                    options.push((
                        8,
                        t("prototype-scroll-to").to_owned(),
                        Some(Action::ScrollTo { target: *target }),
                    ));
                }
                if !add {
                    options.push((0, t("prototype-none").to_owned(), None));
                }
                options.push((1, t("prototype-back").to_owned(), Some(Action::Back)));
                let board = target
                    .filter(|id| self.boards.iter().any(|b| b.id == *id && !b.layer.hidden))
                    .or_else(|| {
                        self.boards
                            .iter()
                            .find(|b| {
                                !b.layer.hidden
                                    && b.id != source
                                    && !self.ancestors(source).contains(&b.id)
                            })
                            .map(|b| b.id)
                    })
                    .or_else(|| self.boards.iter().find(|b| !b.layer.hidden).map(|b| b.id));
                if let Some(target) = board {
                    options.push((
                        2,
                        t("prototype-navigate").to_owned(),
                        Some(Action::Navigate { target }),
                    ));
                    let settings = match action {
                        Some(Action::OpenOverlay { settings, .. }) => settings,
                        _ => Default::default(),
                    };
                    options.push((
                        3,
                        t("prototype-open-overlay").to_owned(),
                        Some(Action::OpenOverlay { target, settings }),
                    ));
                }
                options.push((
                    4,
                    t("prototype-close-overlay").to_owned(),
                    Some(Action::CloseOverlay),
                ));
                let variant = match action {
                    Some(Action::ChangeVariant { target }) => Some(target),
                    _ => variants.first().map(|(id, _)| *id),
                };
                if let Some(target) = variant {
                    options.push((
                        5,
                        t("prototype-variant-action").to_owned(),
                        Some(Action::ChangeVariant { target }),
                    ));
                }
                let targets = self.prototype_media(cx);
                let media_target = match action {
                    Some(Action::Media { target, .. })
                        if targets.iter().any(|(id, _)| *id == target) =>
                    {
                        Some(target)
                    }
                    _ => targets.first().map(|(id, _)| *id),
                };
                if let Some(target) = media_target {
                    let command = match action {
                        Some(Action::Media { command, .. }) => command,
                        _ => MediaCommand::Play,
                    };
                    options.push((
                        6,
                        t("prototype-media-control").to_owned(),
                        Some(Action::Media { target, command }),
                    ));
                }
            }
        }
        let default_trigger = div()
            .id(if control_menu {
                "prototype-media-menu"
            } else if target_menu {
                "prototype-target-menu"
            } else if source.is_some() {
                "prototype-click-menu"
            } else {
                "prototype-start-menu"
            })
            .debug_selector(move || {
                if control_menu {
                    "prototype-media-menu".into()
                } else if target_menu {
                    "prototype-target-menu".into()
                } else if source.is_some() {
                    "prototype-click-menu".into()
                } else {
                    "prototype-start-menu".into()
                }
            })
            .h(px(34.))
            .w_full()
            .min_w_0()
            .px(px(10.))
            .rounded(px(6.))
            .bg(if menu == Menu::Action && source.is_some() {
                Color::Transparent.color()
            } else {
                Color::Input.color()
            })
            .flex()
            .items_center()
            .gap(px(8.))
            .cursor_pointer()
            .text_size(px(12.))
            .text_color(TEXT.color())
            .hover(|s| s.bg(Color::Hover.color()))
            .child(div().flex_1().min_w_0().truncate().child(label))
            .child(icon(GpuiIcons::LucideChevronDown, 12.));
        let trigger_element = if add {
            let empty = source.is_some_and(|id| self.prototype_actions(id, trigger).is_empty());
            inspector::icon_button(
                "prototype-add-action",
                t("prototype-add-action"),
                GpuiIcons::LucidePlus,
                false,
            )
            .size(px(26.))
            .when(empty, |el| {
                el.w_full()
                    .h(px(34.))
                    .px(px(10.))
                    .gap(px(8.))
                    .bg(Color::Input.color())
                    .text_size(px(12.))
                    .text_color(ACCENT.color())
                    .child(t("prototype-add-action"))
            })
            .into_any_element()
        } else {
            default_trigger.into_any_element()
        };
        if add {
            options.sort_by_key(|(key, _, _)| match key {
                7 => 0,
                5 => 1,
                2 => 2,
                1 => 3,
                3 => 4,
                4 => 5,
                8 => 6,
                _ => 7,
            });
        }
        let mut category = None;
        dropdown(&self.presentation.menus[index])
            .placement(DropdownPlacement::BottomStart)
            .w(px(230.))
            .p(px(5.))
            .rounded(px(10.))
            .bg(Color::Input.color())
            .border_1()
            .border_color(BORDER.color())
            .shadow_lg()
            .text_size(px(12.))
            .text_color(TEXT.color())
            .trigger(trigger_element)
            .menu(
                div()
                    .id(("prototype-options", index))
                    .max_h(px(300.))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
                    .children(options.into_iter().map(|(key, label, option)| {
                        let current = if add {
                            false
                        } else if control_menu {
                            option == action
                        } else if source.is_some() && !target_menu {
                            action_label(&option) == action_label(&action)
                        } else if source.is_some() {
                            option == action
                        } else {
                            option == target.map(|target| Action::Navigate { target })
                        };
                        let group = match key {
                            7 | 5 => "prototype-add-change",
                            6 => "prototype-add-media",
                            _ => "prototype-add-navigation",
                        };
                        let heading = add && category != Some(group);
                        category = Some(group);
                        let row = div()
                            .id(("prototype-option", key))
                            .debug_selector(move || format!("prototype-option-{index}-{key}"))
                            .h(px(28.))
                            .flex_shrink_0()
                            .px(px(8.))
                            .rounded(px(5.))
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .cursor_pointer()
                            .when(current, |el| {
                                el.bg(Color::Selected.color()).text_color(ACCENT.color())
                            })
                            .hover(|s| s.bg(Color::Hover.color()))
                            .child(div().w(px(16.)).children(if add {
                                Some(icon(authoring::glyph(option.as_ref()), 14.))
                            } else {
                                current.then(|| icon(GpuiIcons::LucideCheck, 14.))
                            }))
                            .child(div().flex_1().min_w_0().truncate().child(label))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.presentation.menus[index]
                                    .update(cx, |menu, cx| menu.close(window, cx));
                                if let Some(id) = source {
                                    if option.is_none() {
                                        this.remove_prototype_action(
                                            id,
                                            trigger,
                                            this.prototype_action_index(id, trigger),
                                            window,
                                            cx,
                                        );
                                        return;
                                    }
                                    if add {
                                        let count = this.prototype_actions(id, trigger).len();
                                        this.select_action(id, trigger, count, window, cx);
                                    }
                                    if trigger == Trigger::Click {
                                        this.set_click(id, option.clone(), window, cx);
                                    } else {
                                        this.set_prototype_action(
                                            id,
                                            trigger,
                                            option.clone(),
                                            window,
                                            cx,
                                        );
                                    }
                                } else {
                                    this.set_start(
                                        option.as_ref().and_then(|a| {
                                            if let Action::Navigate { target } = a {
                                                Some(*target)
                                            } else {
                                                None
                                            }
                                        }),
                                        window,
                                        cx,
                                    );
                                }
                            }));
                        div()
                            .flex_shrink_0()
                            .when(heading, |el| {
                                el.child(
                                    div()
                                        .px(px(8.))
                                        .pt(px(9.))
                                        .pb(px(5.))
                                        .text_size(px(10.))
                                        .text_color(MUTED.color())
                                        .child(t(group)),
                                )
                            })
                            .child(row)
                    })),
            )
    }
}
