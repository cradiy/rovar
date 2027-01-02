use super::{App, Field, Scope, field, picker};
use crate::{
    app::Studio,
    canvas::render::color,
    layers,
    ui::{self, button, center, icons, row, show},
};
use anyhow::Result;
use picker::gradient::{self, Target};
use rovar_core::{
    paint::{self, ColorStyle, GradientKind, LinearGradient, Rgba, hex},
    property::Property::{self, GradientAngle, GradientPosition, GradientSeam},
};
use rovar_i18n::t;
use solor::{
    Context, Div, SharedString, Signal, Styled, component, div, px, text, text::TextInputState,
};
use solor_widgets::{ColorPickerEvent, ColorPickerState, Dialog};
use uuid::Uuid;

#[derive(Clone, Copy)]
pub(crate) struct StyleEditor {
    pub open: Signal<bool>,
    pub selected: Signal<Option<(Scope, String)>>,
    scope: Signal<Scope>,
    id: Signal<Option<String>>,
    error: Signal<String>,
    name: Signal<TextInputState>,
    hex: Signal<TextInputState>,
    picker: ColorPickerState,
    solid: Signal<Rgba>,
    pub gradient: Signal<LinearGradient>,
    pub stop: Signal<Option<usize>>,
    saved_stop: Signal<Option<usize>>,
    before_drag: Signal<Option<(LinearGradient, Option<usize>)>>,
}

fn parse(value: &str) -> Option<Rgba> {
    let value = value.trim().strip_prefix('#').unwrap_or(value.trim());
    paint::parse_hex(value)
}

impl StyleEditor {
    pub fn new(cx: &mut Context<'_>) -> Self {
        let solid = paint::rgb(paint::DEFAULT_STYLE_COLOR);
        Self {
            open: cx.signal(false),
            selected: cx.signal(None),
            scope: cx.signal(Scope::Document),
            id: cx.signal(None),
            error: cx.signal(String::new()),
            name: cx.signal(TextInputState::new("")),
            hex: cx.signal(TextInputState::new("")),
            picker: ColorPickerState::new(cx, color::rgba(solid)),
            solid: cx.signal(solid),
            gradient: cx.signal(LinearGradient::default()),
            stop: cx.signal(None),
            saved_stop: cx.signal(None),
            before_drag: cx.signal(None),
        }
    }

    pub fn begin(
        self,
        app: App,
        cx: &mut Context<'_>,
        scope: Scope,
        id: Option<String>,
        field: Option<Field>,
    ) -> Result<()> {
        cx.update_in_place(app.state, Studio::cancel_gesture)?;
        let s = cx.read(app.state)?;
        let Some(palette) = scope.palette(s) else {
            return Ok(());
        };
        let style = if let Some(id) = &id {
            let Some(style) = palette.get(id) else {
                return Ok(());
            };
            style.clone()
        } else {
            let mut style = s
                .editor()
                .and_then(|e| field?.paint(e)?.as_style())
                .unwrap_or_else(|| ColorStyle {
                    name: String::new(),
                    color: paint::rgb(paint::DEFAULT_STYLE_COLOR),
                    gradient: None,
                });
            style.name = t("color-style-default").into();
            style
        };
        let mut name = TextInputState::new(style.name);
        name.select_all();
        cx.update_in_place(self.name, |v| *v = name)?;
        cx.set(self.id, id)?;
        cx.set(self.scope, scope)?;
        self.prepare(cx, style.color, style.gradient)?;
        cx.set(self.open, true)
    }

    fn prepare(
        self,
        cx: &mut Context<'_>,
        color: Rgba,
        gradient: Option<LinearGradient>,
    ) -> Result<()> {
        cx.set(self.solid, color)?;
        cx.set(self.stop, gradient.as_ref().map(|g| g.stops()[0].id))?;
        cx.set(self.saved_stop, None)?;
        cx.set(self.before_drag, None)?;
        cx.set(self.gradient, gradient.unwrap_or_default())?;
        cx.set(self.error, String::new())?;
        self.sync(cx)
    }

    fn paint_value(self, cx: &mut Context<'_>) -> Result<Option<(Rgba, Option<LinearGradient>)>> {
        let Some(color) = parse(cx.read(self.hex)?.text()) else {
            cx.set(self.error, t("color-style-invalid").into())?;
            return Ok(None);
        };
        let gradient = if cx.read(self.stop)?.is_some() {
            Some(cx.read(self.gradient)?.clone())
        } else {
            None
        };
        Ok(Some((color, gradient)))
    }

