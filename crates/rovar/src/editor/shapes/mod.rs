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
pub(super) use bezier_tool::BezierDraft;
pub(super) use corners::State as Corners;
#[cfg(test)]
mod expanded_tests;
mod geometry;
mod inspector;
mod nodes;
mod vector_edit;
pub(super) use drawing::Draft;
use geometry::Geometry;
pub(super) use geometry::GeometryKey;
pub(super) use nodes::NodeAction;
use std::{
    cell::RefCell,
    collections::{BTreeSet, HashMap},
};

pub(super) type ShapePaths = Rc<RefCell<HashMap<usize, Rc<Geometry>>>>;

impl Workspace {
    pub(super) fn selected_shape(&self) -> Option<&Shape> {
        self.shapes
            .iter()
            .find(|s| Some(s.id) == self.selected_shape)
    }
    pub(super) fn edit_shape<R>(&mut self, change: impl FnOnce(&mut Shape) -> R) -> Option<R> {
        let index = self
            .shapes
            .iter()
            .position(|s| Some(s.id) == self.selected_shape)?;
        let before = self.shapes[index].clone();
        let result = change(&mut self.shapes[index]);
        let shape = &mut self.shapes[index];
        if (shape.color != before.color
            || shape.fill_mode != before.fill_mode
            || shape.gradient != before.gradient)
            && shape.color_style == before.color_style
        {
            shape.color_style = None;
        }
        if (shape.stroke.color != before.stroke.color
            || shape.stroke.fill_mode != before.stroke.fill_mode
            || shape.stroke.gradient != before.stroke.gradient)
            && shape.stroke.color_style == before.stroke.color_style
        {
            shape.stroke.color_style = None;
        }
        if before != self.shapes[index] {
            let mut changes: Vec<_> = self
                .fix_layout_size(before.id, before.rect, self.shapes[index].rect)
                .into_iter()
                .collect();
            changes.push(Change::Shape {
                id: before.id,
                index,
                value: Some(Box::new(before)),
            });
            self.history.borrow_mut().record(changes, None);
        }
        Some(result)
    }
    pub(super) fn select_shape(&mut self, id: usize, cx: &mut Context<Self>) {
        if !self.layer_editable(id) {
            return;
        }
        let Some(board) = self.shapes.iter().find(|s| s.id == id).map(|s| s.board) else {
            return;
        };
        let changed = self.selected_shape != Some(id);
        let duplicate = self
            .duplicate
            .take()
            .filter(|d| d.ids == std::collections::BTreeSet::from([id]));
        self.reset_selection(board, cx);
        self.selected_shape = Some(id);
        self.duplicate = duplicate;
        if changed {
            self.inspector.stroke_editing = self.selected_shape().unwrap().kind.is_path();
            let shape = self.selected_shape().unwrap();
            self.inspector.paint_stops = [
                shape.gradient.stops()[0].id,
                shape.stroke.gradient.stops()[0].id,
            ];
        }
        self.inspector.active_stop = self
            .selected_shape()
            .unwrap()
            .paint_gradient(self.inspector.stroke_editing)
            .stops()[0]
            .id;
        self.sync_fields(cx);
        cx.notify();
    }
    #[cfg(test)]
    pub(super) fn content_elements(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        self.content_elements_in_frame(
            window,
            cx,
            self.presentation.playback.as_ref().map(|p| p.current),
        )
    }

    pub(super) fn content_elements_in_frame(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
        frame: Option<usize>,
    ) -> Vec<AnyElement> {
        self.content_elements_indexed(window, cx, frame, self.scene_index())
    }

