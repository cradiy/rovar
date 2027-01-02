pub(super) mod gradient;
pub(super) mod image;

use super::{App, Field, field, paints, properties::selected, styles};
use crate::{
    canvas::render::color,
    document::Canvas,
    ui::{Menu, alpha, button, icons, popup, row},
};
use anyhow::Result;
use rovar_core::paint::{FillMode, Rgba};
use rovar_i18n::t;
use solor::{
    AnchorHandle, AnchorOptions, Context, Div, Overlay, OverlayPlacement, ParentElement, Signal,
    Styled, component, div, px, rgba,
};
use solor_widgets::{AlphaSlider, ColorPicker, ColorPickerEvent, ColorPickerState};
use uuid::Uuid;

#[derive(Clone, Copy)]
pub struct PaintEditor {
    picker: ColorPickerState,
    pub(super) stop: Signal<Option<usize>>,
    stops: solor::SignalVec<usize>,
    pub(super) active: Signal<[Option<(Uuid, Field)>; 2]>,
    pub(crate) points: Signal<Option<crate::canvas::gradient::Handles>>,
}

impl PaintEditor {
    pub fn new(cx: &mut Context<'_>, state: Signal<crate::app::Studio>) -> Self {
        let active = cx.signal([None; 2]);
        let points = cx
            .derived(move |r| {
                let s = r.read(state)?;
                if s.gesture.space || s.gesture.crop.is_some() {
                    return Ok(None);
                }
                let entry = r.read(active)?[0];
                Ok(s.editor().and_then(|e| {
                    if e.selected_text.is_some()
                        || !e.multi_selection.is_empty()
                        || e.vector_edit.is_some()
                        || e.tools.hand
                        || e.tools.drawing.is_some()
                        || e.selected_shape()
                            .is_some_and(|shape| shape.kind.is_asset())
                    {
                        return None;
                    }
                    let field = paints::current(e, false, entry)?;
                    let paint = field.paint(e)?;
                    let FillMode::Points(gradient) = paint.mode else {
                        return None;
                    };
                    let id = selected(e)?;
                    if paint.hidden || !e.layer_editable(id) {
                        return None;
                    }
                    Some(crate::canvas::gradient::Handles {
                        field,
                        gradient,
                        rect: e.world_rect(id)?,
                        angle: e.object_rotation(id),
                    })
                }))
            })
            .expect("point gradient handles");
        Self {
            picker: ColorPickerState::new(cx, rgba(0x000000ff)),
            stop: cx.signal(None),
            stops: cx.signal_vec([]),
            active,
            points,
        }
    }

    pub(crate) fn select_point(self, app: App, cx: &mut Context<'_>, field: Field) -> Result<()> {
        if let Some(owner) = cx.read(app.state)?.editor().and_then(Field::owner) {
            cx.update(self.active, |active| active[0] = Some((owner, field)))?;
        }
        self.select(app, cx, field.stop)
    }

    pub fn activate(self, app: App, cx: &mut Context<'_>, field: Field) -> Result<()> {
        if field.source == super::Source::Layer
            && !field.background()
            && let Some(owner) = cx.read(app.state)?.editor().and_then(Field::owner)
        {
            cx.update(self.active, |layers| {
                let layer = &mut layers[field.stroke as usize];
                if !layer.is_some_and(|(id, f)| id == owner && f.index == field.index) {
                    *layer = Some((owner, field));
                }
            })?;
        }
        Ok(())
    }

    pub fn select(self, app: App, cx: &mut Context<'_>, id: Option<usize>) -> Result<()> {
        cx.set(self.stop, id)?;
        self.sync(app, cx)
    }