    fn sync(self, cx: &mut Context<'_>) -> Result<()> {
        let sample = if let Some(id) = *cx.read(self.stop)? {
            let gradient = cx.read(self.gradient)?;
            let stop = gradient.stop(id).unwrap_or(&gradient.stops()[0]);
            let (id, color) = (stop.id, stop.color);
            cx.set(self.stop, Some(id))?;
            color
        } else {
            *cx.read(self.solid)?
        };
        if self.picker.value(cx)? != color::rgba(sample) {
            self.picker.set_value(cx, color::rgba(sample))?;
        }
        let value = hex(sample);
        if cx.read(self.hex)?.text() != value {
            cx.update_in_place(self.hex, |v| *v = TextInputState::new(value))?;
        }
        Ok(())
    }

    pub fn select(self, cx: &mut Context<'_>, id: usize) -> Result<()> {
        cx.set(self.stop, Some(id))?;
        self.sync(cx)
    }

    fn set_mode(self, cx: &mut Context<'_>, gradient: bool) -> Result<()> {
        let stop = *cx.read(self.stop)?;
        if stop.is_some() == gradient {
            return Ok(());
        }
        if gradient {
            if let Some(id) = *cx.read(self.saved_stop)? {
                return self.select(cx, id);
            }
            let color = *cx.read(self.solid)?;
            let mut g = LinearGradient::default();
            g.stop_mut(0).unwrap().color = color;
            g.stop_mut(1).unwrap().color = Rgba { a: 0., ..color };
            cx.set(self.gradient, g)?;
            self.select(cx, 0)
        } else {
            cx.set(self.saved_stop, stop)?;
            cx.set(self.stop, None)?;
            self.sync(cx)
        }
    }

    fn update(self, cx: &mut Context<'_>, value: Rgba) -> Result<()> {
        if let Some(id) = *cx.read(self.stop)? {
            cx.update(self.gradient, |g| {
                if let Some(stop) = g.stop_mut(id) {
                    stop.color = value;
                }
            })?;
        } else {
            cx.set(self.solid, value)?;
        }
        cx.set(self.error, String::new())
    }

    pub fn edit_gradient(
        self,
        cx: &mut Context<'_>,
        edit: impl FnOnce(&mut LinearGradient),
    ) -> Result<()> {
        cx.update(self.gradient, edit)?;
        self.sync(cx)
    }

    pub fn begin_drag(self, cx: &mut Context<'_>) -> Result<()> {
        cx.set(
            self.before_drag,
            Some((cx.read(self.gradient)?.clone(), *cx.read(self.stop)?)),
        )
    }

    pub fn end_drag(self, cx: &mut Context<'_>, commit: bool) -> Result<()> {
        if !commit && let Some((g, stop)) = cx.read(self.before_drag)?.clone() {
            cx.set(self.gradient, g)?;
            cx.set(self.stop, stop)?;
            self.sync(cx)?;
        }
        cx.set(self.before_drag, None)
    }

    fn submit(self, app: App, cx: &mut Context<'_>, delete: bool) -> Result<()> {
        let scope = *cx.read(self.scope)?;
        let id = cx
            .read(self.id)?
            .clone()
            .unwrap_or_else(|| Uuid::new_v4().to_string());
        let value = if delete {
            None
        } else {
            let Some((sample, gradient)) = self.paint_value(cx)? else {
                return Ok(());
            };
            let style = ColorStyle {
                name: cx.read(self.name)?.text().trim().to_owned(),
                color: sample,
                gradient,
            };
            if style.validate().is_err() {
                return cx.set(self.error, t("color-style-invalid-name").into());
            }
            Some(style)
        };
        match scope {
            Scope::Document => {
                layers::edit(app, cx, |e, _| e.set_document_color(id.clone(), value))?
            }
            Scope::Library => {
                cx.update_in_place(app.state, |s| s.save_library_color(id.clone(), value))?
            }
        }
        if !delete {
            cx.update_in_place(app.assets.query, |v| *v = TextInputState::new(""))?;
        }
        cx.set(self.selected, (!delete).then_some((scope, id)))?;
        cx.set(self.open, false)?;
        cx.focus(app.focus)
    }

