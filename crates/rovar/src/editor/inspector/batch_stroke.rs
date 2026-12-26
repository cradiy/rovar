use super::effects::button;
use super::*;
use crate::scene::paint::PaintBackground;
use crate::scene::shape::Stroke;
use std::collections::{BTreeMap, BTreeSet};
use uic::components::popover::PopoverState;

pub(super) struct Controls {
    page: String,
    targets: Vec<(usize, usize)>,
    shared: Option<Stroke>,
    inputs: [Entity<TextInput>; 2],
    picker: Entity<ColorPickerState>,
    pub(super) popover: Entity<PopoverState>,
    _subscriptions: Vec<Subscription>,
}

impl Workspace {
    pub(super) fn sync_batch_stroke(
        &mut self,
        ids: &BTreeSet<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.multi_selection.is_empty() || ids.is_empty() {
            self.inspector.batch_stroke = None;
            return;
        }
        let mut targets = Vec::new();
        let mut shared = None;
        for s in &self.model.shapes {
            if !ids.contains(&s.id) || s.kind.is_asset() {
                continue;
            }
            let top = s.stroke_layers.last().unwrap_or(&s.stroke);
            if targets.is_empty() {
                shared = top.enabled.then_some(top);
            } else if shared != Some(top) {
                shared = None;
            }
            targets.push((s.id, s.stroke_layers.len()));
        }
        if targets.is_empty() {
            self.inspector.batch_stroke = None;
            return;
        }
        let controls = &mut self.inspector.batch_stroke;
        if controls.as_ref().is_none_or(|c| {
            c.page != self.model.pages.active
                || c.targets != targets
                || c.shared.is_some() != shared.is_some()
        }) {
            let mut subscriptions = Vec::new();
            let inputs = std::array::from_fn(|field| {
                let input = cx.new(TextInput::new);
                subscriptions.push(cx.subscribe(
                    &input,
                    move |this, input, event: &InputEvent, cx| {
                        if field == 1 && matches!(event, InputEvent::Change(_)) {
                            if input.read(cx).value() == *event.text() && this.gesture.is_none() {
                                this.apply_batch_stroke(field, &input, cx);
                            }
                        } else if matches!(event, InputEvent::Submit(_)) {
                            this.apply_batch_stroke(field, &input, cx);
                            this.history.borrow_mut().break_group();
                        }
                    },
                ));
                let source = input.clone();
                subscriptions.push(cx.on_blur(
                    &input.focus_handle(cx),
                    window,
                    move |this, _, cx| {
                        if field == 0 {
                            this.apply_batch_stroke(field, &source, cx);
                        } else {
                            this.history.borrow_mut().break_group();
                            cx.notify();
                        }
                    },
                ));
                input
            });
            let picker = cx.new(|cx| {
                ColorPickerState::new(
                    shared.map_or_else(|| rgb(0), |s| crate::scene::paint::color(s.color)),
                    cx,
                )
            });
            subscriptions.push(cx.subscribe(
                &picker,
                |this, picker, event: &ColorPickerEvent, cx| {
                    let Some(c) = &this.inspector.batch_stroke else {
                        return;
                    };
                    if c.picker != picker || c.page != this.pages.active {
                        return;
                    }
                    let (ColorPickerEvent::Preview(color) | ColorPickerEvent::Commit(color)) =
                        *event;
                    let color = crate::scene::paint::from_color(color);
                    let ids = c.targets.iter().map(|(id, _)| *id).collect();
                    this.history
                        .borrow_mut()
                        .set_scope(Group::StrokeColor(ids), true);
                    this.edit_batch_stroke(
                        |s| {
                            let stroke = s.stroke_layers.last_mut().unwrap_or(&mut s.stroke);
                            if stroke.fill_mode == FillMode::Solid && stroke.color != color {
                                stroke.color = color;
                                stroke.color_style = None;
                            }
                        },
                        cx,
                    );
                    this.history.borrow_mut().clear_scope();
                    if matches!(event, ColorPickerEvent::Commit(_)) {
                        this.history.borrow_mut().break_group();
                    }
                },
            ));
            *controls = Some(Controls {
                page: self.model.pages.active.clone(),
                targets,
                shared: None,
                inputs,
                picker,
                popover: cx.new(|cx| PopoverState::new(window, cx)),
                _subscriptions: subscriptions,
            });
        }
        let controls = controls.as_mut().unwrap();
        if let Some(stroke) = shared {
            if controls
                .shared
                .as_ref()
                .is_some_and(|s| s.color != stroke.color)
            {
                controls.picker.update(cx, |p, cx| {
                    p.set_value(crate::scene::paint::color(stroke.color), cx)
                });
            }
            for (input, value) in controls
                .inputs
                .iter()
                .zip([hex(stroke.color), number(stroke.width)])
            {
                if !input.focus_handle(cx).is_focused(window)
                    && input.read(cx).value().as_ref() != value
                {
                    input.update(cx, |input, cx| input.set_value(value, cx));
                }
            }
        }
        controls.shared = shared.cloned();
    }