    pub fn sync(self, app: App, cx: &mut Context<'_>) -> Result<()> {
        let Some(Menu::Picker(field)) = *cx.read(app.menu)? else {
            return Ok(());
        };
        let Some(p) = cx.read(app.state)?.editor().and_then(|e| field.paint(e)) else {
            return self.dismiss(app, cx);
        };
        let stop = p.stop(*cx.read(self.stop)?);
        let ids = if p.mode == FillMode::Linear {
            let ids = p.gradient.stops().iter().map(|s| s.id);
            let old = self
                .stops
                .items(cx)?
                .iter()
                .map(|&item| *cx.read(item).expect("stop id"));
            old.ne(ids.clone()).then(|| ids.collect::<Vec<_>>())
        } else {
            None
        };
        let mut rgb = color::rgba(p.sample(stop));
        if stop.is_none() {
            rgb.alpha = (f32::from(rgb.alpha) * p.opacity).round() as u8;
        }
        cx.set(self.stop, stop)?;
        if field.source == super::Source::Layer
            && !field.background()
            && let Some(owner) = cx.read(app.state)?.editor().and_then(Field::owner)
        {
            cx.update(self.active, |layers| {
                layers[field.stroke as usize] = Some((owner, Field { stop, ..field }))
            })?;
        }
        if let Some(ids) = ids {
            for (index, id) in ids.iter().enumerate() {
                let from = self
                    .stops
                    .items(cx)?
                    .iter()
                    .position(|&item| cx.read(item).ok() == Some(id));
                match from {
                    Some(from) if from != index => self.stops.move_item(from, index, cx)?,
                    None => {
                        self.stops.insert(index, *id, cx)?;
                    }
                    _ => {}
                }
            }
            let end = self.stops.items(cx)?.len();
            if end > ids.len() {
                self.stops.splice(ids.len()..end, [], cx)?;
            }
        }
        if self.picker.value(cx)? != rgb {
            self.picker.set_value(cx, rgb)?;
        }
        Ok(())
    }

    pub fn cancel(self, app: App, cx: &mut Context<'_>) -> Result<()> {
        if cx.read(app.state)?.scrub.is_some() {
            cx.update_in_place(app.state, |s| s.finish_scrub(false))?;
        }
        Ok(())
    }

    pub fn dismiss(self, app: App, cx: &mut Context<'_>) -> Result<()> {
        cx.focus(app.focus)?;
        if cx.read(app.state)?.scrub.is_some() {
            cx.update_in_place(app.state, |s| s.finish_scrub(true))?;
        }
        let parent = match *cx.read(app.menu)? {
            Some(Menu::Picker(field)) => field.action().map(|a| a.menu()),
            _ => None,
        };
        cx.set(app.menu, parent)
    }

    fn sample(
        self,
        app: App,
        cx: &mut Context<'_>,
        field: Field,
        event: ColorPickerEvent,
        opacity: bool,
    ) -> Result<()> {
        if *cx.read(app.menu)? != Some(Menu::Picker(field)) {
            return Ok(());
        }
        let target = Field {
            stop: *cx.read(self.stop)?,
            ..field
        };
        let target = if opacity { target.alpha() } else { target };
        let (v, commit) = match event {
            ColorPickerEvent::Preview(v) => (v, false),
            ColorPickerEvent::Commit(v) => (v, true),
        };
        cx.update_in_place(app.state, |s| {
            s.preview_property(target, |e| {
                if opacity {
                    target.set_number(e, f32::from(v.alpha) * 100. / 255.);
                } else {
                    target.set_color(
                        e,
                        Rgba {
                            r: f32::from(v.red) / 255.,
                            g: f32::from(v.green) / 255.,
                            b: f32::from(v.blue) / 255.,
                            a: 1.,
                        },
                    );
                }
            });
            if commit {
                s.finish_scrub(true);
            }
        })
    }
}

