//! Resolve visible layers and their compositing scopes before handing off to a UI renderer.
use crate::{
    boolean::Contours,
    editor::{Editor, TextBox},
    effects::backdrop::Filter,
    geometry::Rect,
    layer::LayerState,
    mask::{self, Outline},
    path::GeometryKey,
    presentation::scroll::{Node, State},
    scene_index::Index,
    shape::{Artboard, Shape, ShapeKind},
    viewport::Viewport,
};
use std::{
    collections::{BTreeSet, HashMap},
    rc::Rc,
};

/// One viewport of the current editor, optionally restricted to a presentation root.
#[derive(Clone, Copy)]
pub struct Scene<'a> {
    pub index: &'a Index,
    pub root: Option<usize>,
    pub viewport: Rect,
    pub scroll: &'a State,
}

pub enum Item<'a, A, T> {
    Board(&'a Artboard<A>),
    Text(&'a TextBox<T>),
    Group(Rect),
    Shape {
        shape: &'a Shape<A>,
        contours: Option<Contours>,
        paint: bool,
        source: Option<usize>,
    },
}

/// Elements are owned by the host. The core visits only visible or actively edited items.
pub trait Renderer<A, T> {
    type Element;
    fn editing(&self, _binding: &T) -> bool {
        false
    }

    fn draw(
        &mut self,
        id: usize,
        item: Item<'_, A, T>,
        scroll: Option<&Node>,
    ) -> Option<Self::Element>;

    fn mask(
        &mut self,
        id: usize,
        view: Viewport,
        children: Vec<Self::Element>,
        outline: Rc<Outline>,
    ) -> Self::Element;

    fn composite(
        &mut self,
        background: Vec<Self::Element>,
        foreground: Vec<Self::Element>,
        state: LayerState,
        backdrop: Option<Filter>,
    ) -> Self::Element;
}

type Layer<E> = (LayerState, Vec<E>, Option<Filter>);

/// Backdrop filters sample only the preceding siblings in their isolated scope.
fn compose<A, T, R: Renderer<A, T>>(
    renderer: &mut R,
    layers: impl IntoIterator<Item = Layer<R::Element>>,
) -> Vec<R::Element> {
    let mut result = Vec::new();
    for (state, elements, backdrop) in layers {
        if let Some(filter) = backdrop.filter(|_| !result.is_empty()) {
            let artwork = std::mem::take(&mut result);
            result.push(renderer.composite(
                Vec::new(),
                artwork,
                LayerState::default(),
                Some(filter),
            ));
        }
        if elements.is_empty() {
            continue;
        }
        if !state.composited() {
            result.extend(elements);
            continue;
        }
        let background = if state.blend.is_normal() {
            Vec::new()
        } else {
            std::mem::take(&mut result)
        };
        result.push(renderer.composite(background, elements, state, None));
    }
    result
}

impl<A: Clone + PartialEq, T> Editor<A, T> {
    /// Supply the same index for content and editor decorations during one frame.
    pub fn render_canvas<'a, R: Renderer<A, T>>(
        &'a self,
        scene: Scene<'_>,
        drafts: impl IntoIterator<Item = &'a Shape<A>>,
        renderer: &mut R,
    ) -> Vec<R::Element> {
        let Scene {
            index,
            root: frame,
            viewport,
            scroll,
        } = scene;
        let board_at = |id: &usize| index.boards.get(id).map(|i| &self.boards[*i]);
        let text_at = |id: &usize| index.texts.get(id).map(|i| &self.texts[*i]);
        let shape_at = |id: &usize| index.shapes.get(id).map(|i| &self.shapes[*i]);
        let parent = |id: &usize| {
            self.hierarchy
                .parents
                .get(id)
                .copied()
                .or_else(|| self.hierarchy.groups.get(id).and_then(|g| g.board))
                .or_else(|| shape_at(id).and_then(|s| s.board))
                .or_else(|| text_at(id).and_then(|t| t.board))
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
        let consumed = |id| has_booleans && crate::boolean::consumed(&self.hierarchy, id, included);
        let mask_source = |id| has_masks && crate::mask::is_source(&self.hierarchy, id, included);
        let retained = self
            .selection_ids()
            .into_iter()
            .chain(self.vector_edit)
            .chain(
                self.texts
                    .iter()
                    .filter(|t| renderer.editing(&t.editor))
                    .map(|t| t.id),
            );
        let visible_order = if scroll.scrolling {
            order
                .iter()
                .copied()
                .filter(|id| self.playback_visible(scroll, *id, viewport))
                .collect()
        } else {
            index.visible_order(viewport, self.view.zoom, retained)
        };
        let mut scopes: BTreeSet<_> = self
            .boards
            .iter()
            .map(|b| (b.id, b.layer))
            .chain(self.shapes.iter().map(|s| (s.id, s.layer)))
            .chain(self.texts.iter().map(|t| (t.id, t.layer)))
            .chain(self.hierarchy.groups.iter().map(|(id, g)| (*id, g.layer)))
            .filter(|(_, layer)| layer.composited())
            .map(|(id, _)| id)
            .filter(|id| included.contains(id))
            .collect();
        let needs_backdrop = scopes.is_empty()
            && self.hierarchy.effects.keys().any(|id| {
                included.contains(id)
                    && self.background_blur_filter(*id, viewport, scroll).is_some()
            });
        let mut active_nodes = BTreeSet::new();
        if has_masks || !scopes.is_empty() || needs_backdrop {
            for id in &visible_order {
                let mut next = Some(*id);
                while let Some(id) = next.filter(|id| included.contains(id)) {
                    if !active_nodes.insert(id) {
                        break;
                    }
                    next = parent(&id);
                }
            }
        }
        let masks = self.mask_cache.borrow_mut().outlines(
            &self.hierarchy,
            &self.shapes,
            &self.boards,
            &mut self.boolean_cache.borrow_mut(),
            &active_nodes,
        );
        scopes.extend(masks.keys().copied());
        let elements: Vec<_> = visible_order
            .into_iter()
            .filter(|id| frame.is_none() || included.contains(id))
            .filter_map(|id| {
                let consumed = consumed(id) || mask_source(id);
                self.draw_layer(scene, id, consumed, renderer)
                    .map(|el| (id, el))
            })
            .collect();
        let drafts: Vec<_> = drafts
            .into_iter()
            .filter_map(|shape| {
                renderer.draw(
                    shape.id,
                    Item::Shape {
                        shape,
                        contours: None,
                        paint: true,
                        source: None,
                    },
                    None,
                )
            })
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
        if active_nodes.is_empty() || (scopes.is_empty() && !needs_backdrop) {
            return elements
                .into_iter()
                .map(|(_, el)| el)
                .chain(drafts)
                .collect();
        }
        let mut rendered: HashMap<_, _> = elements.into_iter().collect();
        // The order visits parents before children. Resolve each object's
        // nearest compositing scope once instead of rescanning scene objects.
        let mut scope_parents = HashMap::new();
        let render_order: Vec<_> = order
            .iter()
            .copied()
            .filter(|id| active_nodes.contains(id))
            .collect();
        for id in &render_order {
            let parent = parent(id);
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
        let mut groups: HashMap<usize, Vec<Layer<R::Element>>> = HashMap::new();
        let mut roots = Vec::new();
        let mut overlays = Vec::new();
        for id in render_order.iter().rev().copied() {
            let mut content: Vec<_> = rendered.remove(&id).into_iter().collect();
            if mask_source(id) {
                overlays.extend(content);
                continue;
            }
            if scopes.contains(&id) {
                let children = compose(
                    renderer,
                    groups.remove(&id).unwrap_or_default().into_iter().rev(),
                );
                if let Some(outline) = masks.get(&id).filter(|_| !children.is_empty()) {
                    let mut view = self.view;
                    let source = mask::source(&self.hierarchy, id).unwrap_or(id);
                    view.pan -= scroll.offset(source) * view.zoom;
                    content.push(renderer.mask(id, view, children, outline.clone()));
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
                .then(|| self.background_blur_filter(id, viewport, scroll))
                .flatten();
            siblings.push((state, content, backdrop));
        }
        compose(renderer, roots.into_iter().rev())
            .into_iter()
            .chain(drafts)
            .chain(overlays)
            .collect()
    }

    fn draw_layer<R: Renderer<A, T>>(
        &self,
        scene: Scene<'_>,
        id: usize,
        consumed: bool,
        renderer: &mut R,
    ) -> Option<R::Element> {
        let Scene {
            index,
            root,
            viewport,
            scroll,
        } = scene;
        let board_at = |id: &usize| index.boards.get(id).map(|i| &self.boards[*i]);
        let text_at = |id: &usize| index.texts.get(id).map(|i| &self.texts[*i]);
        let shape_at = |id: &usize| index.shapes.get(id).map(|i| &self.shapes[*i]);
        let visible = |mut rect: Rect, board: Option<usize>, rotation: f32, margin: f32| {
            if scroll.scrolling {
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
            crate::geometry::intersects(rect, rotation, viewport)
        };
        if consumed && !self.is_selected(id) && self.vector_edit != Some(id) {
            return None;
        }
        let node = scroll.nodes.get(&id).filter(|_| scroll.active);
        let shadow_margin = self.effect_padding(id);
        let item = if let Some(board) = board_at(&id) {
            let mut rect = board.rect;
            rect.width = rect.width.max(100. / self.view.zoom);
            if !self.is_selected(id) && !visible(rect, None, 0., 32. + shadow_margin) {
                return None;
            }
            Item::Board(board)
        } else if let Some(text) = text_at(&id) {
            if !renderer.editing(&text.editor)
                && !self.is_selected(id)
                && !visible(
                    text.rect,
                    text.board,
                    text.layer.rotation,
                    32. + shadow_margin,
                )
            {
                return None;
            }
            Item::Text(text)
        } else if self.hierarchy.groups.contains_key(&id) {
            let special = self.hierarchy.layouts.contains_key(&id)
                || crate::boolean::is_boolean(&self.hierarchy, id)
                || crate::mask::source(&self.hierarchy, id).is_some();
            let bounds = if special {
                self.group_bounds(id)
            } else {
                index.groups.get(&id).copied()
            }?;
            if !special && !self.is_selected(id) && !visible(bounds, None, 0., 32. + shadow_margin)
            {
                return None;
            }
            if !consumed
                && crate::boolean::is_boolean(&self.hierarchy, id)
                && let Some(g) = self.boolean_geometry(id)
            {
                let item = Item::Shape {
                    shape: &g.shape,
                    contours: Some(g.contours),
                    paint: true,
                    source: Some(g.source),
                };
                return renderer.draw(id, item, node);
            }
            Item::Group(bounds)
        } else {
            let shape = shape_at(&id)?;
            if root.is_some() && shape.kind == ShapeKind::Audio {
                return None;
            }
            if !self.is_selected(id)
                && self.vector_edit != Some(id)
                && !visible(
                    shape.rect,
                    shape.board,
                    shape.layer.rotation,
                    GeometryKey::outset(shape, self.view.zoom) + 16. + shadow_margin,
                )
            {
                return None;
            }
            Item::Shape {
                shape,
                contours: None,
                paint: !consumed,
                source: None,
            }
        };
        renderer.draw(id, item, node)
    }
}
