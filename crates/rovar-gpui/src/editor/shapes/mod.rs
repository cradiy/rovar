use super::*;
use crate::scene::image_fill::ImagePaint;
use crate::scene::paint::PaintBackground;
use crate::scene::paint::PointPaint;
use crate::scene::paint_layers::FillPaint;
use crate::scene::shape::{Shape, ShapeKind};
use crate::ui::theme::Color;
use gpui::{AnyElement, CursorStyle, Path, canvas};
mod bezier_tool;
mod corners;
mod drawing;
mod renderer;
pub(super) use bezier_tool::BezierDraft;
pub(super) use corners::State as Corners;
#[cfg(test)]
mod expanded_tests;
mod geometry;
mod inspector;
mod nodes;
mod vector_edit;
pub(super) use drawing::Draft;
use geometry::{BuildGeometry, Geometry};
pub(super) use nodes::NodeAction;
use rovar_core::path::GeometryKey;
use std::{
    cell::RefCell,
    collections::{BTreeSet, HashMap},
};

pub(super) type ShapePaths = Rc<RefCell<HashMap<usize, Rc<Geometry>>>>;

impl Workspace {
    pub(super) fn select_shape(&mut self, id: usize, cx: &mut Context<Self>) {
        if self.shapes.iter().any(|s| s.id == id) {
            self.select(Some(id), cx);
        }
    }