pub(super) fn trigger(app: App, menu: Menu, el: Div) -> Div {
    let anchor = AnchorHandle::new();
    let gap = if matches!(menu, Menu::Picker(_)) {
        39.
    } else {
        24.
    };
    let options = AnchorOptions::new()
        .placement(OverlayPlacement::Left)
        .gap(px(gap))
        .viewport_padding(px(16.));
    let overlay = Overlay::new(app.menu.map(move |m| *m == Some(menu)), move || {
        component(move |cx| match menu {
            Menu::Picker(field) => view(app, cx, field),
            Menu::Styles(stroke) => styles::view(app, cx, stroke),
            _ => unreachable!(),
        })
    })
    .anchored(anchor, options)
    .consume_outside_pointer(true)
    .ignore_declarer_on_outside_pointer(true)
    .on_dismiss(move |cx| app.paint.dismiss(app, cx));
    el.track_anchor(anchor)
        .cursor_pointer()
        .on_click(move |cx| {
            cx.focus(app.focus)?;
            if *cx.read(app.menu)? == Some(menu) {
                return app.paint.dismiss(app, cx);
            }
            let Some(e) = cx.read(app.state)?.editor() else {
                return Ok(());
            };
            let editable = match menu {
                Menu::Picker(field) if field.source == super::Source::Batch => {
                    cx.read(app.batch)?.is_some_and(|b| b.fill.is_some())
                }
                Menu::Picker(field)
                    if matches!(
                        field.source,
                        super::Source::Effect | super::Source::BatchStroke
                    ) =>
                {
                    field.paint(e).is_some()
                }
                _ => selected(e).is_some_and(|id| e.layer_editable(id)),
            };
            if !editable {
                return Ok(());
            }
            cx.set(app.menu, Some(menu))?;
            if let Menu::Picker(field) = menu {
                app.paint.activate(app, cx, field)?;
                let stop = if field.source != super::Source::Layer {
                    None
                } else {
                    cx.read(app.paint.active)?[field.stroke as usize].and_then(|(_, f)| f.stop)
                };
                app.paint.select(app, cx, stop)?;
            }
            Ok(())
        })
        .overlay(overlay)
}

pub(super) fn close(app: App, cx: &mut Context<'_>) -> Div {
    button(cx, app.colors, icons::X, 15.)
        .text_color(app.colors.muted)
        .on_click(move |cx| app.paint.dismiss(app, cx))
}

fn controls(app: App, field: Field) -> Div {
    color_controls(app, app.paint.picker, 152., move |event, alpha, cx| {
        app.paint.sample(app, cx, field, event, alpha)
    })
    .on_pointer_cancel(move |_, cx| {
        app.paint.cancel(app, cx)?;
        app.paint.sync(app, cx)
    })
}

