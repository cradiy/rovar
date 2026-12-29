//! Fill and gradient editor presentation and mutations.

use super::*;
use crate::ui::theme::Color;

#[derive(Clone, Copy)]
pub(super) struct GradientPopupLayout {
    bounds: Bounds<Pixels>,
    list_height: Pixels,
    anchor_height: Pixels,
    viewport: gpui::Size<Pixels>,
    kind: rovar_core::paint::GradientKind,
}

impl Workspace {
    pub(in crate::editor) fn field_edits_stroke(&self, index: usize) -> bool {
        match index {
            14 | 16 | 17 => true,
            5 | 6 => false,
            _ => self.inspector.stroke_editing,
        }
    }
    pub(in crate::editor) fn shape_paint_stop(&self, stroke: bool) -> usize {
        let id = if stroke == self.inspector.stroke_editing {
            self.inspector.active_stop
        } else {
            self.inspector.paint_stops[stroke as usize]
        };
        if matches!(
            self.paint_shape().unwrap().paint_mode(stroke),
            FillMode::Points(_)
        ) {
            return id.min(3);
        }
        let shape = self.paint_shape().unwrap();
        let gradient = shape.paint_gradient(stroke);
        if gradient.stop(id).is_some() {
            id
        } else {
            gradient.stops()[0].id
        }
    }
    pub(in crate::editor) fn fill_state(
        &self,
        cx: &gpui::App,
    ) -> Option<(FillMode, LinearGradient)> {
        if let Some(paint) = self.action_paint() {
            return Some((paint.mode, paint.gradient.clone()));
        }
        if let Some(text) = self.selected_text() {
            let editor = text.editor.read(cx);
            let style = editor.effective_style();
            Some((style.fill_mode, style.gradient.clone()))
        } else if let Some(shape) = self.paint_shape() {
            Some((
                shape.paint_mode(self.inspector.stroke_editing),
                shape.paint_gradient(self.inspector.stroke_editing).clone(),
            ))
        } else {
            self.paint_board()
                .map(|board| (board.fill_mode, board.gradient.clone()))
        }
    }
    pub(in crate::editor) fn mutate_gradient<R>(
        &mut self,
        change: impl FnOnce(&mut LinearGradient) -> R,
        cx: &mut Context<Self>,
    ) -> Option<R> {
        self.history.borrow_mut().break_group();
        let (_, mut gradient) = self.fill_state(cx)?;
        let result = change(&mut gradient);
        self.apply_gradient(gradient, cx);
        Some(result)
    }