    pub(super) fn content_elements_indexed(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
        frame: Option<usize>,
        index: Rc<super::scene_index::Index>,
    ) -> Vec<AnyElement> {
        let board_at = |id: &usize| index.boards.get(id).map(|i| &self.boards[*i]);
        let text_at = |id: &usize| index.texts.get(id).map(|i| &self.texts[*i]);
        let shape_at = |id: &usize| index.shapes.get(id).map(|i| &self.shapes[*i]);
        // Use this frame's window size: canvas bounds still describe the previous
        // layout when the window is resized. The larger viewport is conservative.
        let viewport_size = window.viewport_size();
        let origin = self.view.world(point(0., 0.));
        let viewport = Rect {
            x: origin.x,
            y: origin.y,
            width: f32::from(viewport_size.width) / self.view.zoom,
            height: f32::from(viewport_size.height) / self.view.zoom,
        };
        let visible = |mut rect: Rect, board: Option<usize>, rotation: f32, margin: f32| {
            if self.presentation.scroll.scrolling {
                return true;
            }
            // Before the canvas has its first layout, retain all objects.
            if viewport.width <= 0. || viewport.height <= 0. {
                return true;
            }
            if let Some(board) = board.and_then(|id| board_at(&id)) {
                rect.x += board.rect.x;
                rect.y += board.rect.y;
            }
            let margin = margin / self.view.zoom;
            rect.x -= margin;
            rect.y -= margin;
            rect.width += margin * 2.;
            rect.height += margin * 2.;
            crate::scene::rotation::intersects(rect, rotation, viewport)
        };
        let mut order = std::borrow::Cow::Borrowed(&index.order);
        if let Some(frame) = frame {
            order
                .to_mut()
                .retain(|id| *id == frame || self.ancestors(*id).contains(&frame));
        }
        let frame_included = frame.map(|_| order.iter().copied().collect());
        let included = frame_included.as_ref().unwrap_or(&index.included);
        let has_booleans = self.hierarchy.groups.values().any(|g| g.boolean.is_some());
        let has_masks = self.hierarchy.groups.values().any(|g| g.mask.is_some());
        let consumed =
            |id| has_booleans && crate::scene::boolean::consumed(&self.hierarchy, id, included);
        let mask_source =
            |id| has_masks && crate::scene::mask::is_source(&self.hierarchy, id, included);
        let retained = self
            .selection_ids()
            .into_iter()
            .chain(self.vector_edit)
            .chain(
                self.texts
                    .iter()
                    .filter(|t| t.editor.read(cx).editing)
                    .map(|t| t.id),
            );
        let visible_order = if self.presentation.scroll.scrolling {
            order
                .iter()
                .copied()
                .filter(|id| self.playback_visible(*id, viewport))
                .collect()
        } else {
            index.visible_order(viewport, self.view.zoom, retained)
        };
        let mut active_nodes = BTreeSet::new();
        for id in &visible_order {
            let mut next = Some(*id);
            while let Some(id) = next.filter(|id| included.contains(id)) {
                if !active_nodes.insert(id) {
                    break;
                }
                next = self
                    .hierarchy
                    .parents
                    .get(&id)
                    .copied()
                    .or_else(|| self.hierarchy.groups.get(&id).and_then(|g| g.board))
                    .or_else(|| shape_at(&id).and_then(|s| s.board))
                    .or_else(|| text_at(&id).and_then(|t| t.board));
            }
        }
        let active_masks = active_nodes
            .iter()
            .copied()
            .filter(|id| crate::scene::mask::source(&self.hierarchy, *id).is_some())
            .collect();
        let masks = self.mask_cache.borrow_mut().outlines(
            &self.hierarchy,
            &self.shapes,
            &self.boards,
            &mut self.boolean_cache.borrow_mut(),
            &active_masks,
        );
        let scopes: std::collections::BTreeSet<_> = self
            .boards
            .iter()
            .map(|b| (b.id, b.layer))
            .chain(self.shapes.iter().map(|s| (s.id, s.layer)))
            .chain(self.texts.iter().map(|t| (t.id, t.layer)))
            .chain(self.hierarchy.groups.iter().map(|(id, g)| (*id, g.layer)))
            .filter(|(id, layer)| layer.composited() || masks.contains_key(id))
            .map(|(id, _)| id)
            .filter(|id| included.contains(id))
            .collect();
        let mut elements: Vec<_> = visible_order
            .iter()
            .copied()
            .filter(|id| frame.is_none() || included.contains(id))
            .filter_map(|id| {
                let consumed = consumed(id) || mask_source(id);
                if consumed && !self.is_selected(id) && self.vector_edit != Some(id) {
                    return None;
                }
                let shadow_margin = self.effect_padding(id);
                if let Some(board) = board_at(&id) {
                    let mut rect = board.rect;
                    rect.width = rect.width.max(100. / self.view.zoom);
                    (self.is_selected(id) || visible(rect, None, 0., 32. + shadow_margin))
                        .then(|| (id, self.board_element(board, cx).into_any_element()))
                } else if let Some(text) = text_at(&id) {
                    (text.editor.read(cx).editing
                        || self.is_selected(id)
                        || visible(
                            text.rect,
                            text.board,
                            text.layer.rotation,
                            32. + shadow_margin,
                        ))
                    .then(|| (id, self.text_element(text, cx).into_any_element()))
                } else if self.hierarchy.groups.contains_key(&id) {
                    let special = self.hierarchy.layouts.contains_key(&id)
                        || crate::scene::boolean::is_boolean(&self.hierarchy, id)
                        || crate::scene::mask::source(&self.hierarchy, id).is_some();
                    let bounds = if special {
                        self.group_bounds(id)
                    } else {
                        index.groups.get(&id).copied()
                    }?;
                    if !special
                        && !self.is_selected(id)
                        && !visible(bounds, None, 0., 32. + shadow_margin)
                    {
                        return None;
                    }
                    if crate::scene::boolean::is_boolean(&self.hierarchy, id) && !consumed {
                        self.boolean_geometry(id)
                            .map(|g| {
                                (
                                    id,
                                    self.shape_render(
                                        &g.shape,
                                        Some(g.contours),
                                        true,
                                        Some(g.source),
                                        cx,
                                    )
                                    .into_any_element(),
                                )
                            })
                            .or_else(|| self.group_element(id, bounds, cx).map(|el| (id, el)))
                    } else {
                        self.group_element(id, bounds, cx).map(|el| (id, el))
                    }
                } else {
                    shape_at(&id)
                        .filter(|s| frame.is_none() || s.kind != ShapeKind::Audio)
                        .filter(|s| {
                            self.is_selected(id)
                                || self.vector_edit == Some(id)
                                || visible(
                                    s.rect,
                                    s.board,
                                    s.layer.rotation,
                                    GeometryKey::outset(s, self.view.zoom) + 16. + shadow_margin,
                                )
                        })
                        .map(|s| {
                            (
                                id,
                                self.shape_render(s, None, !consumed, None, cx)
                                    .into_any_element(),
                            )
                        })
                }
            })
            .collect();
        if let Some(draft) = &self.draft {
            elements.push((
                usize::MAX,
                self.shape_element(&draft.shape, cx).into_any_element(),
            ));
        }
        if let Some(draft) = &self.bezier_draft {
            elements.push((
                usize::MAX,
                self.shape_element(&draft.shape, cx).into_any_element(),
            ));
        }
        let elements: Vec<_> = elements
            .into_iter()
            .map(|(id, element)| (id, self.playback_scrolled_element(id, element)))
            .collect();
        let layer_state = |id| {
            self.hierarchy
                .groups
                .get(&id)
                .map(|g| g.layer)
                .or_else(|| board_at(&id).map(|b| b.layer))
                .or_else(|| shape_at(&id).map(|s| s.layer))
                .or_else(|| text_at(&id).map(|t| t.layer))
                .unwrap_or_default()
        };
        if scopes.is_empty()
            && !self.hierarchy.effects.keys().any(|id| {
                included.contains(id) && self.background_blur_filter(*id, viewport).is_some()
            })
        {
            return elements.into_iter().map(|(_, el)| el).collect();
        }
        let mut rendered: HashMap<_, Vec<_>> = elements
            .into_iter()
            .map(|(id, el)| (id, vec![el]))
            .collect();
        // The order visits parents before children. Resolve each object's
        // nearest compositing scope once instead of rescanning scene objects.
        let mut scope_parents = HashMap::new();
        let render_order: Vec<_> = order
            .iter()
            .copied()
            .filter(|id| active_nodes.contains(id))
            .collect();
        for id in &render_order {
            let parent = self
                .hierarchy
                .parents
                .get(id)
                .copied()
                .or_else(|| self.hierarchy.groups.get(id).and_then(|g| g.board))
                .or_else(|| shape_at(id).and_then(|s| s.board))
                .or_else(|| text_at(id).and_then(|t| t.board));
            let scope = parent.and_then(|parent| {
                if scopes.contains(&parent) {
                    Some(parent)
                } else {
                    scope_parents.get(&parent).copied().flatten()
                }
            });
            scope_parents.insert(*id, scope);
        }
        // Capture each isolated group once, preserving its internal stacking.
        let mut groups: HashMap<usize, Vec<super::blend::paint::Layer>> = HashMap::new();
        let mut roots = Vec::new();
        let mut overlays = Vec::new();
        for id in render_order.iter().rev().copied() {
            let mut content = rendered.remove(&id).unwrap_or_default();
            if mask_source(id) {
                overlays.extend(content);
                continue;
            }
            if scopes.contains(&id) {
                let children = super::blend::paint::compose(
                    groups.remove(&id).unwrap_or_default().into_iter().rev(),
                );
                if let Some(outline) = masks.get(&id).filter(|_| !children.is_empty()) {
                    content.push(
                        self.mask_element(
                            id,
                            div()
                                .absolute()
                                .inset_0()
                                .children(children)
                                .into_any_element(),
                            outline.clone(),
                        ),
                    );
                } else {
                    content.extend(children);
                }
            }
            let state = layer_state(id);
            let siblings = if let Some(parent) = scope_parents[&id] {
                groups.entry(parent).or_default()
            } else {
                &mut roots
            };
            let backdrop = (!consumed(id))
                .then(|| self.background_blur_filter(id, viewport))
                .flatten();
            siblings.push((state, content, backdrop));
        }
        super::blend::paint::compose(roots.into_iter().rev())
            .into_iter()
            .chain(rendered.remove(&usize::MAX).unwrap_or_default())
            .chain(overlays)
            .collect()
    }

