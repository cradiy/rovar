use super::*;
use crate::{
    components::Definitions,
    document::Sets,
    geometry::{Point, point, union},
    history::{PageEdit, SavedPage, SavedText, TextHistory},
    layer::transfer::Copies,
    paint::{FillMode, LinearGradient, Palette, Rgba, styles},
    text::Snapshot,
};
use std::collections::BTreeMap;
use uuid::Uuid;

/// A selection and its dependencies, independent of the host's text bindings.
#[derive(Clone)]
pub struct LayerFragment<A> {
    source_page: Option<String>,
    colors: Palette,
    definitions: Definitions<A>,
    component_sets: Sets,
    hierarchy: Hierarchy<A>,
    boards: Vec<Artboard<A>>,
    shapes: Vec<Shape<A>>,
    texts: Vec<SavedText>,
    roots: BTreeSet<usize>,
    root_parents: BTreeMap<usize, usize>,
}

pub struct Paste {
    pub offset: Point,
    pub in_place: bool,
    pub same_document: bool,
    pub copy_name: Option<fn(String) -> String>,
}

/// The system clipboard carries only the marker and a readable summary.
pub struct LayerClipboard<A, S> {
    pub marker: String,
    source: S,
    fragment: LayerFragment<A>,
    pastes: usize,
}

impl<A: Clone, S: PartialEq> LayerClipboard<A, S> {
    pub fn new(source: S, fragment: LayerFragment<A>) -> Self {
        Self {
            marker: format!("rovar-objects:{}", Uuid::new_v4()),
            source,
            fragment,
            pastes: 0,
        }
    }

    pub fn root_count(&self) -> usize {
        self.fragment.roots.len()
    }

    pub fn paste(
        &mut self,
        target: &S,
        in_place: bool,
        copy_name: fn(String) -> String,
    ) -> (LayerFragment<A>, Paste) {
        let distance = if in_place {
            0.
        } else {
            self.pastes += 1;
            20. * self.pastes as f32
        };
        let paste = Paste {
            offset: point(distance, distance),
            in_place,
            same_document: &self.source == target,
            copy_name: Some(copy_name),
        };
        (self.fragment.clone(), paste)
    }
}

pub struct Duplicate {
    pub(super) ids: BTreeSet<usize>,
    source_origin: Point,
}

impl<A: Clone> LayerFragment<A> {
    pub(super) fn component(mut page: Page<A>, name: String) -> Self {
        let roots = page
            .boards
            .iter()
            .map(|b| (b.id, None))
            .chain(page.shapes.iter().map(|s| (s.id, s.board)))
            .chain(page.texts.iter().map(|t| (t.id, t.board)))
            .chain(page.hierarchy.groups.iter().map(|(id, g)| (*id, g.board)))
            .filter(|(id, board)| board.is_none() && !page.hierarchy.parents.contains_key(id))
            .map(|(id, _)| id)
            .collect::<BTreeSet<_>>();
        for id in &roots {
            page.hierarchy.names.insert(*id, name.clone());
        }
        Self {
            source_page: None,
            colors: Palette::new(),
            definitions: Definitions::new(),
            component_sets: Sets::new(),
            root_parents: BTreeMap::new(),
            boards: page.boards,
            shapes: page.shapes,
            hierarchy: page.hierarchy,
            roots,
            texts: page
                .texts
                .into_iter()
                .map(|text| SavedText {
                    uid: text.uid,
                    id: text.id,
                    layer: text.layer,
                    board: text.board,
                    rect: text.rect,
                    text: Snapshot::from_document(text),
                })
                .collect(),
        }
    }

    /// Imported definitions and styles participate in the same undo as their instances.
    pub fn checkpoint(
        &self,
        pages: &Pages<A>,
        live: impl FnOnce() -> SavedPage<A>,
    ) -> Option<PageEdit<A>> {
        (self
            .colors
            .iter()
            .any(|(id, color)| pages.colors.get(id) != Some(color))
            || self
                .definitions
                .keys()
                .any(|id| !pages.components.contains_key(id))
            || self
                .component_sets
                .keys()
                .any(|id| !pages.component_sets.contains_key(id)))
        .then(|| pages.checkpoint(std::slice::from_ref(&pages.active), live))
    }