    fn shape_render(
        &self,
        shape: &Shape,
        contours: Option<crate::scene::boolean::Contours>,
        paint: bool,
        source: Option<usize>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let id = shape.id;
        let origin = self.parent_origin(shape.board);
        let position = self.view.screen(origin + point(shape.rect.x, shape.rect.y));
        let width = shape.rect.width * self.view.zoom;
        let height = shape.rect.height * self.view.zoom;
        // The bucket's upper zoom preserves tessellation precision throughout it.
        let geometry_zoom = self.view.zoom.log2().ceil().exp2();
        let geometry_scale = self.view.zoom / geometry_zoom;
        let mut key = GeometryKey::new(shape, geometry_zoom);
        key.contours = contours;
        if !paint {
            key.stroke_width = 0.;
            key.stroke_layers.clear();
        }
        let rounded_rect = (key.contours.is_none()
            && matches!(
                shape.kind,
                ShapeKind::Rectangle | ShapeKind::Image | ShapeKind::Svg
            ))
        .then(|| {
            let [top_left, top_right, bottom_right, bottom_left] =
                key.radii.map(|r| px(r * geometry_scale));
            gpui::Corners {
                top_left,
                top_right,
                bottom_right,
                bottom_left,
            }
        });
        let outset = GeometryKey::outset(shape, self.view.zoom);
        let path_offset = outset - key.outset * geometry_scale;
        let fill = (paint
            && shape.fill_enabled
            && !shape.fill_hidden
            && shape.can_fill()
            && !shape.kind.is_asset())
        .then(|| shape.background());
        let edit_hatch = self.vector_edit == Some(id) && shape.editable_closed();
        let stroke = shape.stroke.background();
        let stroke_layers: Vec<_> = shape.stroke_layers.iter().map(|s| s.background()).collect();
        let point_fill = match shape.fill_mode {
            FillMode::Points(g) if fill.is_some() => Some(
                crate::scene::paint_layers::point_opacity(g, shape.fill_opacity),
            ),
            _ => None,
        };
        let mut image_fill = if shape.kind == ShapeKind::Svg {
            Some(crate::scene::image_fill::ImageFill {
                asset: shape.asset.clone(),
                fit: crate::scene::image_fill::ImageFit::Contain,
                ..Default::default()
            })
        } else if shape.kind == ShapeKind::Image {
            Some(self.cropped_media(shape))
        } else {
            (paint
                && shape.fill_enabled
                && !shape.fill_hidden
                && shape.can_fill()
                && shape.fill_mode == FillMode::Image)
                .then(|| self.cropped_fill(source.unwrap_or(id), &shape.image_fill))
        };
        if !shape.kind.is_asset()
            && let Some(image) = &mut image_fill
        {
            image.opacity *= shape.fill_opacity;
        }
        let mut fills = vec![(fill, point_fill, image_fill)];
        if paint && shape.can_fill() {
            fills.extend(
                shape
                    .fill_layers
                    .iter()
                    .enumerate()
                    .filter(|(_, f)| f.enabled && !f.hidden)
                    .map(|(index, f)| {
                        (
                            Some(f.background()),
                            match f.fill_mode {
                                FillMode::Points(g) => {
                                    Some(crate::scene::paint_layers::point_opacity(g, f.opacity))
                                }
                                _ => None,
                            },
                            (f.fill_mode == FillMode::Image).then(|| {
                                let mut image = self.cropped_fill_layer(
                                    source.unwrap_or(id),
                                    index + 1,
                                    &f.image_fill,
                                );
                                image.opacity *= f.opacity;
                                image
                            }),
                        )
                    }),
            );
        }
        let effects = if paint {
            self.hierarchy.effects.get(&id).cloned().unwrap_or_default()
        } else {
            Vec::new()
        };
        let zoom = self.view.zoom;
        // Opaque fills cover native shadows' interior clip. Broad kernels also
        // keep the native corner quadrature from exposing narrow-edge artifacts.
        let corner_radius = shape.displayed_radii().into_iter().fold(0., f32::max);
        let native_shadows = (paint
            && rounded_rect.is_some()
            && shape.kind == ShapeKind::Rectangle
            && shape.fill_enabled
            && !shape.fill_hidden
            && shape.fill_mode == FillMode::Solid
            && shape.fill_opacity == 1.
            && shape.color.a == 1.
            && shape.fill_layers.is_empty()
            && key.stroke_width == 0.
            && key.stroke_layers.is_empty()
            && !effects.is_empty()
            && effects.iter().all(|effect| {
                matches!(effect, crate::scene::effects::Effect::Shadow(shadow)
                    if shadow.kind == crate::scene::effects::ShadowKind::Drop
                        && shadow.blur >= corner_radius * 3.
                        && shape.rect.width + shadow.spread * 2. > 0.
                        && shape.rect.height + shadow.spread * 2. > 0.)
            }))
        .then(|| {
            effects
                .iter()
                .rev()
                .filter_map(crate::scene::effects::Effect::shadow)
                .filter(|shadow| shadow.visible())
                .map(|shadow| gpui::BoxShadow {
                    color: crate::scene::paint::color(shadow.color).into(),
                    offset: point(px(shadow.x * zoom), px(shadow.y * zoom)),
                    blur_radius: px(shadow.blur * 0.5 * zoom),
                    spread_radius: px(shadow.spread * zoom),
                    inset: false,
                })
                .collect::<Vec<_>>()
        });
        let needs_paths = rounded_rect.is_none()
            || key.stroke_width > 0.
            || !key.stroke_layers.is_empty()
            || fills.iter().any(|(_, p, _)| p.is_some())
            || edit_hatch;
        let paths = self.shape_paths.clone();
        let surface = move |bounds: Bounds<Pixels>,
                            _: &gpui::Style,
                            window: &mut Window,
                            cx: &mut gpui::App| {
            let geometry = {
                let mut paths = paths.borrow_mut();
                if !needs_paths {
                    paths.remove(&id);
                    None
                } else {
                    if paths.get(&id).is_none_or(|cached| cached.key != key) {
                        paths.insert(id, Rc::new(key.clone().build()));
                    }
                    Some(paths[&id].clone())
                }
            };
            let mut paint = |window: &mut Window| {
                let path_origin = bounds.origin + point(px(path_offset), px(path_offset));
                for (fill, point_fill, image_fill) in &fills {
                    if let Some(fill) = &fill {
                        if let Some(radii) = rounded_rect {
                            let rect = Bounds::new(
                                bounds.origin + point(px(outset), px(outset)),
                                gpui::size(px(width), px(height)),
                            );
                            window.paint_quad(gpui::fill(rect, fill.clone()).corner_radii(radii));
                        } else if let Some(geometry) = &geometry {
                            paint_path(
                                &geometry.fill,
                                path_origin,
                                geometry_scale,
                                fill.clone(),
                                window,
                            );
                        }
                    }
                    if let Some(gradient) = point_fill
                        && let Some(geometry) = &geometry
                    {
                        let surface = Bounds::new(
                            bounds.origin + point(px(outset), px(outset)),
                            gpui::size(px(width), px(height)),
                        );
                        let capture = surface.intersect(&window.content_mask().bounds);
                        if !capture.is_empty() {
                            window.with_subtree_pair(
                                capture,
                                gpui::EffectShader::wgsl_two_images(include_str!(
                                    "image_mask.wgsl"
                                )),
                                Default::default(),
                                0.,
                                1.,
                                |input, window| match input {
                                    gpui::SubtreeInput::First => paint_path(
                                        &geometry.fill,
                                        path_origin,
                                        geometry_scale,
                                        gpui::rgb(0xffffff).into(),
                                        window,
                                    ),
                                    gpui::SubtreeInput::Second => gradient.paint(surface, window),
                                },
                            );
                        }
                    }
                    if let Some(image_fill) = &image_fill {
                        let image_bounds = Bounds::new(
                            bounds.origin + point(px(outset), px(outset)),
                            gpui::size(px(width), px(height)),
                        );
                        let capture = image_bounds.intersect(&window.content_mask().bounds);
                        if !capture.is_empty() && image_fill.asset.is_some() {
                            if let Some(radii) = rounded_rect {
                                // Native sprite clipping avoids two offscreen captures per image.
                                window.with_subtree_effect_chain(
                                    capture,
                                    &[],
                                    image_fill.opacity,
                                    |window| {
                                        image_fill.paint_with_radii(
                                            image_bounds,
                                            radii,
                                            window,
                                            cx,
                                        );
                                    },
                                );
                            } else if let Some(geometry) = &geometry {
                                window.with_subtree_pair(
                                    capture,
                                    gpui::EffectShader::wgsl_two_images(include_str!(
                                        "image_mask.wgsl"
                                    )),
                                    Default::default(),
                                    0.,
                                    image_fill.opacity,
                                    |input, window| match input {
                                        gpui::SubtreeInput::First => paint_path(
                                            &geometry.fill,
                                            path_origin,
                                            geometry_scale,
                                            Color::Handle.color().into(),
                                            window,
                                        ),
                                        gpui::SubtreeInput::Second => {
                                            image_fill.paint(image_bounds, window, cx)
                                        }
                                    },
                                );
                            }
                        }
                    }
                }
                if let Some(g) = &geometry {
                    if let Some(path) = &g.stroke {
                        paint_path(path, path_origin, geometry_scale, stroke.clone(), window);
                    }
                    for (layer, background) in g.layers.iter().zip(&stroke_layers) {
                        if let Some(path) = &layer.stroke {
                            let offset = outset - layer.key.outset * geometry_scale;
                            paint_path(
                                path,
                                bounds.origin + point(px(offset), px(offset)),
                                geometry_scale,
                                background.clone(),
                                window,
                            );
                        }
                    }
                }
            };
            if let Some(shadows) = &native_shadows {
                let rect = Bounds::new(
                    bounds.origin + point(px(outset), px(outset)),
                    gpui::size(px(width), px(height)),
                );
                window.paint_drop_shadows(rect, rounded_rect.unwrap(), shadows);
                paint(window);
            } else {
                crate::scene::effects::paint_effects(bounds, &effects, zoom, window, &mut paint);
            }
            if edit_hatch && let Some(geometry) = &geometry {
                // Reuse the actual filled contour, including holes and curves.
                // This is only a paint overlay; document fills and hitboxes stay intact.
                let scale = window.raster_scale_factor();
                paint_path(
                    &geometry.fill,
                    bounds.origin + point(px(path_offset), px(path_offset)),
                    geometry_scale,
                    gpui::pattern_slash(ACCENT.color().opacity(0.65), 1.5 * scale, 14. * scale),
                    window,
                );
            }
        };
        let element = div()
            .when(!shape.kind.is_playable(), |el| {
                el.on_paint_before_children(surface)
            })
            .id(("shape", id))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, _: &gpui::MouseDownEvent, window, cx| {
                    this.open_context_menu(
                        Some(id),
                        false,
                        window.raw_mouse_position(),
                        window,
                        cx,
                    );
                    cx.stop_propagation();
                }),
            )
            .debug_selector(move || format!("shape-{id}"))
            .absolute()
            .left(px(position.x - outset))
            .top(px(position.y - outset))
            .w(px(width + outset * 2.))
            .h(px(height + outset * 2.))
            .cursor(CursorStyle::OpenHand)
            .when(self.vector_edit == Some(id), |el| {
                el.cursor(CursorStyle::Arrow)
            })
            .when(!self.layer_editable(id), |el| el.cursor(CursorStyle::Arrow))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                    let event = &gpui::MouseDownEvent {
                        position: window.raw_mouse_position(),
                        ..event.clone()
                    };
                    if this.space_down {
                        this.begin(
                            GestureKind::Pan {
                                original: this.view.pan,
                            },
                            event.position,
                            event.button,
                            window,
                            cx,
                        );
                    } else if id != 0 {
                        if !this.layer_editable(id) {
                            this.focus.focus(window, cx);
                            this.select(None, cx);
                            cx.stop_propagation();
                            return;
                        }
                        if crate::scene::boolean::is_boolean(&this.hierarchy, id) {
                            if event.click_count >= 2 && !event.modifiers.shift {
                                if let Some(child) = this.ordered_children(Some(id)).last().copied()
                                {
                                    this.set_selection(BTreeSet::from([child]), cx);
                                }
                            } else if !this.selection_pointer(id, event, window, cx) {
                                this.set_selection(BTreeSet::from([id]), cx);
                                this.batch_before = this.before_geometry();
                                this.begin(
                                    GestureKind::SelectionMove,
                                    event.position,
                                    event.button,
                                    window,
                                    cx,
                                );
                            }
                            cx.stop_propagation();
                            return;
                        }
                        if this.vector_edit == Some(id) {
                            this.vector_pointer(id, event, window, cx);
                            return;
                        }
                        if this.selection_pointer(id, event, window, cx) {
                            return;
                        }
                        if event.click_count >= 2 && !event.modifiers.shift {
                            if this.start_image_crop(id, window, cx) {
                                cx.stop_propagation();
                                return;
                            }
                            if this.shapes.iter().any(|s| s.id == id && s.kind.is_asset()) {
                                this.select_shape(id, cx);
                                if this.selected_shape().unwrap().kind == ShapeKind::Video {
                                    this.play_video(id, window, cx);
                                } else if this.selected_shape().unwrap().kind == ShapeKind::Audio {
                                    this.control_audio(
                                        id,
                                        crate::scene::presentation::MediaCommand::Toggle,
                                        cx,
                                    );
                                }
                                cx.stop_propagation();
                                return;
                            }
                            this.enter_vector_edit(id, window, cx);
                            cx.stop_propagation();
                            return;
                        }
                        this.select_shape(id, cx);
                        if let Some(shape) = this.selected_shape() {
                            this.begin(
                                GestureKind::Shape {
                                    id,
                                    original: shape.rect,
                                    handle: None,
                                },
                                event.position,
                                event.button,
                                window,
                                cx,
                            );
                        }
                    }
                }),
            )
            .when(shape.kind.is_playable(), |el| {
                el.child(self.media_surface(shape, outset))
            });
        crate::scene::rotation::surface(
            element,
            shape.layer.rotation,
            width + outset * 2.,
            height + outset * 2.,
            self.effect_padding(id),
        )
    }

    pub(super) fn shape_controls(
        &self,
        shape: &Shape,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let id = shape.id;
        let origin = self.parent_origin(shape.board);
        let position = self.view.screen(origin + point(shape.rect.x, shape.rect.y));
        let width = shape.rect.width * self.view.zoom;
        let height = shape.rect.height * self.view.zoom;
        let outset = GeometryKey::outset(shape, self.view.zoom);
        let selected = self.selected_shape == Some(id);
        let element = div()
            .id(("shape-controls", id))
            .absolute()
            .left(px(position.x - outset))
            .top(px(position.y - outset))
            .w(px(width + outset * 2.))
            .h(px(height + outset * 2.))
            .when(
                selected
                    && self.vector_edit != Some(id)
                    && !shape.kind.is_line()
                    && self.image_crop.is_none(),
                |el| {
                    el.child(
                        div()
                            .absolute()
                            .left(px(outset))
                            .top(px(outset))
                            .w(px(width))
                            .h(px(height))
                            .border_1()
                            .border_color(ACCENT.color()),
                    )
                    .children(Handle::ALL.into_iter().enumerate().map(|(index, handle)| {
                        let x = (handle.0 as f32 + 1.) * 0.5 * width + outset;
                        let y = (handle.1 as f32 + 1.) * 0.5 * height + outset;
                        let cursor = rotation::handle_cursor(handle, shape.layer.rotation);
                        let corner = handle.0 != 0 && handle.1 != 0;
                        // Reserve the corner targets; the rest of each edge resizes
                        // without adding a visible midpoint or changing the hit slop.
                        let (left, top, hit_width, hit_height) = if handle.0 == 0 {
                            (outset + 6., y - 6., (width - 12.).max(0.), 12.)
                        } else if handle.1 == 0 {
                            (x - 6., outset + 6., 12., (height - 12.).max(0.))
                        } else {
                            (x - 6., y - 6., 12., 12.)
                        };
                        div()
                            .id(("shape-handle", index))
                            .debug_selector(move || format!("shape-handle-{index}"))
                            .absolute()
                            .left(px(left))
                            .top(px(top))
                            .w(px(hit_width))
                            .h(px(hit_height))
                            .cursor(cursor)
                            .flex()
                            .items_center()
                            .justify_center()
                            .when(corner, |el| {
                                el.child(
                                    div()
                                        .debug_selector(move || format!("shape-corner-{index}"))
                                        .size(px(7.))
                                        .bg(Color::Handle.color())
                                        .border_1()
                                        .border_color(ACCENT.color()),
                                )
                            })
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(
                                    move |this, event: &gpui::MouseDownEvent, window, cx| {
                                        let event = &gpui::MouseDownEvent {
                                            position: window.raw_mouse_position(),
                                            ..event.clone()
                                        };
                                        if this.space_down {
                                            this.begin(
                                                GestureKind::Pan {
                                                    original: this.view.pan,
                                                },
                                                event.position,
                                                event.button,
                                                window,
                                                cx,
                                            );
                                        } else if let Some(shape) = this.selected_shape() {
                                            this.begin(
                                                GestureKind::Shape {
                                                    id,
                                                    original: shape.rect,
                                                    handle: Some(handle),
                                                },
                                                event.position,
                                                event.button,
                                                window,
                                                cx,
                                            );
                                        }
                                    },
                                ),
                            )
                    }))
                },
            )
            .when(
                selected && shape.kind.is_line() && self.vector_edit != Some(id),
                |el| el.children(self.line_handles(shape, outset, cx)),
            )
            .when(
                self.vector_edit == Some(id) || (shape.kind == ShapeKind::Bezier && id == 0),
                |el| el.children(self.bezier_handles(&self.vector_handle_shape(shape), outset, cx)),
            )
            .when(
                selected && self.vector_edit != Some(id) && self.image_crop.is_none(),
                |el| el.children(self.rotation_handles(id, width, height, outset, cx)),
            );
        crate::scene::rotation::surface(
            element,
            shape.layer.rotation,
            width + outset * 2.,
            height + outset * 2.,
            (if self.vector_edit == Some(id) {
                // Control handles can extend well outside the curve's true bounds.
                shape
                    .nodes
                    .0
                    .iter()
                    .flat_map(|n| [n.anchor, n.incoming, n.outgoing])
                    .map(|p| {
                        ((p.x - 0.5) * width).hypot((p.y - 0.5) * height) + 8.
                            - width.min(height) / 2.
                            - outset
                    })
                    .fold(0., f32::max)
            } else {
                0.
            })
            .max(self.effect_padding(id)),
        )
    }
}

fn paint_path(
    path: &Path<Pixels>,
    origin: Point<Pixels>,
    scale: f32,
    color: gpui::Background,
    window: &mut Window,
) {
    let mut path = path.clone();
    path.bounds.origin = path.bounds.origin * scale + origin;
    path.bounds.size = path.bounds.size.map(|v| v * scale);
    for vertex in &mut path.vertices {
        vertex.xy_position = vertex.xy_position * scale + origin;
    }
    window.paint_path(path, color);
}

#[cfg(test)]
mod tests;
