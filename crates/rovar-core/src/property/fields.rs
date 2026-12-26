use super::Property::{self, *};
use crate::{
    geometry::{self, MAX_SIZE, MIN_SIZE},
    paint::FillMode,
    shape::{Artboard, Shape, ShapeKind},
};

pub fn apply_shape_field<A>(
    shape: &mut Shape<A>,
    stroke: bool,
    stop: usize,
    property: Property,
    text: &str,
) -> bool {
    if property == Name {
        shape.name = text.to_owned();
        return true;
    }
    if property == Color {
        let hex = text.trim().trim_start_matches('#');
        if hex.len() != 6 || !hex.bytes().all(|c| c.is_ascii_hexdigit()) {
            return false;
        }
        let Ok(value) = u32::from_str_radix(hex, 16) else {
            return false;
        };
        let Some(target) = shape.paint_color_mut(stop, stroke) else {
            return false;
        };
        let alpha = target.a;
        *target = crate::paint::rgb(value);
        target.a = alpha;
        return true;
    }
    let Ok(value) = text.trim().parse::<f32>() else {
        return false;
    };
    if !value.is_finite() {
        return false;
    }
    if matches!(property, StartX | StartY | EndX | EndY) {
        if value.abs() > 1_000_000. {
            return false;
        }
        let end = usize::from(matches!(property, EndX | EndY));
        let pivot = crate::geometry::center(shape.rect);
        let mut p = shape.display_path_point(end);
        if matches!(property, StartX | EndX) {
            p.x = value;
        } else {
            p.y = value;
        }
        shape.set_endpoint(
            end,
            crate::geometry::around(p, pivot, -shape.layer.rotation),
        );
        shape.preserve_rotation_pivot(pivot);
        return true;
    }
    match property {
        X if value.abs() <= 1_000_000. => shape.rect.x = value,
        Y if value.abs() <= 1_000_000. => shape.rect.y = value,
        Width | Height => {
            return geometry::set_dimension(
                &mut shape.rect,
                property,
                value,
                shape.layer.aspect_locked,
            );
        }
        Opacity
            if !stroke && shape.fill_mode == FillMode::Image && (0. ..=100.).contains(&value) =>
        {
            shape.image_fill.opacity = value / 100.
        }
        Opacity if (0. ..=100.).contains(&value) => {
            let Some(target) = shape.paint_color_mut(stop, stroke) else {
                return false;
            };
            target.a = value / 100.;
        }
        GradientAngle if (0. ..=360.).contains(&value) => {
            shape.paint_gradient_mut(stroke).angle = value
        }
        GradientPosition if (0. ..=100.).contains(&value) => {
            return shape
                .paint_gradient_mut(stroke)
                .set_position(stop, value / 100.);
        }
        PointX | PointY | PointRadius if !stroke => {
            return match &mut shape.fill_mode {
                FillMode::Points(g) => g.set_number(stop, property, value),
                _ => false,
            };
        }
        Radius if shape.kind.supports_corners() && property.accepts_number(value) => {
            shape.radius = value
        }
        Vertices
            if shape.kind.is_polygon() && (3. ..=60.).contains(&value) && value.fract() == 0. =>
        {
            shape.vertices = value as usize
        }
        InnerRadius if shape.kind == ShapeKind::Star && (1. ..=99.).contains(&value) => {
            shape.inner_radius = value / 100.
        }
        Corner(corner) if shape.kind.supports_corners() && property.accepts_number(value) => {
            shape.corners.get_or_insert([shape.radius; 4])[corner.index()] = value;
        }
        StrokeWidth if property.accepts_number(value) => shape.stroke.width = value,
        _ => return false,
    }
    true
}

pub fn apply_board_field<A>(
    board: &mut Artboard<A>,
    stop: usize,
    property: Property,
    text: &str,
) -> bool {
    if property == Name {
        board.name = text.to_owned();
        return true;
    }
    if property == Color {
        let hex = text.trim().trim_start_matches('#');
        if hex.len() != 6 || !hex.bytes().all(|c| c.is_ascii_hexdigit()) {
            return false;
        }
        let Ok(value) = u32::from_str_radix(hex, 16) else {
            return false;
        };
        let Some(target) = board.editable_color_mut(stop) else {
            return false;
        };
        let alpha = target.a;
        *target = crate::paint::rgb(value);
        target.a = alpha;
        return true;
    }
    let Ok(value) = text.trim().parse::<f32>() else {
        return false;
    };
    if !value.is_finite() {
        return false;
    }
    match property {
        X | Y if value.abs() <= 1_000_000. => {
            if property == X {
                board.rect.x = value;
            } else {
                board.rect.y = value;
            }
        }
        Width | Height if (MIN_SIZE..=MAX_SIZE).contains(&value) => {
            return geometry::set_dimension(
                &mut board.rect,
                property,
                value,
                board.layer.aspect_locked,
            );
        }
        Opacity if board.fill_mode == FillMode::Image && (0. ..=100.).contains(&value) => {
            board.image_fill.opacity = value / 100.
        }
        Opacity if (0. ..=100.).contains(&value) => {
            let Some(target) = board.editable_color_mut(stop) else {
                return false;
            };
            target.a = value / 100.;
        }
        GradientAngle if (0. ..=360.).contains(&value) => board.gradient.angle = value,
        PointX | PointY | PointRadius => {
            return match &mut board.fill_mode {
                FillMode::Points(g) => g.set_number(stop, property, value),
                _ => false,
            };
        }
        GradientPosition if (0. ..=100.).contains(&value) => {
            return board.gradient.set_position(stop, value / 100.);
        }
        _ => return false,
    }
    true
}