    fn visit_colors(
        &mut self,
        mut f: impl FnMut(&mut Option<String>, &mut Rgba, &mut FillMode, &mut LinearGradient),
    ) {
        styles::visit_layers(&mut self.boards, &mut self.shapes, &mut f);
        for text in &mut self.texts {
            text.text.visit_color_styles(&mut f);
        }
        for definition in self.definitions.values_mut() {
            styles::visit(&mut definition.page, &mut f);
        }
        for binding in self.hierarchy.components.values_mut() {
            if let Ok(mut page) = serde_json::from_value::<Page<A>>(binding.baseline.clone()) {
                styles::visit(&mut page, &mut f);
                binding.baseline = serde_json::to_value(page).expect("component baseline");
            }
        }
    }

    fn import_colors(&mut self, colors: &mut Palette, same_document: bool) {
        // Templates are already bound to the current document's palette.
        if self.source_page.is_none() {
            return;
        }
        let mut used = BTreeSet::new();
        self.visit_colors(|reference, _, _, _| {
            if let Some(id) = reference {
                used.insert(id.clone());
            }
        });
        let mut mapped = BTreeMap::new();
        for id in used {
            let Some(color) = self.colors.get(&id) else {
                continue;
            };
            let target = if !same_document && colors.get(&id).is_some_and(|c| c != color) {
                Uuid::new_v4().to_string()
            } else {
                id.clone()
            };
            colors
                .entry(target.clone())
                .or_insert_with(|| color.clone());
            mapped.insert(id, target);
        }
        self.visit_colors(|reference, color, mode, gradient| {
            if let Some(id) = reference.take() {
                *reference = mapped.get(&id).cloned();
                if let Some(style) = reference.as_ref().and_then(|id| colors.get(id)) {
                    style.apply(color, mode, gradient);
                }
            }
        });
    }
}

impl<A: Clone + PartialEq, T> Editor<A, T> {
    /// Repeating Duplicate reproduces the translation applied to the last copy.
    pub fn duplicate_placement(&self, copy_name: fn(String) -> String) -> Option<(Point, Paste)> {
        let ids = self.selection_ids();
        if ids.iter().any(|&id| !self.layer_editable(id)) {
            return None;
        }
        let bounds = ids
            .iter()
            .filter_map(|&id| self.world_bounds(id))
            .reduce(union)?;
        let origin = point(bounds.x, bounds.y);
        let offset = self
            .duplicate
            .as_ref()
            .filter(|d| d.ids == ids)
            .map_or(point(20., 20.), |d| origin - d.source_origin);
        Some((
            origin,
            Paste {
                offset,
                in_place: false,
                same_document: true,
                copy_name: Some(copy_name),
            },
        ))
    }

    pub fn remember_duplicate(&mut self, source_origin: Point) {
        self.duplicate = Some(Duplicate {
            ids: self.selection_ids(),
            source_origin,
        });
    }

    pub fn selection_fragment(&self, snapshot: impl Fn(&T) -> Snapshot) -> LayerFragment<A> {
        let roots = self.selection_ids();
        let ids = self.descendants(&roots);
        let boards: Vec<_> = self
            .boards
            .iter()
            .filter(|b| ids.contains(&b.id))
            .cloned()
            .collect();
        let copied: BTreeSet<_> = boards.iter().map(|b| b.id).collect();
        let included = |id, parent: Option<usize>| {
            ids.contains(&id) || parent.is_some_and(|p| copied.contains(&p))
        };
        let detach = |id, board: &mut Option<usize>, rect: &mut Rect| {
            if board.is_some_and(|p| !copied.contains(&p)) {
                *rect = self.world_rect(id).expect("selected layer");
                *board = None;
            }
        };
        let shapes = self
            .shapes
            .iter()
            .filter(|s| included(s.id, s.board))
            .cloned()
            .map(|mut s| {
                detach(s.id, &mut s.board, &mut s.rect);
                s
            })
            .collect();
        let texts = self
            .texts
            .iter()
            .filter(|t| included(t.id, t.board))
            .map(|t| {
                let mut saved = t.saved(snapshot(&t.editor));
                detach(t.id, &mut saved.board, &mut saved.rect);
                saved
            })
            .collect();
        let hierarchy = self.hierarchy.fragment(&ids, &self.boards);
        let root_parents = roots
            .iter()
            .filter_map(|&id| Some((id, self.layer_parent(id)?)))
            .collect();
        let mut definitions: BTreeSet<_> = hierarchy
            .components
            .values()
            .map(|b| b.component.clone())
            .collect();
        let component_sets: Sets = self
            .pages
            .component_sets
            .iter()
            .filter(|(_, set)| set.variants.keys().any(|id| definitions.contains(id)))
            .map(|(id, set)| (id.clone(), set.clone()))
            .collect();
        for set in component_sets.values() {
            definitions.extend(set.variants.keys().cloned());
        }
        LayerFragment {
            source_page: Some(self.pages.active.clone()),
            colors: self.pages.colors.clone(),
            definitions: self
                .pages
                .components
                .iter()
                .filter(|(id, _)| definitions.contains(*id))
                .map(|(id, definition)| (id.clone(), definition.clone()))
                .collect(),
            component_sets,
            root_parents,
            hierarchy,
            boards,
            shapes,
            texts,
            roots,
        }
    }

