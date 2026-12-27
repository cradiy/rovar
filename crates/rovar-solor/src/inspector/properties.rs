use crate::{
    document::{Asset, Canvas},
    layers,
};
use rovar_core::{
    geometry::{normalize, set_dimension},
    history::Change,
    layer::LayerState,
    paint::{FillMode, Rgba, layers as paints},
    property::{Property, Property::*, apply_board_field, apply_shape_field},
    shape::{Artboard, Shape},
    text::{StyleChange, TextBuffer},
};

pub fn selected(e: &Canvas) -> Option<usize> {
    if e.multi_selection.len() > 1 {
        return None;
    }
    e.selected_text
        .or(e.selected_shape)
        .or(e.selected)
        .or_else(|| e.multi_selection.first().copied())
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
pub struct Field {
    pub property: Property,
    pub stroke: bool,
    pub index: usize,
}

impl From<Property> for Field {
    fn from(property: Property) -> Self {
        Self {
            property,
            stroke: false,
            index: 0,
        }
    }
}

impl Field {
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
        if let Some(s) = e.selected_shape() {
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

    pub fn color(self, e: &Canvas) -> Option<(Rgba, f32, bool)> {
        if let Some(t) = e.selected_text() {
            let style = t.editor.effective_style();
            let color = if matches!(self.property, TextBackgroundColor | TextBackgroundOpacity) {
                style.background?
            } else {
                style.editable_color(0)
            };
            return Some((color, color.a * 100., false));
        }
        let (color, mode, image, opacity, hidden) = if let Some(shape) = e.selected_shape() {
            let (fill, stroke) = self.slots();
            let s = paints::shape_at(shape, fill, stroke)?;
            if self.stroke {
                (
                    s.paint_color(0, true),
                    s.stroke.fill_mode,
                    1.,
                    s.stroke.opacity,
                    s.stroke.hidden,
                )
            } else {
                (
                    s.paint_color(0, false),
                    s.fill_mode,
                    s.image_fill.opacity,
                    s.fill_opacity,
                    s.fill_hidden,
                )
            }
        } else {
            let b = paints::board_at(e.selected_board()?, self.index)?;
            (
                b.editable_color(0),
                b.fill_mode,
                b.image_fill.opacity,
                b.fill_opacity,
                b.fill_hidden,
            )
        };
        let factor = match mode {
            FillMode::Image => image,
            FillMode::Solid => color.a,
            _ => 1.,
        };
        Some((color, opacity * factor * 100., hidden))
    }

    pub fn number(self, e: &Canvas) -> Option<f32> {
        let id = selected(e)?;
        let shape = e.selected_shape();
        let text = || e.selected_text().map(|t| t.editor.effective_style());
        let rect = || e.object_rect(id).map(|(_, r)| r);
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
            StartX => shape?.display_path_point(0).x,
            StartY => shape?.display_path_point(0).y,
            EndX => shape?.display_path_point(1).x,
            EndY => shape?.display_path_point(1).y,
            StrokeWidth => paints::shape_at(shape?, 0, self.index)?.stroke.width,
            Opacity | TextBackgroundOpacity => self.color(e)?.1,
            FontSize => text()?.size,
            FontWeight => text()?.weight,
            LineHeight => text()?.line_height,
            LetterSpacing => text()?.spacing,
            _ => return None,
        })
    }
    pub fn display(self, e: &Canvas) -> String {
        match self.property {
            Name => selected(e)
                .map(|id| layers::label(e, id))
                .unwrap_or_default(),
            Color | TextBackgroundColor => self
                .color(e)
                .map(|(c, _, _)| {
                    format!(
                        "{:02X}{:02X}{:02X}",
                        (c.r * 255.).round() as u8,
                        (c.g * 255.).round() as u8,
                        (c.b * 255.).round() as u8
                    )
                })
                .unwrap_or_default(),
            _ => self.number(e).map(|v| v.to_string()).unwrap_or_default(),
        }
    }

    pub fn edit(
        self,
        e: &mut Canvas,
        shape: impl FnOnce(&mut Shape<Asset>),
        board: impl FnOnce(&mut Artboard<Asset>),
    ) {
        if e.selected_text.is_some() {
            return;
        }
        if e.selected_shape.is_some() {
            let (f, s) = self.slots();
            e.edit_shape(|item| {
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
        if self.property == Name
            && let Some(id) = selected(e)
            && (e.hierarchy.groups.contains_key(&id) || e.selected_text.is_some())
            && e.layer_editable(id)
            && value != layers::label(e, id)
        {
            let before = e.snapshot_hierarchy();
            if let Some(group) = e.hierarchy.groups.get_mut(&id) {
                group.name = value.to_owned();
            } else {
                e.hierarchy.names.insert(id, value.to_owned());
            }
            e.history.borrow_mut().record(vec![before], None);
        } else if let Some(t) = e.selected_text() {
            let hex = value.trim().trim_start_matches('#');
            if hex.len() == 6
                && let Ok(rgb) = u32::from_str_radix(hex, 16)
            {
                let color = rovar_core::paint::rgb(rgb);
                let change = if self.property == TextBackgroundColor {
                    StyleChange::BackgroundColor(color)
                } else {
                    t.editor.color_change(color, 0, false)
                };
                style(e, change);
            }
        } else {
            self.edit(
                e,
                |s| {
                    apply_shape_field(s, self.stroke, 0, self.property, value);
                },
                |b| {
                    apply_board_field(b, 0, self.property, value);
                },
            );
        }
    }

    pub fn set_number(self, e: &mut Canvas, value: f32) {
        let property = self.property;
        if !property.accepts_number(value) {
            return;
        }
        let Some(id) = selected(e) else { return };
        match property {
            Rotation => layer(e, id, |l| l.rotation = normalize(value)),
            LayerOpacity => layer(e, id, |l| l.opacity = value / 100.),
            _ if e.selected_text.is_some() => self.text_number(e, id, value),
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
            let change = match self.property {
                FontSize => StyleChange::Size(value),
                LineHeight => StyleChange::LineHeight(value),
                LetterSpacing => StyleChange::Spacing(value),
                FontWeight => StyleChange::Weight(value),
                Opacity => StyleChange::Opacity(value / 100.),
                TextBackgroundOpacity => StyleChange::BackgroundOpacity(value / 100.),
                _ => return,
            };
            style(e, change);
        }
    }
}

pub fn finish(e: &mut Canvas, commit: bool) {
    e.finish_property_preview(commit, TextBuffer::restore);
}
