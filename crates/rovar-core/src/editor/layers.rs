use super::*;
impl<A, T> Editor<A, T> {
    // Edits may move vector entries before the next render refreshes the index.
    // Validate cached positions against the live ID and search on a cache miss.
    pub fn board_by_id(&self, id: usize) -> Option<&Artboard<A>> {
        self.scene_index
            .borrow()
            .current()
            .and_then(|index| index.boards.get(&id))
            .and_then(|i| self.boards.get(*i))
            .filter(|b| b.id == id)
            .or_else(|| self.boards.iter().find(|b| b.id == id))
    }

    pub fn object_info(&self, id: usize) -> Option<(Option<usize>, Rect, LayerState)> {
        let cache = self.scene_index.borrow();
        let cached = cache.current().and_then(|index| {
            index
                .boards
                .get(&id)
                .and_then(|i| self.boards.get(*i))
                .filter(|b| b.id == id)
                .map(|b| (None, b.rect, b.layer))
                .or_else(|| {
                    index
                        .shapes
                        .get(&id)
                        .and_then(|i| self.shapes.get(*i))
                        .filter(|s| s.id == id)
                        .map(|s| (s.board, s.rect, s.layer))
                })
                .or_else(|| {
                    index
                        .texts
                        .get(&id)
                        .and_then(|i| self.texts.get(*i))
                        .filter(|t| t.id == id)
                        .map(|t| (t.board, t.rect, t.layer))
                })
        });
        cached.or_else(|| {
            self.boards
                .iter()
                .find(|b| b.id == id)
                .map(|b| (None, b.rect, b.layer))
                .or_else(|| {
                    self.shapes
                        .iter()
                        .find(|s| s.id == id)
                        .map(|s| (s.board, s.rect, s.layer))
                })
                .or_else(|| {
                    self.texts
                        .iter()
                        .find(|t| t.id == id)
                        .map(|t| (t.board, t.rect, t.layer))
                })
        })
    }

    pub fn layer_info(&self, id: usize) -> Option<(LayerState, Option<usize>)> {
        let (own, board) = self
            .hierarchy
            .groups
            .get(&id)
            .map(|g| (g.layer, g.board))
            .or_else(|| self.object_info(id).map(|(board, _, layer)| (layer, board)))?;
        Some((own, self.hierarchy.parents.get(&id).copied().or(board)))
    }

    pub fn layer_state_mut(&mut self, id: usize) -> Option<&mut LayerState> {
        if let Some(group) = self.hierarchy.groups.get_mut(&id) {
            return Some(&mut group.layer);
        }
        if let Some(board) = self.boards.iter_mut().find(|b| b.id == id) {
            return Some(&mut board.layer);
        }
        if let Some(shape) = self.shapes.iter_mut().find(|s| s.id == id) {
            return Some(&mut shape.layer);
        }
        self.texts
            .iter_mut()
            .find(|t| t.id == id)
            .map(|t| &mut t.layer)
    }

    pub fn effective_layer(&self, mut own: LayerState, parent: Option<usize>) -> LayerState {
        let mut parent = parent;
        while let Some(id) = parent {
            let Some((state, next)) = self.layer_info(id) else {
                break;
            };
            own.hidden |= state.hidden;
            own.locked |= state.locked;
            parent = next;
        }
        own
    }

    pub fn layer_editable(&self, id: usize) -> bool {
        self.layer_info(id)
            .is_some_and(|(own, parent)| self.effective_layer(own, parent).editable())
    }
}

impl<A: Clone + PartialEq, T> Editor<A, T> {
    /// Resolve a marquee, layer-list or restored selection to editable roots.
    pub fn select_layers(&mut self, ids: BTreeSet<usize>) -> bool {
        let ids =
            crate::selection::roots(ids, |id| self.layer_editable(id), |id| self.ancestors(id));
        if ids == self.selection_ids() {
            return false;
        }
        self.replace_selection(ids);
        true
    }

    /// A direct click also exits vector editing when it reselects the same object.
    pub fn select_layer(&mut self, id: Option<usize>) -> bool {
        if id.is_some_and(|id| !self.layer_editable(id)) {
            return false;
        }
        self.replace_selection(id.into_iter().collect());
        true
    }

    fn replace_selection(&mut self, ids: BTreeSet<usize>) {
        if self.duplicate.as_ref().is_some_and(|d| d.ids != ids) {
            self.duplicate = None;
        }
        self.selected = None;
        self.selected_text = None;
        self.selected_shape = None;
        self.selected_node = None;
        self.vector_edit = None;
        self.vector_hover = None;
        self.multi_selection.clear();
        if ids.len() == 1
            && let Some(&id) = ids.first()
            && !self.hierarchy.groups.contains_key(&id)
        {
            if let Some(t) = self.texts.iter().find(|t| t.id == id) {
                self.selected_text = Some(id);
                self.selected = t.board;
            } else if let Some(s) = self.shapes.iter().find(|s| s.id == id) {
                self.selected_shape = Some(id);
                self.selected = s.board;
            } else {
                self.selected = Some(id);
            }
        } else {
            self.multi_selection = ids;
        }
    }
}
impl<A, T> Editor<A, T> {
    pub fn can_toggle_layer(&self, id: usize, visibility: bool) -> bool {
        let Some((_, parent)) = self.layer_info(id) else {
            return false;
        };
        let inherited = self.effective_layer(LayerState::default(), parent);
        if visibility {
            !inherited.hidden
        } else {
            !inherited.locked
        }
    }
    pub fn toggle_layer(&mut self, id: usize, visibility: bool) -> bool {
        let Some((layer, _)) = self.layer_info(id) else {
            return false;
        };
        self.set_layer_flags(
            &[id],
            visibility,
            if visibility {
                !layer.hidden
            } else {
                !layer.locked
            },
        )
    }

    pub fn set_layer_flags(&mut self, ids: &[usize], visibility: bool, value: bool) -> bool {
        if !ids.iter().all(|&id| self.can_toggle_layer(id, visibility)) {
            return false;
        }
        let mut changes = Vec::new();
        for &id in ids {
            let Some(layer) = self.layer_state_mut(id) else {
                continue;
            };
            let before = *layer;
            if visibility {
                layer.hidden = value;
            } else {
                layer.locked = value;
            }
            if before != *layer {
                changes.push(Change::Layer { id, value: before });
            }
        }
        if changes.is_empty() {
            return false;
        }
        self.history.borrow_mut().record(changes, None);
        true
    }
}