    pub(in crate::editor) fn batch_stroke_width(&self) -> Option<f32> {
        let id = self.inspector.batch_stroke.as_ref()?.targets.first()?.0;
        let shape = self.shapes.iter().find(|s| s.id == id)?;
        Some(shape.stroke_layers.last().unwrap_or(&shape.stroke).width)
    }

    fn begin_batch_stroke_scrub(
        &mut self,
        event: &gpui::MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.gesture.is_none()
            && !self.preview_read_only()
            && let Some(original) = self.batch_stroke_width()
        {
            self.begin(
                GestureKind::BatchStrokeWidth { original },
                event.position,
                event.button,
                window,
                cx,
            );
            self.history.borrow_mut().begin_preview();
        }
    }

    pub(in crate::editor) fn scrub_batch_stroke_width(
        &mut self,
        original: f32,
        delta: f32,
        shift: bool,
        cx: &mut Context<Self>,
    ) {
        if delta.abs() < 3. && !self.history.borrow().can_merge(None) {
            return;
        }
        let width = Property::StrokeWidth.scrub(original, delta, shift);
        if self.batch_stroke_width() != Some(width) {
            self.set_batch_stroke_width(width, cx);
        }
    }

    fn set_batch_stroke_width(&mut self, width: f32, cx: &mut Context<Self>) {
        self.edit_batch_stroke(
            |shape| {
                shape
                    .stroke_layers
                    .last_mut()
                    .unwrap_or(&mut shape.stroke)
                    .width = width;
            },
            cx,
        );
    }

    fn edit_batch_stroke(&mut self, edit: impl Fn(&mut Shape), cx: &mut Context<Self>) {
        if self
            .gesture
            .is_some_and(|g| !matches!(g.kind, GestureKind::BatchStrokeWidth { .. }))
            || self.preview_read_only()
            || self.multi_selection.is_empty()
        {
            return;
        }
        let ids = self.appearance_targets();
        let Some(controls) = &self.inspector.batch_stroke else {
            return;
        };
        if self.pages.active != controls.page
            || self
                .shapes
                .iter()
                .filter(|s| ids.contains(&s.id) && !s.kind.is_asset())
                .map(|s| (s.id, s.stroke_layers.len()))
                .ne(controls.targets.iter().copied())
        {
            return;
        }
        // The first drag update already saved the complete inverse.
        if self.history.borrow().is_previewing() && self.history.borrow().can_merge(None) {
            for shape in &mut self.shapes {
                if ids.contains(&shape.id) && !shape.kind.is_asset() {
                    edit(shape);
                }
            }
            self.history.borrow_mut().mark_changed();
            cx.notify();
            return;
        }
        let mut values = BTreeMap::new();
        for shape in &mut self.shapes {
            if !ids.contains(&shape.id) || shape.kind.is_asset() {
                continue;
            }
            let before = (shape.stroke.clone(), shape.stroke_layers.clone());
            edit(shape);
            if shape.stroke != before.0 || shape.stroke_layers != before.1 {
                values.insert(shape.id, before);
            }
        }
        if !values.is_empty() {
            let change = Change::Strokes {
                values,
                selection: self.selection_ids(),
            };
            self.history.borrow_mut().record(vec![change], None);
            cx.notify();
        }
    }

