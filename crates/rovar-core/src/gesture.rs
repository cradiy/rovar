use crate::{
    geometry::{Point, Rect},
    panels,
    property::Property,
    selection::resize::Handle,
};
#[derive(Clone, Copy)]
pub enum GestureKind {
    Rotate {
        id: usize,
        original: f32,
    },
    LayerSort,
    PrototypeConnection,
    Marquee,
    SelectionMove,
    CornerRadius,
    ImageCrop {
        original: crate::image_fill::Placement,
    },
    SelectionResize {
        original: Rect,
        handle: Handle,
    },
    Spacing {
        axis: usize,
        original: f32,
    },
    MultiProperty {
        property: Property,
    },
    Draw,
    Panel {
        side: panels::Side,
        original: f32,
        displayed: f32,
        limit: f32,
    },
    Property {
        index: usize,
        original: f32,
    },
    LayoutProperty {
        index: usize,
        original: f32,
    },
    BatchStrokeWidth {
        original: f32,
    },
    EffectProperty {
        index: usize,
        field: usize,
        original: f32,
    },
    ColorStyleProperty {
        angle: bool,
        original: f32,
    },
    ColorStyleStop {
        original: f32,
        width: f32,
    },
    FillGradientStop {
        id: usize,
        original: f32,
        width: f32,
        inserted: bool,
    },
    PointGradient {
        index: usize,
        original: Point,
        rect: Rect,
        angle: f32,
        zoom: f32,
    },
    GradientMidpoint {
        style: bool,
        id: usize,
        original: f32,
        width: f32,
    },
    GradientSeam {
        style: bool,
        original: f32,
    },
    BezierPlace,
    BezierEdit {
        id: usize,
        index: usize,
        part: usize,
    },
    LineEnd {
        id: usize,
        end: usize,
    },
    Move {
        id: usize,
        original: Rect,
    },
    Resize {
        id: usize,
        original: Rect,
        handle: Handle,
    },
    Text {
        id: usize,
        original: Rect,
        handle: Option<Handle>,
    },
    Shape {
        id: usize,
        original: Rect,
        handle: Option<Handle>,
    },
    Pan {
        original: Point,
    },
}
#[derive(Clone, Copy)]
pub struct Gesture<Button> {
    pub kind: GestureKind,
    pub start: Point,
    pub button: Button,
}

impl GestureKind {
    pub fn target(self) -> Option<usize> {
        match self {
            GestureKind::Rotate { id, .. } => Some(id),
            GestureKind::Move { id, .. }
            | GestureKind::Resize { id, .. }
            | GestureKind::Text { id, .. }
            | GestureKind::Shape { id, .. }
            | GestureKind::LineEnd { id, .. }
            | GestureKind::BezierEdit { id, .. } => Some(id),
            _ => None,
        }
    }
}

impl<Button> Gesture<Button> {
    pub fn delta(&self, position: Point) -> Point {
        position - self.start
    }

    pub fn past_threshold(&self, position: Point) -> bool {
        let delta = self.delta(position);
        let distance = delta.x.abs() + delta.y.abs();
        match self.kind {
            GestureKind::LayerSort => distance >= 4.,
            GestureKind::Draw => distance >= 2.,
            GestureKind::LineEnd { .. } => distance >= 3.,
            GestureKind::BezierEdit { .. } => delta.x.hypot(delta.y) >= 3.,
            _ => true,
        }
    }
}