    pub(in crate::editor) fn apply_gradient(
        &mut self,
        gradient: LinearGradient,
        cx: &mut Context<Self>,
    ) {
        if self.action_paint().is_some() {
            self.edit_action_paint(|board| board.gradient = gradient, cx);
        } else if self.selected_text.is_some() {
            self.change_text_style(StyleChange::Gradient(gradient), cx);
        } else if self.selected_shape.is_some() {
            let stroke = self.inspector.stroke_editing;
            self.edit_shape_paint(|shape| *shape.paint_gradient_mut(stroke) = gradient);
        } else {
            self.edit_board_paint(None, |board| board.gradient = gradient);
        }
    }
    fn gradient_kind_control(
        &self,
        selected: rovar_core::paint::GradientKind,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        use rovar_core::paint::GradientKind;
        use uic::components::dropdown::dropdown;
        let choices = [
            (
                GradientKind::Linear,
                t("gradient-linear"),
                "gradient-linear",
            ),
            (
                GradientKind::Radial,
                t("gradient-radial"),
                "gradient-radial",
            ),
            (
                GradientKind::Angular,
                t("gradient-angular"),
                "gradient-angular",
            ),
            (
                GradientKind::Diamond,
                t("gradient-diamond"),
                "gradient-diamond",
            ),
        ];
        let label = choices
            .iter()
            .find(|(kind, _, _)| *kind == selected)
            .unwrap()
            .1;
        div().flex_1().min_w_0().child(
            dropdown(&self.inspector.gradient_menu)
                .priority(1100)
                .w(px(168.))
                .min_w(px(168.))
                .p(px(4.))
                .rounded(px(8.))
                .shadow_lg()
                .bg(Color::Input.color())
                .border_color(BORDER.color())
                .text_size(px(12.))
                .text_color(TEXT.color())
                .trigger(
                    div()
                        .id("gradient-kind")
                        .debug_selector(|| "gradient-kind".into())
                        .w_full()
                        .h(px(30.))
                        .px(px(10.))
                        .rounded(px(6.))
                        .bg(Color::Input.color())
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(label)
                        .child(icon(GpuiIcons::LucideChevronDown, 14.)),
                )
                .menu(
                    div()
                        .debug_selector(|| "gradient-kind-menu".into())
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .children(choices.into_iter().map(|(kind, label, id)| {
                            div()
                                .id(id)
                                .debug_selector(move || id.into())
                                .h(px(28.))
                                .px(px(8.))
                                .rounded(px(4.))
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .cursor_pointer()
                                .hover(|s| s.bg(Color::Selected.color()))
                                .child(
                                    icon(GpuiIcons::LucideCheck, 13.)
                                        .opacity(if selected == kind { 1. } else { 0. }),
                                )
                                .child(label)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.mutate_gradient(|g| g.kind = kind, cx);
                                    this.inspector
                                        .gradient_menu
                                        .update(cx, |state, cx| state.close(window, cx));
                                    cx.notify();
                                }))
                        })),
                ),
        )
    }

    pub(in crate::editor) fn fill_controls(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let Some((mode, gradient)) = self.fill_state(cx) else {
            return div();
        };
        let action = self.action_paint().is_some();
        let text_selected = if action {
            self.action_paint_text()
        } else {
            self.selected_text.is_some()
        };
        let color_index =
            if !action && self.selected_shape.is_some() && self.inspector.stroke_editing {
                16
            } else {
                5
            };
        let alpha_index =
            if !action && self.selected_shape.is_some() && self.inspector.stroke_editing {
                17
            } else {
                6
            };
        let stop_count = gradient.stops().len();
        let stop_list_height = self.gradient_stop_list_height(&gradient, window);
        let image_allowed = if action {
            self.action_paint_image_allowed()
        } else {
            !text_selected
                && (self.selected_shape.is_none() || !self.inspector.stroke_editing)
                && self.current_image_fill().is_some()
                && self.paint_shape().is_none_or(|s| s.can_fill())
        };
        let mixed_mode = !action
            && self
                .selected_text()
                .is_some_and(|t| t.editor.read(cx).mixed(TextProperty::FillMode));
        let modes = [
            (
                FillMode::Solid,
                t("solid"),
                "fill-solid",
                GpuiIcons::LucidePaintBucket,
            ),
            (
                FillMode::Linear,
                t("gradient"),
                "fill-linear",
                GpuiIcons::LucideBlend,
            ),
            (
                FillMode::Image,
                t("shape-image"),
                "fill-image",
                GpuiIcons::LucideImage,
            ),
            (
                FillMode::Points(Default::default()),
                t("gradient-points"),
                "fill-points",
                GpuiIcons::LucidePalette,
            ),
        ];
        div()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .gap(px(8.))
            .text_size(px(12.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .pb(px(8.))
                    .border_b_1()
                    .border_color(BORDER.color())
                    .children(
                        modes
                            .into_iter()
                            .filter(|(m, _, _, _)| *m != FillMode::Image || image_allowed)
                            .filter(|(m, _, _, _)| {
                                !matches!(m, FillMode::Points(_))
                                    || (if action {
                                        self.action_paint_image_allowed()
                                    } else {
                                        !text_selected
                                            && (self.selected_shape.is_none()
                                                || !self.inspector.stroke_editing)
                                            && self
                                                .paint_shape()
                                                .is_none_or(|s| s.can_fill() && !s.kind.is_asset())
                                    })
                            })
                            .map(|(kind, label, id, glyph)| {
                                icon_button(
                                    id,
                                    label,
                                    glyph,
                                    std::mem::discriminant(&mode) == std::mem::discriminant(&kind)
                                        && !mixed_mode,
                                )
                                .on_click(cx.listener(
                                    move |this, _, window, cx| {
                                        if matches!(kind, FillMode::Points(_))
                                            && matches!(
                                                this.fill_state(cx),
                                                Some((FillMode::Points(_), _))
                                            )
                                        {
                                            return;
                                        }
                                        let surface = usize::from(
                                            this.action_paint().is_none()
                                                && this.selected_shape.is_some()
                                                && this.inspector.stroke_editing,
                                        );
                                        this.inspector.paint_popovers[surface]
                                            .focus_handle(cx)
                                            .focus(window, cx);
                                        this.history.borrow_mut().break_group();
                                        if this.action_paint().is_some() {
                                            this.edit_action_paint(|b| b.fill_mode = kind, cx);
                                        } else if this.selected_text.is_some() {
                                            this.change_text_style(StyleChange::FillMode(kind), cx);
                                        } else if this.selected_shape.is_some() {
                                            let stroke = this.inspector.stroke_editing;
                                            this.edit_shape_paint(|s| {
                                                if stroke {
                                                    s.stroke.fill_mode = kind
                                                } else {
                                                    s.fill_mode = kind
                                                }
                                            });
                                        } else {
                                            this.edit_board_paint(None, |b| b.fill_mode = kind);
                                        }
                                        this.sync_fields(cx);
                                        cx.notify();
                                    },
                                ))
                            }),
                    )
                    .child(div().flex_1())
                    .child(
                        icon_button("color-close", t("close"), GpuiIcons::LucideX, false).on_click(
                            cx.listener(|this, _, window, cx| {
                                for popover in &this.inspector.paint_popovers {
                                    popover.update(cx, |state, cx| state.close(window, cx));
                                }
                            }),
                        ),
                    ),
            )
            .when(mode == FillMode::Image, |el| {
                el.child(self.image_fill_controls(cx))
            })
            .when_some(
                match mode {
                    FillMode::Points(g) => Some(g),
                    _ => None,
                },
                |el, g| el.child(self.point_gradient_controls(g, cx)),
            )
            .when(mode == FillMode::Linear, |el| {
                el.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(self.gradient_kind_control(gradient.kind, cx))
                        .when(
                            gradient.kind != rovar_core::paint::GradientKind::Radial,
                            |el| {
                                el.child(div().w(px(74.)).child(self.paint_input_field(
                                    if text_selected && !action { 12 } else { 7 },
                                    t("angle"),
                                    cx,
                                )))
                            },
                        )
                        .child(
                            icon_button(
                                "gradient-reverse",
                                t("gradient-reverse"),
                                GpuiIcons::LucideArrowLeftRight,
                                false,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.mutate_gradient(|g| g.reverse(), cx);
                                this.sync_fields(cx);
                                cx.notify();
                            })),
                        )
                        .when(
                            gradient.kind != rovar_core::paint::GradientKind::Radial,
                            |el| {
                                el.child(
                                    icon_button(
                                        "gradient-rotate",
                                        t("rotate-quarter"),
                                        GpuiIcons::LucideRotateCw,
                                        false,
                                    )
                                    .on_click(cx.listener(
                                        |this, _, _, cx| {
                                            this.mutate_gradient(
                                                |g| g.angle = (g.angle + 90.).rem_euclid(360.),
                                                cx,
                                            );
                                            this.sync_fields(cx);
                                            cx.notify();
                                        },
                                    )),
                                )
                            },
                        ),
                )
                .child(
                    div()
                        .flex()
                        .child(self.gradient_track(false, &gradient, cx)),
                )
                .when(
                    gradient.kind == rovar_core::paint::GradientKind::Angular,
                    |el| el.child(self.gradient_seam_control(false, cx)),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(MUTED.color())
                                .child(t("stops")),
                        )
                        .child(
                            gradient_button(
                                "gradient-add",
                                t("stop-add"),
                                GpuiIcons::LucidePlus,
                                true,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(Some(id)) = this.mutate_gradient(|g| g.add_stop(), cx) {
                                    this.inspector.active_stop = id;
                                    this.sync_fields(cx);
                                    this.reveal_gradient_stop(cx);
                                    cx.notify();
                                }
                            })),
                        ),
                )
                .child(
                    div()
                        .id("gradient-stop-list")
                        .debug_selector(|| "gradient-stop-list".into())
                        .track_scroll(&self.inspector.gradient_stop_scroll)
                        .h(stop_list_height)
                        .flex_shrink_0()
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .children(gradient.stops().iter().map(|stop| {
                            let id = stop.id;
                            let active = id == self.inspector.active_stop;
                            div()
                                .id(("gradient-stop", id))
                                .debug_selector(move || format!("gradient-stop-{id}"))
                                .h(px(38.))
                                .flex_shrink_0()
                                .rounded(px(6.))
                                .p(px(3.))
                                .flex()
                                .items_center()
                                .gap(px(4.))
                                .bg(if active {
                                    Color::Selected.color()
                                } else {
                                    Color::Input.color()
                                })
                                .text_size(px(12.))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _, _, cx| {
                                        if this.inspector.active_stop != id {
                                            this.history.borrow_mut().break_group();
                                            this.inspector.active_stop = id;
                                            this.sync_fields(cx);
                                            cx.notify();
                                        }
                                    }),
                                )
                                .when(active, |el| {
                                    el.child(div().w(px(78.)).child(self.paint_input_field(
                                        if text_selected && !action { 13 } else { 8 },
                                        t("stop-position"),
                                        cx,
                                    )))
                                    .child(self.paint_input_field(color_index, t("color-hex"), cx))
                                    .child(
                                        div().w(px(70.)).child(self.paint_input_field(
                                            alpha_index,
                                            t("opacity"),
                                            cx,
                                        )),
                                    )
                                })
                                .when(!active, |el| {
                                    el.child(
                                        div()
                                            .w(px(78.))
                                            .h(px(32.))
                                            .flex()
                                            .items_center()
                                            .child(
                                                div()
                                                    .w(px(28.))
                                                    .text_center()
                                                    .text_size(px(11.))
                                                    .text_color(MUTED.color())
                                                    .child("%"),
                                            )
                                            .child(
                                                div()
                                                    .pl(px(5.))
                                                    .child(number(stop.position * 100.)),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .h(px(32.))
                                            .flex()
                                            .items_center()
                                            .child(
                                                div().px(px(7.)).child(
                                                    div()
                                                        .size(px(18.))
                                                        .bg(Color::Handle.color())
                                                        .child(
                                                            div()
                                                                .size_full()
                                                                .bg(gpui::checkerboard(
                                                                    Color::Checker.color(),
                                                                    4.,
                                                                ))
                                                                .child(div().size_full().bg(
                                                                    crate::scene::paint::color(
                                                                        stop.color,
                                                                    ),
                                                                )),
                                                        ),
                                                ),
                                            )
                                            .child(div().pl(px(5.)).child(hex(stop.color))),
                                    )
                                    .child(
                                        div()
                                            .w(px(70.))
                                            .h(px(32.))
                                            .flex()
                                            .items_center()
                                            .child(
                                                div()
                                                    .w(px(28.))
                                                    .text_center()
                                                    .text_size(px(11.))
                                                    .text_color(MUTED.color())
                                                    .child("%"),
                                            )
                                            .child(
                                                div().pl(px(5.)).child(number(stop.color.a * 100.)),
                                            ),
                                    )
                                })
                                .child(
                                    div()
                                        .id(("gradient-delete", id))
                                        .debug_selector(move || {
                                            if active {
                                                "gradient-remove".into()
                                            } else {
                                                format!("gradient-delete-{id}")
                                            }
                                        })
                                        .w(px(22.))
                                        .h(px(28.))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor_pointer()
                                        .opacity(if stop_count > 2 { 1. } else { 0.3 })
                                        .child(icon(GpuiIcons::LucideMinus, 14.))
                                        .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                            cx.stop_propagation()
                                        })
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            if let Some(true) =
                                                this.mutate_gradient(|g| g.remove_stop(id), cx)
                                            {
                                                this.sync_fields(cx);
                                                cx.notify();
                                            }
                                        })),
                                )
                        })),
                )
            })
            .when(mode != FillMode::Image, |el| {
                el.child(self.color_picker())
                    .child(
                        uic::components::color_picker::AlphaSlider::new(
                            &self.inspector.alpha_picker,
                        )
                        .h(px(12.))
                        .w_full(),
                    )
                    .when(
                        mode == FillMode::Solid || matches!(mode, FillMode::Points(_)),
                        |el| {
                            el.child(
                                div()
                                    .flex()
                                    .gap(px(6.))
                                    .child(self.paint_input_field(color_index, t("color-hex"), cx))
                                    .child(div().w(px(82.)).child(self.paint_input_field(
                                        alpha_index,
                                        t("opacity"),
                                        cx,
                                    ))),
                            )
                        },
                    )
            })
    }

    pub(in crate::editor) fn color_picker(&self) -> impl IntoElement {
        inspector_color_picker(&self.inspector.picker)
    }

    fn gradient_stop_list_height(&self, gradient: &LinearGradient, window: &Window) -> Pixels {
        let viewport = window.viewport_size();
        let capacity = self
            .inspector
            .gradient_popup_layout
            .get()
            .filter(|layout| layout.viewport == viewport && layout.kind == gradient.kind)
            .map(|layout| {
                // Grow below the current top edge so the add button stays under the pointer.
                layout.list_height
                    + (viewport.height - layout.bounds.bottom() - px(16.)).max(px(0.))
            })
            .unwrap_or_else(|| {
                viewport.height
                    - px(
                        if gradient.kind == rovar_core::paint::GradientKind::Angular {
                            520.
                        } else {
                            482.
                        },
                    )
            });
        px(gradient.stops().len() as f32 * 42. - 4.).min(capacity.max(px(38.)))
    }

    pub(in crate::editor) fn color_panel(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let gradient = self.fill_state(cx).and_then(|(mode, gradient)| {
            (mode == FillMode::Linear).then(|| {
                (
                    gradient.kind,
                    self.gradient_stop_list_height(&gradient, window),
                )
            })
        });
        let layout = self.inspector.gradient_popup_layout.clone();
        let viewport = window.viewport_size();
        let anchor_height = gradient.and_then(|(kind, list_height)| {
            layout
                .get()
                .filter(|old| old.viewport == viewport && old.kind == kind)
                .map(|old| {
                    old.anchor_height
                        .max(old.bounds.size.height - old.list_height + list_height)
                })
        });
        let panel = layers::glass_surface()
            .id("color-panel")
            .debug_selector(|| "color-panel".into())
            .w(px(336.))
            .max_h(window.viewport_size().height - px(32.))
            .overflow_y_scroll()
            .p(px(14.))
            .rounded(px(12.))
            .border_1()
            .border_color(BORDER.color())
            .shadow_lg()
            .text_color(TEXT.color())
            .text_size(px(12.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .when(
                self.action_paint().is_none() && !self.multi_selection.is_empty(),
                |el| {
                    el.child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(
                                if self.selected_shape.is_some() && self.inspector.stroke_editing {
                                    t("stroke")
                                } else {
                                    t("fill")
                                },
                            )
                            .child(
                                icon_button("color-close", t("close"), GpuiIcons::LucideX, false)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        for popover in &this.inspector.paint_popovers {
                                            popover.update(cx, |state, cx| state.close(window, cx));
                                        }
                                    })),
                            ),
                    )
                },
            )
            .when(
                self.action_paint().is_none() && !self.multi_selection.is_empty(),
                |el| el.child(self.color_picker()),
            )
            .when(
                self.action_paint().is_some() || self.multi_selection.is_empty(),
                |el| el.child(self.fill_controls(window, cx)),
            );
        let surface =
            div()
                .flex_shrink_0()
                .child(panel)
                .on_paint_before_children(move |bounds, _, _, _| {
                    layout.set(gradient.map(|(kind, list_height)| GradientPopupLayout {
                        bounds,
                        list_height,
                        anchor_height: anchor_height.unwrap_or(bounds.size.height),
                        viewport,
                        kind,
                    }));
                });
        // Keep the collision anchor stable while only the visible surface shrinks.
        div()
            .w(px(336.))
            .flex()
            .flex_col()
            .when_some(anchor_height, |el, height| el.h(height))
            .child(surface)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &gpui::MouseDownEvent, window, cx| {
                    if this
                        .inspector
                        .gradient_popup_layout
                        .get()
                        .is_some_and(|layout| !layout.bounds.contains(&event.position))
                    {
                        for popover in &this.inspector.paint_popovers {
                            popover.update(cx, |p, cx| p.close(window, cx));
                        }
                        cx.stop_propagation();
                    }
                }),
            )
    }
}

fn gradient_button(
    id: &'static str,
    label: &'static str,
    glyph: GpuiIcons,
    enabled: bool,
) -> gpui::Stateful<Div> {
    icon_button(id, label, glyph, false).when(!enabled, |el| el.opacity(0.3))
}