    pub(in crate::inspector) fn gradient_input(
        self,
        app: App,
        cx: &mut Context<'_>,
        property: Property,
        prefix: &'static str,
    ) -> solor_widgets::NumberInput {
        let value = cx
            .derived(move |r| {
                let g = r.read(self.gradient)?;
                Ok(field::decimal(match property {
                    GradientAngle => g.angle,
                    GradientSeam => g.seam_width * 100.,
                    _ => r
                        .read(self.stop)?
                        .and_then(|id| g.stop(id))
                        .map_or(0., |s| s.position * 100.),
                }))
            })
            .expect("style gradient field");
        let set = move |v: f64, cx: &mut Context<'_>| -> Result<()> {
            if let Some(id) = *cx.read(self.stop)? {
                cx.update(self.gradient, |g| {
                    g.set_number(id, property, v as f32);
                })?;
            }
            Ok(())
        };
        field::numeric_input(app, property, prefix)
            .accessible_label(field::number_label(property, prefix))
            .value(value)
            .on_change(set)
            .on_cancel(set)
            .on_commit(set)
    }

    fn number(
        self,
        app: App,
        cx: &mut Context<'_>,
        property: Property,
        prefix: &'static str,
    ) -> Div {
        let label = field::number_label(property, prefix);
        div()
            .items_stretch()
            .flex_1()
            .min_w(px(0.))
            .gap(px(6.))
            .child(text(label).text_size(px(11.)).text_color(app.colors.muted))
            .child(
                ui::input_frame(app, cx)
                    .bg(app.colors.workspace)
                    .child(self.gradient_input(app, cx, property, prefix)),
            )
    }

    fn gradient_fields(self, app: App, cx: &mut Context<'_>) -> Div {
        let c = app.colors;
        let mut kinds = row().gap(px(3.)).h(px(28.)).flex_shrink(0.);
        for kind in [
            GradientKind::Linear,
            GradientKind::Radial,
            GradientKind::Angular,
            GradientKind::Diamond,
        ] {
            let selected = self
                .gradient
                .derived(cx, move |g| g.kind == kind)
                .expect("gradient kind");
            kinds = kinds.child(
                ui::segment(cx, c, selected, None, t(super::gradient_name(kind)))
                    .h(px(28.))
                    .text_size(px(11.))
                    .border(px(0.))
                    .rounded(px(6.))
                    .on_click(move |cx| self.edit_gradient(cx, |g| g.kind = kind)),
            );
        }
        div()
            .items_stretch()
            .gap(px(8.))
            .flex_shrink(0.)
            .display(self.stop.map(|id| show(id.is_some())))
            .child(kinds)
            .child(
                row()
                    .gap(px(4.))
                    .child(
                        gradient::track(app, cx, Target::Style)
                            .flex_1()
                            .min_w(px(0.)),
                    )
                    .child(ui::hint(
                        t("stop-add"),
                        button(cx, c, icons::PLUS, 12.)
                            .size(px(26.))
                            .on_click(move |cx| {
                                if let Some(id) =
                                    cx.update_in_place(self.gradient, LinearGradient::add_stop)?
                                {
                                    self.select(cx, id)?;
                                }
                                Ok(())
                            }),
                    ))
                    .child(
                        button(cx, c, icons::MINUS, 12.)
                            .size(px(26.))
                            .disabled(self.gradient.map(|g| g.stops().len() <= 2))
                            .opacity(
                                self.gradient
                                    .map(|g| if g.stops().len() > 2 { 1. } else { 0.35 }),
                            )
                            .on_click(move |cx| {
                                if let Some(id) = *cx.read(self.stop)? {
                                    self.edit_gradient(cx, |g| {
                                        g.remove_stop(id);
                                    })?;
                                }
                                Ok(())
                            }),
                    ),
            )
            .child(
                row()
                    .gap(px(12.))
                    .child(self.number(app, cx, GradientAngle, "∠"))
                    .child(self.number(app, cx, GradientPosition, "%")),
            )
            .child(gradient::seam(app, cx, Target::Style))
    }

    fn body(self, app: App, cx: &mut Context<'_>) -> Div {
        let c = app.colors;
        let preview = cx
            .derived(move |r| {
                let color = *r.read(self.solid)?;
                Ok(if r.read(self.stop)?.is_some() {
                    color::fill(paint::FillMode::Linear, color, r.read(self.gradient)?, 1.)
                } else {
                    color::rgba(color).into()
                })
            })
            .expect("style preview");
        div()
            .gap(px(12.))
            .items_stretch()
            .text_size(px(12.))
            .child(
                row()
                    .gap(px(12.))
                    .child(
                        div()
                            .size(px(32.))
                            .rounded(px(5.))
                            .flex_shrink(0.)
                            .bg(preview),
                    )
                    .child(
                        div()
                            .flex_1()
                            .gap(px(4.))
                            .child(text(t("color-style-editor")).text_size(px(14.)))
                            .child(
                                text(self.scope.map(|scope| SharedString::from(t(scope.key()))))
                                    .text_size(px(11.))
                                    .text_color(c.muted),
                            ),
                    ),
            )
            .child(
                div()
                    .items_stretch()
                    .gap(px(6.))
                    .child(text(t("name")).text_size(px(11.)).text_color(c.muted))
                    .child(
                        ui::input_frame(app, cx).bg(c.workspace).px(px(10.)).child(
                            ui::text_input(app, self.name)
                                .accessible_label(t("name"))
                                .auto_focus(true)
                                .placeholder(t("color-style-name"))
                                .on_submit(move |_, cx| self.submit(app, cx, false)),
                        ),
                    ),
            )
            .child(self.color_fields(app, cx, move |cx| self.submit(app, cx, false)))
    }

    fn color_fields(
        self,
        app: App,
        cx: &mut Context<'_>,
        submit: impl Fn(&mut Context<'_>) -> Result<()> + 'static,
    ) -> Div {
        let c = app.colors;
        let mut tabs = row()
            .p(px(3.))
            .h(px(34.))
            .gap(px(4.))
            .rounded(px(8.))
            .bg(c.workspace);
        for (gradient, label) in [(false, "solid"), (true, "gradient")] {
            let selected = self
                .stop
                .derived(cx, move |id| id.is_some() == gradient)
                .expect("color type");
            tabs = tabs.child(
                ui::segment(cx, c, selected, None, t(label))
                    .h(px(28.))
                    .text_size(px(11.))
                    .border(px(0.))
                    .rounded(px(6.))
                    .on_click(move |cx| self.set_mode(cx, gradient)),
            );
        }
        div()
            .gap(px(12.))
            .items_stretch()
            .flex_shrink(0.)
            .child(tabs)
            .child(self.gradient_fields(app, cx))
            .child(picker::color_controls(
                app,
                self.picker,
                132.,
                move |event, _, cx| {
                    let (ColorPickerEvent::Commit(v) | ColorPickerEvent::Preview(v)) = event;
                    let value = paint::rgba(u32::from_be_bytes([v.red, v.green, v.blue, v.alpha]));
                    self.update(cx, value)?;
                    cx.update_in_place(self.hex, |v| *v = TextInputState::new(hex(value)))
                },
            ))
            .child(
                row()
                    .gap(px(12.))
                    .child(text("HEX").text_color(c.muted).text_size(px(11.)))
                    .child(
                        ui::input_frame(app, cx)
                            .bg(c.workspace)
                            .px(px(10.))
                            .flex_1()
                            .min_w(px(0.))
                            .child(
                                ui::text_input(app, self.hex)
                                    .accessible_label(t("color-hex"))
                                    .placeholder(t("color-style-hex"))
                                    .on_change(move |_, cx| {
                                        if let Some(value) = parse(cx.read(self.hex)?.text()) {
                                            self.update(cx, value)?;
                                            self.picker.set_value(cx, color::rgba(value))?;
                                        }
                                        Ok(())
                                    })
                                    .on_submit(move |_, cx| submit(cx)),
                            ),
                    ),
            )
            .child(
                text(self.error.map(|e| SharedString::from(e.clone())))
                    .display(self.error.map(|e| show(!e.is_empty())))
                    .text_size(px(11.))
                    .text_color(c.danger),
            )
    }

    pub fn dialog(self, app: App) -> Dialog {
        let c = app.colors;
        ui::dialog(app, self.open, 360.)
            .max_height(px(748.))
            .auto_focus_surface(false)
            .body(move || component(move |cx| self.body(app, cx)))
            .footer(move || {
                component(move |cx| {
                    row()
                        .w_full()
                        .pt(px(12.))
                        .border_t(px(1.))
                        .border_color(c.border)
                        .justify_between()
                        .child(
                            div().flex_1().items_start().child(
                                center()
                                    .h(px(32.))
                                    .flex_shrink(0.)
                                    .px(px(6.))
                                    .cursor_pointer()
                                    .display(self.id.map(|id| show(id.is_some())))
                                    .text_color(c.danger)
                                    .child(text(t("delete")).whitespace_nowrap().text_size(px(12.)))
                                    .on_click(move |cx| self.submit(app, cx, true)),
                            ),
                        )
                        .child(ui::dialog_actions(
                            app,
                            cx,
                            self.open,
                            "color-style-save",
                            false,
                            move |cx| self.submit(app, cx, false),
                        ))
                })
            })
    }
}
