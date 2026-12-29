//! Paint index zero is stored directly on the object. Extra layers are ordered bottom to top.
use super::{Fill, FillMode, Stroke, rgb};
use crate::{
    presentation::paint::ImageAsset,
    shape::{Artboard, Shape},
};
use std::borrow::Cow;

impl<A> Default for Fill<A> {
    fn default() -> Self {
        Self {
            enabled: true,
            hidden: false,
            opacity: 1.,
            color_style: None,
            color: rgb(0xd9d9d9),
            fill_mode: FillMode::Solid,
            gradient: Default::default(),
            image_fill: Default::default(),
            image_hash: None,
        }
    }
}

impl<A: Clone + ImageAsset> Fill<A> {
    pub fn from_shape(s: &Shape<A>) -> Self {
        Self {
            enabled: s.fill_enabled,
            hidden: s.fill_hidden,
            opacity: s.fill_opacity,
            color_style: s.color_style.clone(),
            color: s.color,
            fill_mode: s.fill_mode,
            gradient: s.gradient.clone(),
            image_fill: s.image_fill.clone(),
            image_hash: s.image_fill.asset.as_ref().map(|a| a.hash().to_owned()),
        }
    }
    pub fn from_board(b: &Artboard<A>) -> Self {
        Self {
            enabled: b.fill_enabled,
            hidden: b.fill_hidden,
            opacity: b.fill_opacity,
            color_style: b.color_style.clone(),
            color: b.color,
            fill_mode: b.fill_mode,
            gradient: b.gradient.clone(),
            image_fill: b.image_fill.clone(),
            image_hash: b.image_fill.asset.as_ref().map(|a| a.hash().to_owned()),
        }
    }
    pub fn apply_shape(&self, s: &mut Shape<A>) {
        s.fill_enabled = self.enabled;
        s.fill_hidden = self.hidden;
        s.fill_opacity = self.opacity;
        s.color_style = self.color_style.clone();
        s.color = self.color;
        s.fill_mode = self.fill_mode;
        s.gradient = self.gradient.clone();
        s.image_fill = self.image_fill.clone();
    }
    pub fn apply_board(&self, b: &mut Artboard<A>) {
        b.fill_enabled = self.enabled;
        b.fill_hidden = self.hidden;
        b.fill_opacity = self.opacity;
        b.color_style = self.color_style.clone();
        b.color = self.color;
        b.fill_mode = self.fill_mode;
        b.gradient = self.gradient.clone();
        b.image_fill = self.image_fill.clone();
    }
}

pub fn shape_at<A: Clone + ImageAsset>(
    shape: &Shape<A>,
    fill: usize,
    stroke: usize,
) -> Option<Cow<'_, Shape<A>>> {
    if fill > shape.fill_layers.len() || stroke > shape.stroke_layers.len() {
        return None;
    }
    if fill == 0 && stroke == 0 {
        return Some(Cow::Borrowed(shape));
    }
    let mut value = shape.clone();
    if fill > 0 {
        shape.fill_layers[fill - 1].apply_shape(&mut value);
    }
    if stroke > 0 {
        value.stroke = shape.stroke_layers[stroke - 1].clone();
    }
    Some(Cow::Owned(value))
}

pub fn board_at<A: Clone + ImageAsset>(
    board: &Artboard<A>,
    index: usize,
) -> Option<Cow<'_, Artboard<A>>> {
    if index > board.fill_layers.len() {
        return None;
    }
    if index == 0 {
        return Some(Cow::Borrowed(board));
    }
    let mut value = board.clone();
    board.fill_layers[index - 1].apply_board(&mut value);
    Some(Cow::Owned(value))
}

pub fn edit_shape<A: Clone + ImageAsset, R>(
    shape: &mut Shape<A>,
    fill: usize,
    stroke: usize,
    edit: impl FnOnce(&mut Shape<A>) -> R,
) -> R {
    let base = (fill > 0).then(|| Fill::from_shape(shape));

    if base.is_some() {
        shape.fill_layers[fill - 1].clone().apply_shape(shape);
    }
    if stroke > 0 {
        std::mem::swap(&mut shape.stroke, &mut shape.stroke_layers[stroke - 1]);
    }
    let before_fill = Fill::from_shape(shape);
    let before_stroke = shape.stroke.clone();
    let result = edit(shape);
    if (shape.color != before_fill.color
        || shape.fill_mode != before_fill.fill_mode
        || shape.gradient != before_fill.gradient)
        && shape.color_style == before_fill.color_style
    {
        shape.color_style = None;
    }
    if (shape.stroke.color != before_stroke.color
        || shape.stroke.fill_mode != before_stroke.fill_mode
        || shape.stroke.gradient != before_stroke.gradient)
        && shape.stroke.color_style == before_stroke.color_style
    {
        shape.stroke.color_style = None;
    }
    if let Some(base) = base {
        shape.fill_layers[fill - 1] = Fill::from_shape(shape);
        base.apply_shape(shape);
    }
    if stroke > 0 {
        std::mem::swap(&mut shape.stroke, &mut shape.stroke_layers[stroke - 1]);
    }
    result
}

