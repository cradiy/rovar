//! Property editing shared by the desktop inspectors.
use super::*;
use crate::{
    blend::Mode,
    geometry::set_dimension,
    paint::{FillMode, Rgba},
    property::{Property, Property::*, TextProperty},
    text::StyleChange,
};

#[derive(Clone, Copy, PartialEq)]
pub struct BatchFill {
    pub color: Rgba,
    pub mixed_color: bool,
    pub mixed_opacity: bool,
}

#[derive(Clone, Copy)]
pub enum FillEdit {
    Color(Rgba),
    Opacity(f32),
}

impl<A: Clone + PartialEq, T> Editor<A, T> {
    /// Geometry uses canvas coordinates. Appearance belongs to the selected
    /// layers themselves, even when a group expands to several paint targets.
    pub fn multi_property_ids(&self, property: Property) -> BTreeSet<usize> {
        let mut ids = if property == LayerOpacity {
            self.selection_ids()
        } else if let Some(id) = self.selected_boolean() {
            if property.is_geometry() {
                BTreeSet::from([id])
            } else {
                self.boolean_geometry(id)
                    .map(|g| g.source)
                    .into_iter()
                    .collect()
            }
        } else {
            self.operation_ids()
        };
        ids.retain(|&id| self.layer_editable(id));
        ids
    }

    pub fn selection_blend(&self) -> Option<Mode> {
        let mut modes = self
            .selection_ids()
            .into_iter()
            .filter_map(|id| self.layer_info(id).map(|(l, _)| l.blend));
        modes.next().filter(|first| modes.all(|m| m == *first))
    }

    pub fn set_selection_blend(&mut self, mode: Mode) {
        let mut changes = Vec::new();
        let selection = self.selection_ids();
        for &id in &selection {
            if self.layer_editable(id)
                && let Some(layer) = self.layer_state_mut(id)
                && layer.blend != mode
            {
                changes.push(Change::Layer { id, value: *layer });
                layer.blend = mode;
            }
        }
        if !changes.is_empty() {
            if selection.len() != changes.len() {
                changes.push(Change::Selection(selection));
            }
            self.history.borrow_mut().record(changes, None);
        }
    }

    pub fn batch_fill<'a>(
        &'a self,
        id: usize,
        read: impl FnOnce(&'a T) -> &'a TextBuffer,
    ) -> Option<BatchFill> {
        let color = if let Some(i) = self.shape_index(id) {
            let s = &self.shapes[i];
            let stroke = !s.can_fill();
            if s.kind.is_asset() || s.paint_mode(stroke) != FillMode::Solid {
                return None;
            }
            if stroke {
                s.stroke
                    .enabled
                    .then(|| s.stroke.color.opacity(s.stroke.opacity))?
            } else {
                s.fill_enabled.then(|| s.color.opacity(s.fill_opacity))?
            }
        } else if let Some(i) = self.text_index(id) {
            let t = read(&self.texts[i].editor);
            let style = t.effective_style();
            return (style.fill_mode == FillMode::Solid && !t.mixed(TextProperty::FillMode)).then(
                || BatchFill {
                    color: style.color,
                    mixed_color: t.mixed(TextProperty::Color),
                    mixed_opacity: t.mixed(TextProperty::Opacity),
                },
            );
        } else {
            let b = self.board_by_id(id)?;
            (b.fill_enabled && b.fill_mode == FillMode::Solid)
                .then(|| b.color.opacity(b.fill_opacity))?
        };
        Some(BatchFill {
            color,
            mixed_color: false,
            mixed_opacity: false,
        })
    }

    pub fn batch_geometry(&self, id: usize, property: Property) -> Option<f32> {
        let rect = if boolean::is_boolean(&self.hierarchy, id) {
            self.boolean_property_bounds(id)?
        } else {
            self.world_rect(id)?
        };
        Some(match property {
            X => rect.x,
            Y => rect.y,
            Width => rect.width,
            Height => rect.height,
            _ => return None,
        })
    }

    pub fn before_batch_property(
        &self,
        property: Property,
        snapshot: impl Fn(&T) -> crate::text::Snapshot,
    ) -> Vec<Change<A>> {
        if property.is_geometry() {
            return self.before_geometry();
        }
        // Paint changes never move siblings or alter layout. Keep only the
        // edited objects, with rich text runs rather than their bounding boxes.
        self.multi_property_ids(property)
            .into_iter()
            .filter_map(|id| {
                if property == LayerOpacity {
                    Some(Change::Layer {
                        id,
                        value: self.layer_info(id)?.0,
                    })
                } else if let Some(index) = self.shape_index(id) {
                    Some(Change::Shape {
                        id,
                        index,
                        value: Some(Box::new(self.shapes[index].clone())),
                    })
                } else if let Some(i) = self.text_index(id) {
                    Some(Change::Text {
                        id,
                        value: snapshot(&self.texts[i].editor),
                    })
                } else {
                    let index = self.boards.iter().position(|b| b.id == id)?;
                    Some(Change::Board {
                        id,
                        index,
                        value: Some(self.boards[index].clone()),
                    })
                }
            })
            .chain(
                (!self.multi_selection.is_empty()).then(|| Change::Selection(self.selection_ids())),
            )
            .collect()
    }

    pub fn set_batch_geometry(&mut self, id: usize, property: Property, value: f32) {
        if self.selected_boolean() == Some(id) {
            self.set_boolean_numeric(id, property, value);
            return;
        }
        let Some((parent, old)) = self.object_rect(id) else {
            return;
        };
        let mut rect = old;
        let origin = self.board_origin(parent);
        match property {
            X => rect.x = value - origin.x,
            Y => rect.y = value - origin.y,
            Width | Height => {
                set_dimension(
                    &mut rect,
                    property,
                    value,
                    self.layer_info(id).is_some_and(|(s, _)| s.aspect_locked),
                );
            }
            _ => return,
        }
        if rect != old {
            self.set_object_rect(id, parent, rect);
            self.fix_layout_size(id, old, rect);
        }
    }

    pub fn set_batch_fill(
        &mut self,
        id: usize,
        change: FillEdit,
        style: impl FnOnce(&mut T, StyleChange),
    ) {
        let (target, opacity, link) = if let Some(i) = self.shape_index(id) {
            let s = &mut self.shapes[i];
            if s.can_fill() {
                (&mut s.color, &mut s.fill_opacity, &mut s.color_style)
            } else {
                (
                    &mut s.stroke.color,
                    &mut s.stroke.opacity,
                    &mut s.stroke.color_style,
                )
            }
        } else if let Some(i) = self.text_index(id) {
            style(
                &mut self.texts[i].editor,
                match change {
                    FillEdit::Color(c) => StyleChange::Color(c),
                    FillEdit::Opacity(a) => StyleChange::Opacity(a),
                },
            );
            return;
        } else if let Some(b) = self.boards.iter_mut().find(|b| b.id == id) {
            (&mut b.color, &mut b.fill_opacity, &mut b.color_style)
        } else {
            return;
        };
        match change {
            FillEdit::Color(c) => {
                let color = Rgba { a: target.a, ..c };
                if *target != color {
                    *target = color;
                    *link = None;
                }
            }
            FillEdit::Opacity(a) => {
                if target.a * *opacity != a {
                    *opacity = a;
                    if target.a != 1. {
                        target.a = 1.;
                        *link = None;
                    }
                }
            }
        }
    }
}
