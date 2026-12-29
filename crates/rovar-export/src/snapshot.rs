use crate::{Asset, Backend, Job, Page};
use anyhow::{Context, Result, ensure};
use rovar_core::{
    boolean, components,
    document::Text,
    geometry::{self as rotation, Point, Rect, point},
    layer::LayerState,
    mask,
    shape::ShapeKind,
    text::layout::TextFragment,
};
use rovar_i18n::t;
use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet, HashMap},
    sync::Arc,
};

/// Export planning uses document data, without activating pages or constructing editor views.
pub struct Snapshot<B: Backend> {
    page: Page<B>,
    boolean_cache: RefCell<boolean::Cache<Asset<B>>>,
    layers: HashMap<usize, LayerState>,
}

impl<B: Backend> std::ops::Deref for Snapshot<B> {
    type Target = Page<B>;
    fn deref(&self) -> &Self::Target {
        &self.page
    }
}

impl<B: Backend> Snapshot<B> {
    pub fn new(page: Page<B>) -> Self {
        let layers = page
            .boards
            .iter()
            .map(|node| (node.id, node.layer))
            .chain(page.shapes.iter().map(|node| (node.id, node.layer)))
            .chain(page.texts.iter().map(|node| (node.id, node.layer)))
            .chain(
                page.hierarchy
                    .groups
                    .iter()
                    .map(|(id, node)| (*id, node.layer)),
            )
            .collect();
        Self {
            page,
            boolean_cache: Default::default(),
            layers,
        }
    }

    fn boolean_geometry(&self, id: usize) -> Option<boolean::Geometry<Asset<B>>> {
        self.boolean_cache
            .borrow_mut()
            .get(&self.hierarchy, &self.shapes, id)
    }

    fn parent_origin(&self, board: Option<usize>) -> Point {
        board
            .and_then(|id| self.boards.iter().find(|board| board.id == id))
            .map_or(point(0., 0.), |board| point(board.rect.x, board.rect.y))
    }

    fn layer(&self, id: usize) -> LayerState {
        self.layers.get(&id).copied().unwrap_or_default()
    }

    fn object_rotation(&self, id: usize) -> f32 {
        self.layer(id).rotation
    }

    fn descendants(&self, roots: &BTreeSet<usize>) -> BTreeSet<usize> {
        roots
            .iter()
            .flat_map(|id| components::subtree(self, *id))
            .collect()
    }

    fn world_rect(&self, id: usize) -> Option<Rect> {
        if let Some(group) = self.hierarchy.groups.get(&id) {
            if let Some(source) = mask::source(&self.hierarchy, id)
                && let Some(bounds) = mask::outline(
                    &self.hierarchy,
                    &self.shapes,
                    &self.boards,
                    &mut self.boolean_cache.borrow_mut(),
                    source,
                )
                .bounds()
            {
                return Some(bounds);
            }
            if boolean::is_boolean(&self.hierarchy, id)
                && let Some(geometry) = self
                    .boolean_geometry(id)
                    .filter(|geometry| !geometry.contours.is_empty())
            {
                let mut rect = geometry.shape.rect;
                let origin = self.parent_origin(geometry.shape.board);
                rect.x += origin.x;
                rect.y += origin.y;
                return Some(rect);
            }
            if let Some(layout) = self.hierarchy.layouts.get(&id) {
                let origin = self.parent_origin(group.board);
                return Some(Rect {
                    x: layout.frame.x + origin.x,
                    y: layout.frame.y + origin.y,
                    ..layout.frame
                });
            }
            return components::subtree(self, id)
                .into_iter()
                .filter(|child| *child != id && !self.hierarchy.groups.contains_key(child))
                .filter_map(|child| {
                    self.world_rect(child)
                        .map(|rect| rotation::bounds(rect, self.object_rotation(child)))
                })
                .reduce(rotation::union);
        }
        components::bounds(self, id)
    }

