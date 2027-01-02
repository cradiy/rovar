use super::{App, Canvas, Field, field, heading, paints, section};
use crate::{
    canvas::Edit,
    ui::{self, button, icons, row, show},
};
use rovar_core::{
    editor::{BatchFill, FillEdit},
    paint::Rgba,
    property::{Property, Property::*},
    text::{StyledText, TextBuffer},
};
use rovar_i18n::{count, t};
use solor::{Context, Div, SharedString, Signal, Styled, div, px, text};

/// Common values for the selection, computed in one walk for all input rows.
#[derive(Clone, Copy, PartialEq)]
pub struct Batch {
    rect: [Option<f32>; 4],
    opacity: Option<f32>,
    pub(super) fill: Option<BatchFill>,
}

impl Batch {
    pub fn read(e: &Canvas) -> Option<Self> {
        if e.multi_selection.is_empty() || e.selected_boolean().is_some() || e.has_auto_layout() {
            return None;
        }
        let mut layers = e
            .multi_selection
            .iter()
            .filter_map(|&id| e.layer_info(id).map(|(l, _)| l.opacity * 100.));
        let opacity = layers.next().filter(|&a| layers.all(|b| same(a, b)));
        let ids = e.multi_property_ids(X);
        let mut iter = ids.into_iter();
        let first = iter.next()?;
        let bounds = |id| e.world_rect(id).map(|r| [r.x, r.y, r.width, r.height]);
        let mut rect = bounds(first)?.map(Some);
        let mut fill = e.batch_fill(first, |t| t);
        for id in iter {
            for (value, next) in rect.iter_mut().zip(bounds(id)?) {
                if !value.is_some_and(|n| same(n, next)) {
                    *value = None;
                }
            }
            if let Some(shared) = &mut fill {
                if let Some(other) = e.batch_fill(id, |t| t) {
                    let (a, b) = (shared.color, other.color);
                    shared.mixed_color |= other.mixed_color || (a.r, a.g, a.b) != (b.r, b.g, b.b);
                    shared.mixed_opacity |= other.mixed_opacity || !same(a.a * 100., b.a * 100.);
                } else {
                    fill = None;
                }
            }
        }
        Some(Self {
            rect,
            opacity,
            fill,
        })
    }

    pub(super) fn color(self) -> Option<Rgba> {
        self.fill.filter(|f| !f.mixed_color).map(|f| f.color)
    }

    pub(super) fn number(self, property: Property) -> Option<f32> {
        match property {
            X => self.rect[0],
            Y => self.rect[1],
            Width => self.rect[2],
            Height => self.rect[3],
            LayerOpacity => self.opacity,
            Opacity => self
                .fill
                .filter(|p| !p.mixed_opacity)
                .map(|p| p.color.a * 100.),
            _ => None,
        }
    }
}

fn same(a: f32, b: f32) -> bool {
    field::decimal(a) == field::decimal(b)
}

fn value(e: &Canvas, id: usize, property: Property) -> Option<f32> {
    match property {
        LayerOpacity => Some(e.layer_info(id)?.0.opacity * 100.),
        Opacity => Some(e.batch_fill(id, |t| t)?.color.a * 100.),
        _ => e.batch_geometry(id, property),
    }
}

/// The scalar editor is mounted only for a common value.
pub(super) fn representative(e: &Canvas, property: Property) -> Option<f32> {
    let mut id = *e.multi_selection.first()?;
    if property != LayerOpacity && e.hierarchy.groups.contains_key(&id) {
        id = *e.multi_property_ids(property).first()?;
    }
    value(e, id, property)
}

#[derive(PartialEq)]
pub(super) enum Original {
    Scalar(f32),
    Runs(Box<StyledText>),
}

pub(super) fn originals(e: &Canvas, property: Property) -> Option<Box<[(usize, Original)]>> {
    e.multi_property_ids(property)
        .into_iter()
        .map(|id| {
            let original = if property.text_style().is_some()
                && let Some(text) = e.text_by_id(id)
            {
                Original::Runs(Box::new(text.editor.styles.clone()))
            } else {
                Original::Scalar(value(e, id, property)?)
            };
            Some((id, original))
        })
        .collect()
}

pub(super) fn edit(e: &mut Canvas, property: Property, apply: impl FnOnce(&mut Canvas)) {
    let continuing = e.history.borrow().is_previewing() && e.history.borrow().can_merge(None);
    let before = (!continuing).then(|| e.before_batch_property(property, TextBuffer::snapshot));
    apply(e);
    if let Some(before) = before {
        if e.batch_changed(&before, TextBuffer::snapshot) {
            e.history.borrow_mut().record(before, None);
        }
    } else {
        e.history.borrow_mut().mark_changed();
    }
}

