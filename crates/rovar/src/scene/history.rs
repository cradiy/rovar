use crate::{
    scene::artboard::{Artboard, Rect},
    scene::property::{Property, TextProperty},
    scene::shape::{Shape, Stroke},
    scene::text::Snapshot,
};
use std::{cell::RefCell, ops::Range, rc::Rc};

pub(crate) type SharedHistory = Rc<RefCell<History>>;

#[derive(Clone)]
pub(crate) struct PageEdit {
    pub colors: crate::scene::color_styles::Palette,
    pub components: crate::scene::components::Definitions,
    pub component_sets: crate::scene::components::variants::Sets,
    pub pages: std::collections::BTreeMap<String, Option<SavedPage>>,
    pub order: Vec<String>,
    pub active: String,
}

#[derive(Clone)]
pub(crate) struct SavedPage {
    pub page: crate::document::Page,
    pub view: [f32; 3],
    pub selection: std::collections::BTreeSet<usize>,
    pub folded: std::collections::HashSet<usize>,
}
impl SavedPage {
    pub fn new(page: crate::document::Page) -> Self {
        Self {
            page,
            view: [0., 0., 1.],
            selection: Default::default(),
            folded: Default::default(),
        }
    }
}

#[derive(Clone)]
pub(crate) struct SavedText {
    pub uid: uuid::Uuid,
    pub id: usize,
    pub layer: crate::scene::layer::LayerState,
    pub board: Option<usize>,
    pub rect: Rect,
    pub text: Snapshot,
}

#[derive(Clone, Copy)]
pub(crate) struct PaintTarget {
    pub id: usize,
    pub layers: [usize; 2],
    pub stops: [usize; 2],
    pub stroke: bool,
}

/// Each change stores the state to restore. Replaying captures its inverse.
/// No entities are retained, so deleted objects do not retain UI subscriptions.
#[derive(Clone)]
pub(crate) enum Change {
    Strokes {
        values: std::collections::BTreeMap<usize, (Stroke, Vec<Stroke>)>,
        selection: std::collections::BTreeSet<usize>,
    },
    PaintTarget {
        before: PaintTarget,
        after: PaintTarget,
    },
    Pages {
        value: PageEdit,
    },
    NodeSelection {
        value: Option<(usize, usize)>,
    },
    Hierarchy {
        value: crate::scene::layer::Hierarchy,
        selection: std::collections::BTreeSet<usize>,
    },
    Layer {
        id: usize,
        value: crate::scene::layer::LayerState,
    },
    Board {
        id: usize,
        index: usize,
        value: Option<Artboard>,
    },
    TextBox {
        id: usize,
        index: usize,
        value: Option<SavedText>,
    },
    Text {
        id: usize,
        value: Snapshot,
    },
    Shape {
        id: usize,
        index: usize,
        value: Option<Box<Shape>>,
    },
    TextRect {
        id: usize,
        board: Option<usize>,
        value: Rect,
    },
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) enum Group {
    StrokeColor(Vec<usize>),
    PrototypeColor(usize, super::presentation::Trigger),
    Effect(Vec<usize>, usize, usize),
    ExportSuffix(Vec<usize>, usize),
    SelectionProperty(Vec<usize>, Property),
    Typing(usize),
    Style(usize, TextProperty, Range<usize>),
    Property {
        id: usize,
        property: Property,
        stop: usize,
        stroke: bool,
    },
    Color(usize, usize),
}

pub(crate) type History = rovar_core::history::History<Change, Group>;