    fn paint_order(&self) -> Vec<usize> {
        let ranks: HashMap<_, _> = self
            .hierarchy
            .order
            .iter()
            .enumerate()
            .map(|(i, id)| (*id, i))
            .collect();
        let mut children: HashMap<Option<usize>, Vec<usize>> = HashMap::new();
        for (id, board) in self
            .boards
            .iter()
            .map(|node| (node.id, None))
            .chain(self.shapes.iter().map(|node| (node.id, node.board)))
            .chain(self.texts.iter().map(|node| (node.id, node.board)))
            .chain(
                self.hierarchy
                    .groups
                    .iter()
                    .map(|(id, node)| (*id, node.board)),
            )
        {
            children
                .entry(self.hierarchy.parents.get(&id).copied().or(board))
                .or_default()
                .push(id);
        }
        for ids in children.values_mut() {
            ids.sort_unstable_by_key(|id| ranks.get(id).map_or((1, *id), |rank| (0, *rank)));
        }
        let mut pending = children.remove(&None).unwrap_or_default();
        pending.reverse();
        let mut result = Vec::new();
        while let Some(id) = pending.pop() {
            if self.layer(id).hidden {
                continue;
            }
            if !self.hierarchy.groups.contains_key(&id)
                || boolean::is_boolean(&self.hierarchy, id)
                || mask::source(&self.hierarchy, id).is_some()
                || self.layer(id).composited()
            {
                result.push(id);
            }
            pending.extend(
                children
                    .remove(&Some(id))
                    .unwrap_or_default()
                    .into_iter()
                    .rev(),
            );
        }
        result
    }

    fn layer_name(&self, id: usize) -> String {
        self.hierarchy
            .names
            .get(&id)
            .cloned()
            .or_else(|| self.hierarchy.groups.get(&id).map(|node| node.name.clone()))
            .or_else(|| {
                self.boards
                    .iter()
                    .find(|node| node.id == id)
                    .map(|node| node.name.clone())
            })
            .or_else(|| {
                self.shapes
                    .iter()
                    .find(|node| node.id == id)
                    .map(|node| node.name.clone())
            })
            .or_else(|| {
                self.texts
                    .iter()
                    .find(|node| node.id == id)
                    .map(|node| {
                        node.content
                            .chars()
                            .take(64)
                            .map(|c| if c.is_whitespace() { ' ' } else { c })
                            .collect::<String>()
                    })
                    .filter(|s| !s.trim().is_empty())
            })
            .unwrap_or_else(|| rovar_i18n::message("text-name", &[("id", id.to_string())]))
    }

    fn export_bounds(&self, id: usize) -> Option<Rect> {
        let mut r = self.world_rect(id)?;
        let boolean = boolean::is_boolean(&self.hierarchy, id)
            .then(|| self.boolean_geometry(id))
            .flatten();
        if let Some(g) = &boolean {
            r = g.shape.rect;
            let origin = self.parent_origin(g.shape.board);
            r.x += origin.x;
            r.y += origin.y;
        }
        if let Some(shape) = self
            .shapes
            .iter()
            .find(|s| s.id == id)
            .or_else(|| boolean.as_ref().map(|g| &g.shape))
        {
            let width = shape.stroke_outset();
            if shape.kind == ShapeKind::Arrow {
                let mut shape = shape.clone();
                if let Some(stroke) = shape
                    .stroke_layers
                    .iter()
                    .filter(|s| s.enabled)
                    .max_by(|a, b| a.width.total_cmp(&b.width))
                    && stroke.width > shape.stroke.width
                {
                    shape.stroke = stroke.clone();
                }
                shape.rect = r;
                for node in shape.editable_nodes() {
                    let right = (r.x + r.width).max(node.anchor.x);
                    let bottom = (r.y + r.height).max(node.anchor.y);
                    r.x = r.x.min(node.anchor.x);
                    r.y = r.y.min(node.anchor.y);
                    r.width = right - r.x;
                    r.height = bottom - r.y;
                }
            }
            r.x -= width;
            r.y -= width;
            r.width += 2. * width;
            r.height += 2. * width;
        }
        if let Some(effects) = self.hierarchy.effects.get(&id) {
            r = rovar_core::effects::bounds(r, effects);
        }
        let rotation = self.object_rotation(id);
        let pivot = rotation::center(self.world_rect(id)?);
        let center = rotation::around(rotation::center(r), pivot, rotation);
        r = rotation::bounds(r, rotation);
        r.x = center.x - r.width / 2.;
        r.y = center.y - r.height / 2.;
        r.width = r.width.max(1.);
        r.height = r.height.max(1.);
        Some(r)
    }

    pub fn configured_jobs(
        &self,
        mut roots: BTreeSet<usize>,
        layout: impl FnMut(&Text) -> Result<Vec<TextFragment<B::Run>>>,
    ) -> Result<Vec<Job<B>>> {
        roots.retain(|id| {
            self.hierarchy
                .exports
                .get(id)
                .is_some_and(|v| !v.is_empty())
        });
        let jobs = self.jobs(roots.clone(), layout)?;
        let mut configured = Vec::new();
        for (id, mut job) in roots.into_iter().zip(jobs) {
            let Some((last, first)) = self.hierarchy.exports[&id].split_last() else {
                continue;
            };
            configured.extend(first.iter().map(|preset| job.with_preset(preset.clone())));
            job.preset = last.clone();
            configured.push(job);
        }
        Ok(configured)
    }