    fn apply_batch_stroke(
        &mut self,
        field: usize,
        input: &Entity<TextInput>,
        cx: &mut Context<Self>,
    ) {
        let Some(c) = &self.inspector.batch_stroke else {
            return;
        };
        if c.page != self.pages.active || c.inputs[field] != *input || c.shared.is_none() {
            return;
        }
        let value = input.read(cx).value().to_string();
        if field == 1 {
            if let Ok(width) = value.trim().parse::<f32>()
                && Property::StrokeWidth.accepts_number(width)
                && self
                    .batch_stroke_width()
                    .is_some_and(|current| number(current) != value)
            {
                let ids = c.targets.iter().map(|(id, _)| *id).collect();
                self.history
                    .borrow_mut()
                    .set_scope(Group::SelectionProperty(ids, Property::StrokeWidth), false);
                self.set_batch_stroke_width(width, cx);
                self.history.borrow_mut().clear_scope();
            }
            return;
        }
        self.edit_batch_stroke(
            |s| {
                let stroke = s.stroke_layers.last_mut().unwrap_or(&mut s.stroke);
                let value = value.trim().trim_start_matches('#');
                if stroke.fill_mode == FillMode::Solid
                    && value.len() == 6
                    && value.bytes().all(|b| b.is_ascii_hexdigit())
                    && let Ok(rgb_value) = u32::from_str_radix(value, 16)
                    && hex(stroke.color) != value.to_ascii_uppercase()
                {
                    let alpha = stroke.color.a;
                    stroke.color = rovar_core::paint::rgb(rgb_value);
                    stroke.color.a = alpha;
                    stroke.color_style = None;
                }
            },
            cx,
        );
    }

    pub(in crate::editor) fn batch_stroke_controls(&self, cx: &mut Context<Self>) -> Option<Div> {
        let c = self.inspector.batch_stroke.as_ref()?;
        let field = |index: usize| {
            inspector_input(&c.inputs[index])
                .flex_1()
                .min_w_0()
                .h(px(30.))
                .px(px(4.))
                .py_0()
                .rounded(px(5.))
                .bg(Color::Transparent.color())
                .border_color(Color::Transparent.color())
        };
        let row = || {
            div()
                .flex()
                .items_center()
                .h(px(32.))
                .px(px(8.))
                .gap(px(6.))
                .rounded(px(8.))
                .bg(Color::Input.color())
                .text_size(px(12.))
                .text_color(MUTED.color())
        };
        let header = div()
            .flex()
            .items_center()
            .gap(px(2.))
            .child(
                div()
                    .flex_1()
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(t("stroke")),
            )
            .when_some(c.shared.as_ref(), |el, stroke| {
                let eye = if stroke.hidden {
                    GpuiIcons::LucideEyeOff
                } else {
                    GpuiIcons::LucideEye
                };
                el.child(button("batch-stroke-toggle", eye).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.edit_batch_stroke(
                            |s| {
                                let stroke = s.stroke_layers.last_mut().unwrap_or(&mut s.stroke);
                                stroke.hidden = !stroke.hidden;
                            },
                            cx,
                        );
                    },
                )))
                .child(
                    button("batch-stroke-remove", GpuiIcons::LucideMinus).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.edit_batch_stroke(
                                |s| {
                                    if s.stroke_layers.pop().is_none() {
                                        s.stroke = Stroke::default();
                                    }
                                },
                                cx,
                            );
                        },
                    )),
                )
                .child(div().w(px(1.)).h(px(14.)).mx(px(4.)).bg(BORDER.color()))
            })
            .child(
                button("batch-stroke-add", GpuiIcons::LucidePlus).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.edit_batch_stroke(
                            |s| {
                                let stroke = Stroke {
                                    enabled: true,
                                    ..Default::default()
                                };
                                if !s.stroke.enabled && s.stroke_layers.is_empty() {
                                    s.stroke = stroke;
                                } else {
                                    s.stroke_layers.push(stroke);
                                }
                            },
                            cx,
                        );
                    },
                )),
            );
        Some(
            section_body()
                .gap(px(8.))
                .child(header)
                .when_some(c.shared.as_ref(), |el, stroke| {
                    let color = if stroke.fill_mode == FillMode::Solid {
                        row()
                            .child(effects::color_swatch(
                                "batch-stroke-color".into(),
                                stroke.color,
                                &c.popover,
                                &c.picker,
                                20.,
                            ))
                            .child(field(0))
                    } else {
                        row().child(
                            div()
                                .flex_1()
                                .h(px(20.))
                                .rounded(px(5.))
                                .bg(stroke.background()),
                        )
                    };
                    el.child(color).child(
                        row()
                            .child(
                                div()
                                    .id("batch-stroke-drag")
                                    .debug_selector(|| "batch-stroke-drag".into())
                                    .h_full()
                                    .flex()
                                    .items_center()
                                    .cursor(gpui::CursorStyle::ResizeLeftRight)
                                    .child(t("stroke-width-short"))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(Self::begin_batch_stroke_scrub),
                                    ),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .debug_selector(|| "batch-stroke-width".into())
                                    .child(field(1)),
                            )
                            .child(div().text_size(px(11.)).child("px")),
                    )
                }),
        )
    }
}