pub fn edit_board<A: Clone + ImageAsset, R>(
    board: &mut Artboard<A>,
    index: usize,
    edit: impl FnOnce(&mut Artboard<A>) -> R,
) -> R {
    let base = (index > 0).then(|| Fill::from_board(board));
    if base.is_some() {
        board.fill_layers[index - 1].clone().apply_board(board);
    }
    let before = Fill::from_board(board);
    let result = edit(board);
    if (board.color != before.color
        || board.fill_mode != before.fill_mode
        || board.gradient != before.gradient)
        && board.color_style == before.color_style
    {
        board.color_style = None;
    }
    if let Some(base) = base {
        board.fill_layers[index - 1] = Fill::from_board(board);
        base.apply_board(board);
    }
    result
}

fn add_fill<A>(enabled: &mut bool, layers: &mut Vec<Fill<A>>) -> usize {
    if !*enabled && layers.is_empty() {
        *enabled = true;
    } else {
        layers.push(Fill {
            opacity: 0.5,
            ..Default::default()
        });
    }
    layers.len()
}

impl<A: Clone + ImageAsset> Shape<A> {
    pub fn add_paint(&mut self, stroke: bool) -> usize {
        if !stroke {
            return add_fill(&mut self.fill_enabled, &mut self.fill_layers);
        }
        if !self.stroke.enabled && self.stroke_layers.is_empty() {
            self.stroke.enabled = true;
        } else {
            self.stroke_layers.push(Stroke {
                enabled: true,
                ..Default::default()
            });
        }
        self.stroke_layers.len()
    }
    pub fn remove_paint(&mut self, stroke: bool, index: usize) {
        if stroke {
            if index > 0 {
                self.stroke_layers.remove(index - 1);
            } else if self.stroke_layers.is_empty() {
                self.stroke = Default::default();
            } else {
                self.stroke = self.stroke_layers.remove(0);
            }
        } else if let Some(fill) = remove_fill(&mut self.fill_layers, index, rgb(0xd9d9d9)) {
            fill.apply_shape(self);
        }
    }
    pub fn swap_paints(&mut self, stroke: bool, from: usize, to: usize) {
        let (lower, upper) = (from.min(to), from.max(to));
        if lower == upper {
            return;
        }
        if stroke {
            if lower == 0 {
                std::mem::swap(&mut self.stroke, &mut self.stroke_layers[upper - 1]);
            } else {
                self.stroke_layers.swap(lower - 1, upper - 1);
            }
        } else if lower == 0 {
            let base = Fill::from_shape(self);
            std::mem::replace(&mut self.fill_layers[upper - 1], base).apply_shape(self);
        } else {
            self.fill_layers.swap(lower - 1, upper - 1);
        }
    }
}

fn remove_fill<A>(layers: &mut Vec<Fill<A>>, index: usize, color: super::Rgba) -> Option<Fill<A>> {
    if index > 0 {
        layers.remove(index - 1);
        None
    } else if layers.is_empty() {
        Some(Fill {
            color,
            enabled: false,
            ..Default::default()
        })
    } else {
        Some(layers.remove(0))
    }
}

impl<A: Clone + ImageAsset> Artboard<A> {
    pub fn add_fill(&mut self) -> usize {
        add_fill(&mut self.fill_enabled, &mut self.fill_layers)
    }
    pub fn remove_fill(&mut self, index: usize) {
        if let Some(fill) = remove_fill(&mut self.fill_layers, index, rgb(0xffffff)) {
            fill.apply_board(self);
        }
    }
    pub fn swap_fills(&mut self, from: usize, to: usize) {
        let (lower, upper) = (from.min(to), from.max(to));
        if lower == upper {
            return;
        }
        if lower == 0 {
            let base = Fill::from_board(self);
            std::mem::replace(&mut self.fill_layers[upper - 1], base).apply_board(self);
        } else {
            self.fill_layers.swap(lower - 1, upper - 1);
        }
    }
}