    pub fn jobs(
        &self,
        roots: BTreeSet<usize>,
        mut layout: impl FnMut(&Text) -> Result<Vec<TextFragment<B::Run>>>,
    ) -> Result<Vec<Job<B>>> {
        let doc = &self.page;
        let json = Arc::new(serde_json::to_vec(doc)?);
        let assets = Arc::new(doc.sources());
        let mut jobs = Vec::new();
        let masks = mask::outlines(
            &self.hierarchy,
            &self.shapes,
            &self.boards,
            &mut self.boolean_cache.borrow_mut(),
        );
        let paint_order = self.paint_order();
        for root in roots {
            let ids = self.descendants(&BTreeSet::from([root]));
            let order: Vec<_> = paint_order
                .iter()
                .copied()
                .filter(|id| ids.contains(id))
                .filter(|id| {
                    *id == root
                        || !doc
                            .shapes
                            .iter()
                            .any(|s| s.id == *id && s.kind == ShapeKind::Audio)
                })
                .filter(|id| !boolean::consumed(&self.hierarchy, *id, &ids))
                .filter(|id| !mask::is_source(&self.hierarchy, *id, &ids))
                .collect();
            ensure!(!order.is_empty(), "{}", t("export-empty-selection"));
            if let Some(shape) = doc
                .shapes
                .iter()
                .find(|s| s.id == root && s.kind.is_playable())
            {
                let asset = doc
                    .assets
                    .iter()
                    .find(|a| a.object == root && !a.fill)
                    .context("Missing media asset")?;
                let source = assets
                    .iter()
                    .find(|a| a.hash == asset.hash)
                    .context("Missing media source")?
                    .clone();
                jobs.push(Job {
                    preset: Default::default(),
                    original: Some(source),
                    name: self.layer_name(root),
                    json: json.clone(),
                    assets: assets.clone(),
                    order,
                    bounds: shape.rect,
                    clips: BTreeMap::new(),
                    text: BTreeMap::new(),
                });
                continue;
            }
            ensure!(
                !doc.shapes
                    .iter()
                    .any(|s| order.contains(&s.id) && s.kind == ShapeKind::Video),
                "{}",
                t("export-video-unsupported")
            );
            let boards: BTreeMap<_, _> = doc
                .boards
                .iter()
                .filter(|b| order.contains(&b.id))
                .map(|b| (b.id, b.rect))
                .collect();
            let clips: BTreeMap<_, _> = doc
                .shapes
                .iter()
                .map(|s| (s.id, s.board))
                .chain(doc.texts.iter().map(|s| (s.id, s.board)))
                .chain(doc.hierarchy.groups.iter().map(|(id, g)| (*id, g.board)))
                .filter(|(id, _)| order.contains(id))
                .filter_map(|(id, parent)| parent.and_then(|p| boards.get(&p)).map(|r| (id, *r)))
                .collect();
            let mut bounds = boards.get(&root).and_then(|_| self.export_bounds(root));
            if bounds.is_none() {
                for id in &order {
                    if clips.contains_key(id) {
                        continue;
                    }
                    if let Some(r) = self.export_bounds(*id).and_then(|r| {
                        mask::clip_bounds(
                            r,
                            mask::ancestors(&self.hierarchy, *id, &ids)
                                .iter()
                                .map(|id| masks.get(id).and_then(|o| o.bounds())),
                        )
                    }) {
                        bounds = Some(bounds.map_or(r, |b| rotation::union(b, r)));
                    }
                }
            }
            let text = doc
                .texts
                .iter()
                .filter(|t| order.contains(&t.id))
                .map(|t| Ok((t.id, layout(t)?)))
                .collect::<Result<_>>()?;
            jobs.push(Job {
                preset: Default::default(),
                original: None,
                name: self.layer_name(root),
                json: json.clone(),
                assets: assets.clone(),
                order,
                bounds: bounds.ok_or_else(|| anyhow::anyhow!(t("export-empty-selection")))?,
                clips,
                text,
            });
        }
        ensure!(!jobs.is_empty(), "{}", t("export-empty-selection"));
        Ok(jobs)
    }
}
