use super::*;
use crate::scene_index::{Index, Kind};
use std::{cell::Cell, collections::HashSet, rc::Weak};

#[derive(Default)]
pub struct LayerTree {
    pub folded: HashSet<usize>,
    rows: RefCell<Option<RowsCache>>,
    selection: Option<(usize, BTreeSet<usize>)>,
    reveal: Cell<Option<usize>>,
}

struct RowsCache {
    index: Weak<Index>,
    folded: HashSet<usize>,
    rows: Rc<Vec<LayerRow>>,
}

#[derive(Clone, Copy)]
pub struct LayerRow {
    pub id: usize,
    pub index: usize,
    pub kind: Kind,
    pub depth: usize,
    pub has_children: bool,
}

impl LayerTree {
    pub fn take_reveal_position(&self, rows: &[LayerRow]) -> Option<usize> {
        let id = self.reveal.take()?;
        rows.iter().position(|row| row.id == id)
    }
}

impl<A: Clone + PartialEq, T> Editor<A, T> {
    pub fn reveal_layer(&mut self, id: usize) {
        for parent in self.ancestors(id) {
            self.layer_tree.folded.remove(&parent);
        }
        self.layer_tree.reveal.set(Some(id));
    }

    pub fn reveal_selected_layer(&mut self) {
        let selection = (self.pages.generation, self.selection_ids());
        if self.layer_tree.selection.as_ref() == Some(&selection) {
            return;
        }
        self.layer_tree.reveal.set(None);
        for &id in selection.1.iter().rev() {
            self.reveal_layer(id);
        }
        self.layer_tree.selection = Some(selection);
    }

    /// List siblings from the top of the paint stack down, including hidden layers.
    pub fn layer_rows(&self, index: &Rc<Index>) -> Rc<Vec<LayerRow>> {
        let tree = &self.layer_tree;
        if let Some(cached) = tree.rows.borrow().as_ref()
            && cached.index.as_ptr() == Rc::as_ptr(index)
            && cached.folded == tree.folded
        {
            return cached.rows.clone();
        }
        let mut children = self.hierarchy_children();
        let mut stack: Vec<_> = children
            .remove(&None)
            .unwrap_or_default()
            .into_iter()
            .map(|id| (id, 0))
            .collect();
        let mut rows = Vec::new();
        while let Some((id, depth)) = stack.pop() {
            let (kind, index) = if let Some(&i) = index.boards.get(&id) {
                (Kind::Board, i)
            } else if let Some(&i) = index.shapes.get(&id) {
                (Kind::Shape, i)
            } else if let Some(&i) = index.texts.get(&id) {
                (Kind::Text, i)
            } else {
                (Kind::Group, 0)
            };
            let descendants = children.remove(&Some(id));
            rows.push(LayerRow {
                id,
                kind,
                index,
                depth,
                has_children: descendants.is_some(),
            });
            if let Some(ids) = descendants
                && !tree.folded.contains(&id)
            {
                stack.extend(ids.into_iter().map(|id| (id, depth + 1)));
            }
        }
        let rows = Rc::new(rows);
        *tree.rows.borrow_mut() = Some(RowsCache {
            index: Rc::downgrade(index),
            folded: tree.folded.clone(),
            rows: rows.clone(),
        });
        rows
    }

    pub fn identities(&self) -> impl Iterator<Item = (usize, uuid::Uuid)> + '_ {
        self.boards
            .iter()
            .map(|n| (n.id, n.uid))
            .chain(self.shapes.iter().map(|n| (n.id, n.uid)))
            .chain(self.texts.iter().map(|n| (n.id, n.uid)))
            .chain(self.hierarchy.groups.iter().map(|(id, n)| (*id, n.uid)))
    }

    pub fn selected_uids(&self) -> BTreeSet<uuid::Uuid> {
        self.identities()
            .filter_map(|(id, uid)| self.is_selected(id).then_some(uid))
            .collect()
    }

    pub fn layers_for_uids(&self, uids: &BTreeSet<uuid::Uuid>) -> BTreeSet<usize> {
        self.identities()
            .filter_map(|(id, uid)| uids.contains(&uid).then_some(id))
            .collect()
    }
}