pub(super) fn color_controls(
    app: App,
    state: ColorPickerState,
    height: f32,
    apply: impl Fn(ColorPickerEvent, bool, &mut Context<'_>) -> Result<()> + Copy + 'static,
) -> Div {
    let c = app.colors;
    let picker = ColorPicker::new(state)
        .horizontal_hue(true)
        .show_alpha(false)
        .area_height(px(height))
        .hue_thickness(px(14.))
        .marker_size(px(12.))
        .sv_accessible_label(t("color"))
        .on_event(move |event, cx| apply(event, false, cx))
        .style_with(|s| {
            s.width = px(306.);
            s.padding = px(0.);
            s.gap = px(10.);
            s.radius = px(0.);
            s.area_radius = px(0.);
            s.hue_radius = px(0.);
            s.border_width = px(0.);
            s.bg = rgba(0).into();
            s.marker_color = rgba(0xffffffff);
        })
        .w_full();
    let alpha_slider = AlphaSlider::new(state)
        .accessible_label(t("opacity"))
        .on_event(move |event, cx| apply(event, true, cx))
        .style_with(move |s| {
            s.alpha_height = px(12.);
            s.alpha_radius = px(0.);
            s.marker_color = rgba(0xffffffff);
            s.checker_color = alpha(c.text, 60);
        })
        .w_full();
    div()
        .gap(px(8.))
        .items_stretch()
        .flex_shrink(0.)
        .child(picker)
        .child(alpha_slider)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Solid,
    Gradient,
    Image,
    Points,
}

fn mode(field: Field, e: &Canvas) -> Option<Mode> {
    Some(match field.paint(e)?.mode {
        FillMode::Solid => Mode::Solid,
        FillMode::Linear => Mode::Gradient,
        FillMode::Image => Mode::Image,
        FillMode::Points(_) => Mode::Points,
    })
}

fn view(app: App, cx: &mut Context<'_>, field: Field) -> Div {
    let c = app.colors;
    let current = app
        .state
        .derived(cx, move |s| s.editor().and_then(|e| mode(field, e)))
        .expect("paint mode");
    let Some(editor) = cx.read(app.state).ok().and_then(|s| s.editor()) else {
        return div();
    };
    let (image_allowed, points_allowed) = if field.solid_only() {
        (false, false)
    } else if let Some(action) = field.action() {
        let Some((id, _)) = action.property(editor) else {
            return div();
        };
        let index = editor.scene_index();
        let enabled = !field.stroke && !index.texts.contains_key(&id);
        (
            enabled,
            enabled
                && index
                    .shapes
                    .get(&id)
                    .is_none_or(|i| !editor.shapes[*i].kind.is_asset()),
        )
    } else {
        let enabled = !field.stroke && editor.selected_text.is_none();
        (
            enabled,
            enabled && editor.selected_shape().is_none_or(|s| !s.kind.is_asset()),
        )
    };
    let mut header = row()
        .gap(px(4.))
        .pb(px(8.))
        .flex_shrink(0.)
        .border_b(px(1.))
        .border_color(c.border);
    for (kind, icon_name, allowed) in [
        (Mode::Solid, icons::PAINT_BUCKET, true),
        (Mode::Gradient, icons::BLEND, !field.solid_only()),
        (Mode::Image, icons::IMAGE, image_allowed),
        (Mode::Points, icons::PALETTE, points_allowed),
    ] {
        if !allowed {
            continue;
        }
        header = header.child(
            field::choice(app, cx, icon_name, current.map(move |m| *m == Some(kind))).on_click(
                move |cx| {
                    if *cx.read(current)? == Some(kind) {
                        return Ok(());
                    }
                    let mode = match kind {
                        Mode::Solid => FillMode::Solid,
                        Mode::Gradient => FillMode::Linear,
                        Mode::Points => FillMode::Points(Default::default()),
                        Mode::Image => FillMode::Image,
                    };
                    cx.focus(app.focus)?;
                    app.edit(cx, |e| field.set_mode(e, mode))?;
                    app.paint.select(app, cx, None)
                },
            ),
        );
    }
    let body = div()
        .items_stretch()
        .min_h(px(0.))
        .flex_shrink(1.)
        // Leave room for the color marker at either edge of the scroll viewport.
        .m(px(-7.))
        .p(px(7.))
        .overflow_y_scroll()
        .child_match(current, move |&kind| {
            kind.map(|kind| {
                component(move |cx| {
                    let mut content = div().items_stretch().gap(px(8.)).flex_shrink(0.);
                    match kind {
                        Mode::Image => return image::view(app, cx, field),
                        Mode::Gradient => content = content.child(gradient::view(app, cx, field)),
                        Mode::Points => content = content.child(gradient::points(app, field)),
                        Mode::Solid => {}
                    }
                    content = content.child(controls(app, field));
                    if kind != Mode::Gradient {
                        content = content.child_match(app.paint.stop, move |&stop| {
                            Some(paints::inline_values(app, Field { stop, ..field }))
                        });
                    }
                    content
                })
            })
        });
    popup(c)
        .w(px(336.))
        .overflow_y_hidden()
        .bg(c.glass)
        .backdrop_blur(px(16.))
        .p(px(14.))
        .gap(px(8.))
        .child(header.child(div().flex_1()).child(close(app, cx)))
        .child(body)
}