    pub fn insert_fragment(
        &mut self,
        mut fragment: LayerFragment<A>,
        paste: Paste,
        checkpoint: Option<PageEdit<A>>,
        text: &mut impl TextHistory<T>,
    ) -> Option<BTreeSet<usize>> {
        let before = self.snapshot_hierarchy();
        let ids = fragment
            .boards
            .iter()
            .map(|b| b.id)
            .chain(fragment.shapes.iter().map(|s| s.id))
            .chain(fragment.texts.iter().map(|t| t.id))
            .chain(fragment.hierarchy.groups.keys().copied())
            .collect();
        let existing = self.layer_ids();
        let same_page =
            paste.same_document && fragment.source_page.as_ref() == Some(&self.pages.active);
        let mut copies = Copies::new(ids, &mut self.next_id, paste.offset, existing, same_page)?;
        fragment.import_colors(&mut self.pages.colors, paste.same_document);
        for (id, definition) in fragment.definitions {
            self.pages.components.entry(id).or_insert(definition);
        }
        for (id, set) in fragment.component_sets {
            self.pages.component_sets.entry(id).or_insert(set);
        }
        let mut changes = Vec::new();
        for mut board in fragment.boards {
            board.uid = Uuid::new_v4();
            board.id = copies.nodes[&board.id];
            if let Some(rename) = paste.copy_name {
                board.name = rename(board.name);
            }
            board.rect.x += paste.offset.x;
            board.rect.y += paste.offset.y;
            changes.push(Change::Board {
                id: board.id,
                index: self.boards.len(),
                value: None,
            });
            self.boards.push(board);
        }
        for mut shape in fragment.shapes {
            shape.uid = Uuid::new_v4();
            shape.id = copies.nodes[&shape.id];
            if let Some(rename) = paste.copy_name {
                shape.name = rename(shape.name);
            }
            copies.place(&mut shape.board, &mut shape.rect, |rect| {
                self.parent_for_rect(None, rect)
            });
            changes.push(Change::Shape {
                id: shape.id,
                index: self.shapes.len(),
                value: None,
            });
            self.shapes.push(shape);
        }
        for mut saved in fragment.texts {
            let id = copies.nodes[&saved.id];
            copies.place(&mut saved.board, &mut saved.rect, |rect| {
                self.parent_for_rect(None, rect)
            });
            changes.push(Change::TextBox {
                id,
                index: self.texts.len(),
                value: None,
            });
            self.texts.push(TextBox {
                uid: Uuid::new_v4(),
                id,
                board: saved.board,
                layer: saved.layer,
                rect: saved.rect,
                editor: text.bind(id, saved.text),
            });
        }
        copies.insert(
            &mut self.hierarchy,
            fragment.hierarchy,
            &mut self.next_id,
            paste.copy_name.is_some(),
        );
        let mut selection = BTreeSet::new();
        for old in fragment.roots {
            let parent = fragment
                .root_parents
                .get(&old)
                .copied()
                .filter(|_| same_page);
            let id = copies.nodes[&old];
            if paste.in_place && parent.is_none_or(|p| self.layer_editable(p)) {
                self.restore_copy_parent(id, parent);
            } else if self.hierarchy.groups.contains_key(&id) {
                self.reparent_group(id);
            }
            self.avoid_component_nesting(id);
            self.refresh_constraints(id);
            selection.insert(id);
        }
        if let Change::Hierarchy { ref value, .. } = before
            && *value != self.hierarchy
        {
            changes.insert(0, before);
        }
        if changes.is_empty() {
            return None;
        }
        if let Some(before) = checkpoint {
            self.record_page_edit(before);
        } else {
            self.history.borrow_mut().record(changes, None);
        }
        Some(selection)
    }
}