    fn background_blur_filter(
        &self,
        id: usize,
        viewport: Rect,
    ) -> Option<crate::scene::effects::backdrop::Filter> {
        use crate::scene::effects::backdrop::{self, Region};
        let radius = backdrop::radius(self.hierarchy.effects.get(&id)?);
        if radius == 0. {
            return None;
        }
        let mut rect = self.world_rect(id)?;
        let offset = self.playback_scroll_offset(id);
        rect.x -= offset.x;
        rect.y -= offset.y;
        let (rotation, corners, ellipse, parent) =
            if let Some(board) = self.boards.iter().find(|b| b.id == id) {
                (board.layer.rotation, [0.; 4], false, None)
            } else {
                let shape = self
                    .shapes
                    .iter()
                    .find(|s| s.id == id && backdrop::supports_shape(s))?;
                (
                    shape.layer.rotation,
                    shape.displayed_radii(),
                    shape.kind == ShapeKind::Ellipse,
                    shape.board,
                )
            };
        let zoom = self.view.zoom;
        let margin = 2. / zoom;
        if viewport.width > 0.
            && viewport.height > 0.
            && !crate::scene::rotation::intersects(
                rect,
                rotation,
                Rect {
                    x: viewport.x - margin,
                    y: viewport.y - margin,
                    width: viewport.width + margin * 2.,
                    height: viewport.height + margin * 2.,
                },
            )
        {
            return None;
        }
        let position = self.view.screen(point(rect.x, rect.y));
        let region = Region {
            rect: Rect {
                x: position.x,
                y: position.y,
                width: rect.width * zoom,
                height: rect.height * zoom,
            },
            rotation,
            corners: corners.map(|r| r * zoom),
            ellipse,
        };
        let clip = parent
            .and_then(|id| self.boards.iter().find(|b| b.id == id))
            .map(|b| {
                let origin = self.view.screen(point(b.rect.x, b.rect.y));
                Rect {
                    x: origin.x,
                    y: origin.y,
                    width: b.rect.width * zoom,
                    height: b.rect.height * zoom,
                }
            });
        Some(backdrop::Filter {
            region,
            radius: radius * zoom,
            opacity: self.blend_state(id).opacity,
            clip,
        })
    }
    fn shape_element(&self, shape: &Shape, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        self.shape_render(shape, None, true, None, cx)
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
                                original: crate::scene::bezier::local(this.view.pan),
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
                                                    original: crate::scene::bezier::local(
                                                        this.view.pan,
                                                    ),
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
