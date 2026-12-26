use super::Effect;
pub use super::supports_backdrop as supports_shape;
use crate::{editor::Editor, geometry::Rect, shape::ShapeKind};
pub fn radius(effects: &[Effect]) -> f32 {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::BackgroundBlur {
                enabled: true,
                radius,
            } => Some(radius * radius),
            _ => None,
        })
        .sum::<f32>()
        .sqrt()
}

#[derive(Clone, Copy)]
pub struct Region {
    pub rect: Rect,
    pub rotation: f32,
    pub corners: [f32; 4],
    pub ellipse: bool,
}

impl Region {
    pub fn bounds(self) -> Rect {
        crate::geometry::bounds(self.rect, self.rotation)
    }
}

/// Replaces preceding artwork inside a screen-space region, preserving alpha.
#[derive(Clone, Copy)]
pub struct Filter {
    pub region: Region,
    pub radius: f32,
    pub opacity: f32,
    pub clip: Option<Rect>,
}

impl<A: Clone + PartialEq, T> Editor<A, T> {
    pub(crate) fn background_blur_filter(
        &self,
        id: usize,
        viewport: Rect,
        scroll: &crate::presentation::scroll::State,
    ) -> Option<Filter> {
        let radius = radius(self.hierarchy.effects.get(&id)?);
        if radius == 0. {
            return None;
        }
        let mut rect = self.world_rect(id)?;
        let offset = scroll.offset(id);
        rect.x -= offset.x;
        rect.y -= offset.y;
        let (rotation, corners, ellipse, parent) =
            if let Some(board) = self.boards.iter().find(|b| b.id == id) {
                (board.layer.rotation, [0.; 4], false, None)
            } else {
                let shape = self
                    .shapes
                    .iter()
                    .find(|s| s.id == id && supports_shape(s))?;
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
            && !crate::geometry::intersects(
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
        let position = self.view.project(rect.origin());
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
                let origin = self.view.project(b.rect.origin());
                Rect {
                    x: origin.x,
                    y: origin.y,
                    width: b.rect.width * zoom,
                    height: b.rect.height * zoom,
                }
            });
        Some(Filter {
            region,
            radius: radius * zoom,
            opacity: self.layer_info(id).map_or(1., |(layer, _)| layer.opacity),
            clip,
        })
    }
}
