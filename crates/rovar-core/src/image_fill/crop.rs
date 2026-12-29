use super::{ImageFill, ImageFit, Placement};
use crate::{
    asset::FileAsset,
    editor::Editor,
    geometry::{Point, Rect, around, center, vector},
    history::Change,
    paint::FillMode,
    presentation::{Action, Trigger, property::Property},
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
        step: usize,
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

fn layer<A: Clone>(
    id: usize,
    index: usize,
    shapes: &[Shape<A>],
    boards: &[Artboard<A>],
) -> Option<(ImageFill<A>, Target<A>)> {
    if index > 0 {
        let fills = shapes
            .iter()
            .find(|s| s.id == id)
            .map(|s| &s.fill_layers)
            .or_else(|| boards.iter().find(|b| b.id == id).map(|b| &b.fill_layers))?;
        let fill = fills.get(index - 1)?;
        return (fill.enabled && fill.fill_mode == FillMode::Image)
            .then(|| (fill.image_fill.clone(), Target::Fill(index)));
    }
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

type Asset<S, C> = Arc<FileAsset<S, C>>;

impl<S, C, T> Editor<Asset<S, C>, T> {
    pub fn layer_crop(&self, id: usize, index: usize) -> Option<Crop<Asset<S, C>>> {
        if !self.layer_editable(id) {
            return None;
        }
        let (image, target) = layer(id, index, &self.shapes, &self.boards)?;
        Crop::new(
            id,
            target,
            self.world_rect(id)?,
            self.object_rotation(id),
            image,
        )
    }

    pub fn action_crop(
        &self,
        source: usize,
        trigger: Trigger,
        step: usize,
    ) -> Option<Crop<Asset<S, C>>> {
        if !self.layer_editable(source) {
            return None;
        }
        let action = self.hierarchy.interactions.get(&source)?.action(trigger)?;
        let Action::SetProperty {
            target: id,
            property,
        } = action.steps().get(step)?
        else {
            return None;
        };
        let paint = property.paint().filter(|p| p.mode == FillMode::Image)?;
        let target = Target::Action {
            generation: self.pages.generation,
            source,
            trigger,
            step,
            property: Box::new(property.clone()),
        };
        Crop::new(
            *id,
            target,
            self.world_rect(*id)?,
            self.object_rotation(*id),
            paint.image.clone(),
        )
    }
}

impl<A: Clone + PartialEq, T> Editor<A, T> {
    pub fn commit_crop(&mut self, crop: &Crop<A>) {
        let id = crop.id;
        let placement = crop.image.placement;
        let index = match &crop.target {
            Target::Action {
                generation,
                source,
                trigger,
                step,
                property,
            } => {
                if self.pages.generation == *generation && self.is_selected(*source) {
                    self.edit_interaction(*source, |item| {
                        if let Some(Action::SetProperty {
                            target,
                            property: current,
                        }) = item.step_mut(*trigger, *step)
                            && *target == id
                            && current == property.as_ref()
                            && let Some(paint) = current.paint_mut()
                        {
                            paint.image.placement = placement;
                        }
                    });
                }
                return;
            }
            Target::Media => 0,
            Target::Fill(index) => *index,
        };
        let Some((current, target)) = layer(id, index, &self.shapes, &self.boards) else {
            return;
        };
        if !self.layer_editable(id)
            || matches!(crop.target, Target::Media) != matches!(target, Target::Media)
            || current.asset != crop.image.asset
            || current.placement == placement
        {
            return;
        }
        let change = if let Some(i) = self.shapes.iter().position(|s| s.id == id) {
            let shape = &mut self.shapes[i];
            let before = Box::new(shape.clone());
            match target {
                Target::Media => shape.media_placement = placement,
                Target::Fill(0) => shape.image_fill.placement = placement,
                Target::Fill(n) => shape.fill_layers[n - 1].image_fill.placement = placement,
                Target::Action { .. } => unreachable!(),
            }
            Change::Shape {
                id,
                index: i,
                value: Some(before),
            }
        } else {
            let Some(i) = self.boards.iter().position(|b| b.id == id) else {
                return;
            };
            let board = &mut self.boards[i];
            let before = board.clone();
            if index == 0 {
                board.image_fill.placement = placement;
            } else {
                board.fill_layers[index - 1].image_fill.placement = placement;
            }
            Change::Board {
                id,
                index: i,
                value: Some(before),
            }
        };
        self.history.borrow_mut().record(vec![change], None);
    }
}
