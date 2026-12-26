use super::{ImageFill, ImageFit, Placement};
use crate::{
    asset::FileAsset,
    geometry::{Point, Rect, around, center, vector},
    history::Change,
    paint::FillMode,
    presentation::{Trigger, property::Property},
    shape::{Artboard, Shape, ShapeKind},
};
use std::sync::Arc;

pub enum Target<A> {
    Media,
    Fill(usize),
    Action {
        generation: usize,
        source: usize,
        trigger: Trigger,
        property: Box<Property<A>>,
    },
}

/// The preview owns its placement until the editor accepts the crop.
pub struct Crop<A> {
    pub id: usize,
    pub target: Target<A>,
    pub frame: Rect,
    pub rotation: f32,
    pub image: ImageFill<A>,
    source: [u32; 2],
}

impl<S, C> Crop<Arc<FileAsset<S, C>>> {
    pub fn new(
        id: usize,
        target: Target<Arc<FileAsset<S, C>>>,
        frame: Rect,
        rotation: f32,
        image: ImageFill<Arc<FileAsset<S, C>>>,
    ) -> Option<Self> {
        let asset = image.asset.as_ref()?;
        if asset.kind().is_playable() || asset.width == 0 || asset.height == 0 {
            return None;
        }
        let source = [asset.width, asset.height];
        Some(Self {
            id,
            target,
            frame,
            rotation,
            image,
            source,
        })
    }
}

impl<A> Crop<A> {
    fn local(&self, world: Point) -> Point {
        around(world, center(self.frame), -self.rotation)
    }

    pub fn contains(&self, world: Point) -> bool {
        let p = self.local(world);
        p.x >= self.frame.x
            && p.x <= self.frame.x + self.frame.width
            && p.y >= self.frame.y
            && p.y <= self.frame.y + self.frame.height
    }

    pub fn pan(&mut self, original: Placement, delta: Point) {
        self.image.placement = original;
        self.image.placement.pan(
            vector(delta, -self.rotation),
            self.frame,
            self.source,
            self.image.fit,
        );
    }

    pub fn zoom(&mut self, factor: f32, world: Option<Point>) {
        let anchor = world.map_or_else(|| center(self.frame), |p| self.local(p));
        self.image.placement.zoom_at(
            self.image.placement.zoom * factor,
            anchor,
            self.frame,
            self.source,
            self.image.fit,
        );
    }
}

impl<A: Clone> ImageFill<A> {
    pub fn media(shape: &Shape<A>) -> Self {
        Self {
            asset: shape.asset.clone(),
            fit: ImageFit::Contain,
            placement: shape.media_placement,
            ..Default::default()
        }
    }
}

pub fn primary<A: Clone>(
    id: usize,
    shapes: &[Shape<A>],
    boards: &[Artboard<A>],
) -> Option<(ImageFill<A>, Target<A>)> {
    if let Some(shape) = shapes.iter().find(|s| s.id == id) {
        if shape.kind == ShapeKind::Image {
            return Some((ImageFill::media(shape), Target::Media));
        }
        return (shape.fill_enabled && shape.can_fill() && shape.fill_mode == FillMode::Image)
            .then(|| (shape.image_fill.clone(), Target::Fill(0)));
    }
    boards
        .iter()
        .find(|b| b.id == id && b.fill_mode == FillMode::Image)
        .map(|b| (b.image_fill.clone(), Target::Fill(0)))
}

impl<A: Clone + PartialEq> Crop<A> {
    pub fn commit_primary(
        &self,
        shapes: &mut [Shape<A>],
        boards: &mut [Artboard<A>],
    ) -> Option<Change<A>> {
        let id = self.id;
        let (current, target) = primary(id, shapes, boards)?;
        if !matches!(
            (&self.target, target),
            (Target::Media, Target::Media) | (Target::Fill(0), Target::Fill(0))
        ) || current.asset != self.image.asset
            || current.placement == self.image.placement
        {
            return None;
        }
        if let Some(index) = shapes.iter().position(|s| s.id == id) {
            let shape = &mut shapes[index];
            let before = Box::new(shape.clone());
            if matches!(self.target, Target::Media) {
                shape.media_placement = self.image.placement;
            } else {
                shape.image_fill.placement = self.image.placement;
            }
            Some(Change::Shape {
                id,
                index,
                value: Some(before),
            })
        } else {
            let index = boards.iter().position(|b| b.id == id)?;
            let before = boards[index].clone();
            boards[index].image_fill.placement = self.image.placement;
            Some(Change::Board {
                id,
                index,
                value: Some(before),
            })
        }
    }
}