fn fill(e: &mut Canvas, id: usize, value: FillEdit) {
    e.set_batch_fill(id, value, |t, change| t.apply_batch_style(&change));
}

pub(super) fn set_color(e: &mut Canvas, color: Rgba) {
    let Some(current) = Batch::read(e).and_then(|b| b.fill) else {
        return;
    };
    let old = current.color;
    if !current.mixed_color && (old.r, old.g, old.b) == (color.r, color.g, color.b) {
        return;
    }
    edit(e, Color, |e| {
        for id in e.multi_property_ids(Color) {
            fill(e, id, FillEdit::Color(color));
        }
    });
}

pub(super) fn set_number(e: &mut Canvas, property: Property, value: f32) {
    if !property.accepts_number(value) {
        return;
    }
    let Some(batch) = Batch::read(e) else {
        return;
    };
    if (property == Opacity && batch.fill.is_none())
        || batch.number(property).is_some_and(|v| same(v, value))
    {
        return;
    }
    let ids = e.multi_property_ids(property);
    edit(e, property, |e| {
        for id in ids {
            apply(e, id, property, value);
        }
    });
}

fn apply(e: &mut Canvas, id: usize, property: Property, n: f32) {
    match property {
        LayerOpacity => {
            if let Some(layer) = e.layer_state_mut(id) {
                layer.opacity = n / 100.;
            }
        }
        Opacity => fill(e, id, FillEdit::Opacity(n / 100.)),
        _ => e.set_batch_geometry(id, property, n),
    }
}

pub(super) fn scrub(e: &mut Canvas, field: Field, originals: &[(usize, Original)], delta: f32) {
    let (min, max, _, _) = field.property.numeric_limits();
    let next = |v: f32| (v + delta).clamp(min, max);
    edit(e, field.property, |e| {
        for (id, original) in originals {
            match original {
                Original::Runs(styles) => {
                    if let Some(text) = e.text_by_id_mut(*id) {
                        field.edit_run_numbers(&mut text.editor, Some(styles), next);
                    }
                }
                Original::Scalar(n) => apply(e, *id, field.property, next(*n)),
            }
        }
    });
}

pub(super) fn actions(app: App, cx: &mut Context<'_>, selected: Signal<usize>) -> Div {
    let c = app.colors;
    let mut actions = row()
        .gap(px(6.))
        .px(px(6.))
        .pt(px(14.))
        .pb(px(14.))
        .flex_shrink(0.)
        .child(text(selected.map(|&n| SharedString::from(count("selection-count", n)))).flex_1());
    for (icon, label, action) in [
        (icons::COPY, "duplicate-hint", Edit::Duplicate),
        (icons::TRASH_2, "delete-selection", Edit::Delete),
    ] {
        actions = actions.child(ui::hint(
            t(label),
            button(cx, c, icon, 15.).size(px(28.)).on_click(move |cx| {
                cx.focus(app.focus)?;
                action.run(app, cx)
            }),
        ));
    }
    actions
}

pub(super) fn dimensions(app: App, cx: &mut Context<'_>, batch: bool) -> Div {
    let pair = |a, b, x, y| {
        row()
            .gap(px(8.))
            .child(field::number(app, Field::batch(a), x))
            .child(field::number(app, Field::batch(b), y))
    };
    let (position, size) = if batch {
        (pair(X, Y, "X", "Y"), pair(Width, Height, "W", "H"))
    } else {
        (
            field::pair(app, X, Y, ["X", "Y"]),
            super::size_fields(app, cx),
        )
    };
    div()
        .items_stretch()
        .gap(px(8.))
        .flex_shrink(0.)
        .when(!batch, |panel| {
            panel.display(app.state.map(|s| {
                show(
                    s.editor()
                        .is_some_and(|e| e.selected_boolean().is_some() || e.has_auto_layout()),
                )
            }))
        })
        .child(
            section(app)
                .child(heading("position-canvas"))
                .child(position),
        )
        .child(
            section(app)
                .display(app.composition.map(|s| show(!s.empty)))
                .child(heading("object-dimensions"))
                .child(size),
        )
}

pub(super) fn color(app: App) -> Div {
    section(app)
        .display(app.batch.map(|v| show(v.is_some_and(|b| b.fill.is_some()))))
        .child(heading("color"))
        .child(row().child(paints::solid_values(app, Field::batch(Color))))
}
