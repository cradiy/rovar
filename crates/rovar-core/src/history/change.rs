use crate::{
    components::Definitions,
    document::{Page, Sets},
    geometry::Rect,
    layer::{Hierarchy, LayerState},
    paint::{Palette, Stroke},
    property::{Property, TextProperty},
    shape::{Artboard, Shape},
    text::Snapshot,
};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    ops::Range,
};

#[derive(Clone)]
pub struct PageEdit<A> {
    pub colors: Palette,
    pub components: Definitions<A>,
    pub component_sets: Sets,
    pub pages: BTreeMap<String, Option<SavedPage<A>>>,
    pub order: Vec<String>,
    pub active: String,
}

#[derive(Clone)]
pub struct SavedPage<A> {
    pub page: Page<A>,
    pub view: [f32; 3],
    pub selection: BTreeSet<usize>,
    pub folded: HashSet<usize>,
}
impl<A> SavedPage<A> {
    pub fn new(page: Page<A>) -> Self {
        Self {
            page,
            view: [0., 0., 1.],
            selection: Default::default(),
            folded: Default::default(),
        }
    }
}

#[derive(Clone)]
pub struct SavedText {
    pub uid: uuid::Uuid,
    pub id: usize,
    pub layer: LayerState,
    pub board: Option<usize>,
    pub rect: Rect,
    pub text: Snapshot,
}

#[derive(Clone, Copy)]
pub struct PaintTarget {
    pub id: usize,
    pub layers: [usize; 2],
    pub stops: [usize; 2],
    pub stroke: bool,
}

/// Each change stores the state to restore. Replaying captures its inverse.
/// No entities are retained, so deleted objects do not retain UI subscriptions.
#[derive(Clone)]
pub enum Change<A> {
    /// Keep a composite selected when an edit affects its operands.
    Selection(BTreeSet<usize>),
    Strokes {
        values: BTreeMap<usize, (Stroke, Vec<Stroke>)>,
        selection: BTreeSet<usize>,
    },
    PaintTarget {
        before: PaintTarget,
        after: PaintTarget,
    },
    Pages {
        value: PageEdit<A>,
    },
    NodeSelection {
        value: Option<(usize, usize)>,
    },
    Hierarchy {
        value: Hierarchy<A>,
        selection: BTreeSet<usize>,
    },
    Layer {
        id: usize,
        value: LayerState,
    },
    Board {
        id: usize,
        index: usize,
        value: Option<Artboard<A>>,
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
        value: Option<Box<Shape<A>>>,
    },
    TextRect {
        id: usize,
        board: Option<usize>,
        value: Rect,
    },
}

#[derive(Clone, PartialEq, Eq)]
pub enum Group {
    StrokeColor(Vec<usize>),
    PrototypeColor(usize, crate::presentation::Trigger),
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

impl<A> PageEdit<A> {
    /// Exchange only the affected pages. The caller parks the live page first.
    pub(crate) fn swap(
        &mut self,
        entries: &mut Vec<SavedPage<A>>,
        colors: &mut Palette,
        components: &mut Definitions<A>,
        sets: &mut Sets,
    ) {
        std::mem::swap(colors, &mut self.colors);
        std::mem::swap(components, &mut self.components);
        std::mem::swap(sets, &mut self.component_sets);
        let order = entries.iter().map(|state| state.page.id.clone()).collect();
        let mut incoming: Vec<_> = self.pages.values_mut().filter_map(Option::take).collect();
        let outgoing: Vec<_> = entries
            .extract_if(.., |state| self.pages.contains_key(&state.page.id))
            .collect();
        for state in outgoing {
            let slot = self.pages.get_mut(&state.page.id).unwrap();
            *slot = Some(state);
        }
        entries.append(&mut incoming);
        let ranks: HashMap<_, _> = self
            .order
            .iter()
            .enumerate()
            .map(|(i, id)| (id, i))
            .collect();
        entries.sort_by_key(|state| ranks.get(&state.page.id).copied());
        self.order = order;
    }
}
