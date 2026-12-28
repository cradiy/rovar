use crate::{
    document::{Asset, Canvas},
    layers,
};
use rovar_core::{
    geometry::{normalize, set_dimension},
    history::Change,
    layer::LayerState,
    paint::{FillMode, layers as paints},
    property::{Property, Property::*, apply_board_field, apply_shape_field},
    shape::{Artboard, Shape},
    text::{StyleChange, TextBuffer},
};

pub fn selected(e: &Canvas) -> Option<usize> {
    e.single_selection()
}

pub fn layer(e: &mut Canvas, id: usize, f: impl FnOnce(&mut LayerState)) {
    if let Some(l) = e.layer_state_mut(id) {
        let value = *l;
        f(l);
        if *l != value {
            e.history
                .borrow_mut()
                .record(vec![Change::Layer { id, value }], None);
        }
    }
}

pub fn style(e: &mut Canvas, change: StyleChange) {
    if let Some(id) = e.selected_text
        && let Some(t) = e.texts.iter_mut().find(|t| t.id == id)
    {
        e.history
            .borrow_mut()
            .style_text(id, &mut t.editor, &change);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Source {
    Layer,
    Action(super::ActionField),
    Effect,
    Batch,
    BatchStroke,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Field {
    pub property: Property,
    pub stroke: bool,
    pub index: usize,
    pub stop: Option<usize>,
    pub source: Source,
}

impl From<Property> for Field {
    fn from(property: Property) -> Self {
        Self {
            property,
            stroke: false,
            index: 0,
            stop: None,
            source: Source::Layer,
        }
    }
}

impl Field {
    pub(super) fn batch(property: Property) -> Self {
        Self {
            source: Source::Batch,
            ..property.into()
        }
    }

    pub fn action(self) -> Option<super::ActionField> {
        match self.source {
            Source::Action(action) => Some(action),
            _ => None,
        }
    }

    pub(super) fn solid_only(self) -> bool {
        self.background()
            || matches!(
                self.source,
                Source::Effect | Source::BatchStroke | Source::Batch
            )
    }

    pub(super) fn input_target(self, e: &Canvas) -> Option<usize> {
        if matches!(
            self.source,
            Source::Effect | Source::BatchStroke | Source::Batch
        ) {
            e.multi_selection.first().copied().or_else(|| selected(e))
        } else {
            selected(e)
        }
    }

    pub fn with(self, property: Property) -> Self {
        Self { property, ..self }
    }
    fn slots(self) -> (usize, usize) {
        if self.stroke {
            (0, self.index)
        } else {
            (self.index, 0)
        }
    }
    pub fn paint_count(e: &Canvas, stroke: bool) -> usize {
        if let Some(s) = e.selected_paint_shape() {
            if stroke {
                s.stroke_layers.len() + usize::from(s.stroke.enabled)
            } else {
                s.fill_layers.len() + usize::from(s.fill_enabled)
            }
        } else if stroke {
            0
        } else if e.selected_text.is_some() {
            1
        } else if let Some(b) = e.selected_board() {
            b.fill_layers.len() + usize::from(b.fill_enabled)
        } else {
            0
        }
    }

    pub fn number(self, e: &Canvas) -> Option<f32> {
        if self.source == Source::Batch {
            return super::batch::representative(e, self.property);
        }
        if self.source == Source::BatchStroke && self.property == StrokeWidth {
            return Some(super::effects::stroke(e)?.width);
        }
        if self.property == Opacity {
            return self.paint(e)?.number(self);
        }
        let id = selected(e)?;
        let shape = e.selected_shape();
        let text = || e.selected_text().map(|t| t.editor.effective_style());
        let rect = || {
            if e.selected_boolean() == Some(id) {
                e.boolean_property_bounds(id)
            } else {
                e.object_rect(id).map(|(_, r)| r)
            }
        };
        Some(match self.property {
            X => rect()?.x,
            Y => rect()?.y,
            Width => rect()?.width,
            Height => rect()?.height,
            Rotation => e.object_rotation(id),
            LayerOpacity => e.layer_info(id)?.0.opacity * 100.,
            Radius => shape?.radius,
            Corner(c) => shape?.corners.unwrap_or([shape?.radius; 4])[c.index()],
            Vertices => shape?.vertices as f32,
            InnerRadius => shape?.inner_radius * 100.,
            StartX | StartY | EndX | EndY => {
                let line = shape.filter(|s| s.kind.is_line() && s.points.0.len() >= 2)?;
                let p = line.display_path_point(usize::from(matches!(self.property, EndX | EndY)));
                if matches!(self.property, StartX | EndX) {
                    p.x
                } else {
                    p.y
                }
            }
            StrokeWidth => self.stroke_layer(e.selected_paint_shape()?)?.width,
            TextBackgroundOpacity
            | GradientAngle
            | GradientSeam
            | GradientPosition
            | PointX
            | PointY
            | PointRadius => self.paint(e)?.number(self)?,
            FontSize => text()?.size,
            FontWeight => text()?.weight,
            LineHeight => text()?.line_height,
            LetterSpacing => text()?.spacing,
            _ => return None,
        })
    }
    pub fn display(self, e: &Canvas) -> String {
        if self.mixed_text(e) {
            return String::new();
        }
        match self.property {
            Name => selected(e)
                .map(|id| layers::label(e, id))
                .unwrap_or_default(),
            Color | TextBackgroundColor => {
                self.paint(e).map(|p| p.hex(self.stop)).unwrap_or_default()
            }
            _ => self.number(e).map(|v| v.to_string()).unwrap_or_default(),
        }
    }

    pub fn edit(
        self,
        e: &mut Canvas,
        shape: impl FnOnce(&mut Shape<Asset>),
        board: impl FnOnce(&mut Artboard<Asset>),
    ) {
        if let Some(action) = self.action() {
            action.edit(e, |paint| {
                let mut target = paint.board();
                board(&mut target);
                *paint = *rovar_core::presentation::paint::Paint::from_board(&target);
            });
            return;
        }
        if e.selected_text.is_some() {
            return;
        }
        if let Some(source) = e.selected_paint_shape() {
            let (f, s) = self.slots();
            e.edit_shape_at(source.id, |item| {
                if f <= item.fill_layers.len() && s <= item.stroke_layers.len() {
                    paints::edit_shape(item, f, s, shape);
                }
            });
        } else if !self.stroke {
            e.edit_board(None, |b| {
                if self.index <= b.fill_layers.len() {
                    paints::edit_board(b, self.index, board);
                }
            });
        }
    }

    pub fn set_string(self, e: &mut Canvas, value: &str) {
        if self.property == Name {
            if let Some(id) = selected(e)
                && value != layers::label(e, id)
            {
                e.rename_layer(id, value);
            }
        } else if self.action().is_some() || e.selected_text.is_none() {
            self.edit(
                e,
                |s| {
                    apply_shape_field(s, self.stroke, self.stop.unwrap_or(0), self.property, value);
                },
                |b| {
                    apply_board_field(b, self.stop.unwrap_or(0), self.property, value);
                },
            );
        }
    }

    pub fn set_number(self, e: &mut Canvas, value: f32) {
        let property = self.property;
        if !property.accepts_number(value) {
            return;
        }
        match self.source {
            Source::Batch => {
                super::batch::set_number(e, property, value);
                return;
            }
            Source::Effect => {
                if property == Opacity {
                    super::effects::edit(e, self.index, |effect| effect.set_number(5, value));
                }
                return;
            }
            Source::BatchStroke => {
                super::effects::edit_stroke(e, |stroke| match property {
                    StrokeWidth => stroke.width = value,
                    Opacity => {
                        stroke.color.a = value / 100.;
                        stroke.opacity = 1.;
                        stroke.color_style = None;
                    }
                    _ => {}
                });
                return;
            }
            _ => {}
        }
        let Some(id) = selected(e) else { return };
        match property {
            _ if property.is_geometry()
                && e.hierarchy.groups.contains_key(&id)
                && e.hierarchy.layouts.contains_key(&id) =>
            {
                let Some((parent, old)) = e.object_rect(id) else {
                    return;
                };
                let mut rect = old;
                match property {
                    X => rect.x = value,
                    Y => rect.y = value,
                    _ => {
                        set_dimension(
                            &mut rect,
                            property,
                            value,
                            e.hierarchy.groups[&id].layer.aspect_locked,
                        );
                    }
                }
                if rect != old {
                    let before = e.before_geometry();
                    e.set_object_rect(id, parent, rect);
                    e.fix_layout_size(id, old, rect);
                    e.history.borrow_mut().record(before, None);
                }
            }
            _ if property.is_geometry() && e.selected_boolean() == Some(id) => {
                let before = e.before_geometry();
                if e.set_boolean_numeric(id, property, value) {
                    e.history.borrow_mut().record(before, None);
                }
            }
            Rotation => layer(e, id, |l| l.rotation = normalize(value)),
            LayerOpacity => layer(e, id, |l| l.opacity = value / 100.),
            _ if self.source == Source::Layer && e.selected_text.is_some() => {
                self.text_number(e, id, value)
            }
            GradientAngle | GradientPosition | GradientSeam => self.gradient(e, |g| {
                g.set_number(self.stop.unwrap_or_default(), property, value);
            }),
            Opacity if self.stop.is_some() => self.stop_alpha(e, value / 100.),
            Opacity => self.edit(
                e,
                |s| {
                    let a = value / 100.;
                    if self.stroke {
                        s.stroke.opacity = a;
                        if s.stroke.fill_mode == FillMode::Solid {
                            s.stroke.color.a = 1.;
                        }
                    } else {
                        s.fill_opacity = a;
                        match s.fill_mode {
                            FillMode::Solid => s.color.a = 1.,
                            FillMode::Image => s.image_fill.opacity = 1.,
                            _ => {}
                        }
                    }
                },
                |b| {
                    if self.action().is_some() {
                        match b.fill_mode {
                            FillMode::Solid => b.color.a = value / 100.,
                            FillMode::Image => b.image_fill.opacity = value / 100.,
                            _ => {}
                        }
                        return;
                    }
                    b.fill_opacity = value / 100.;
                    match b.fill_mode {
                        FillMode::Solid => b.color.a = 1.,
                        FillMode::Image => b.image_fill.opacity = 1.,
                        _ => {}
                    }
                },
            ),
            _ => self.set_string(e, &value.to_string()),
        }
    }

    fn text_number(self, e: &mut Canvas, id: usize, value: f32) {
        if self.property.is_geometry() {
            let Some(t) = e.selected_text_mut() else {
                return;
            };
            let old = t.rect;
            let board = t.board;
            match self.property {
                X => t.rect.x = value,
                Y => t.rect.y = value,
                _ => {
                    set_dimension(&mut t.rect, self.property, value, t.layer.aspect_locked);
                }
            }
            let rect = t.rect;
            if rect != old {
                let mut changes = vec![Change::TextRect {
                    id,
                    board,
                    value: old,
                }];
                changes.extend(e.fix_layout_size(id, old, rect));
                e.history.borrow_mut().record(changes, None);
            }
        } else {
            super::batch::edit(e, self.property, |e| {
                if let Some(text) = e.selected_text_mut() {
                    self.edit_run_numbers(&mut text.editor, None, |_| value);
                }
            });
        }
    }
}

pub fn finish(e: &mut Canvas, commit: bool) {
    e.finish_property_preview(commit, TextBuffer::restore);
}
