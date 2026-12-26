use crate::scene::{
    artboard::Rect,
    bezier::{local, ui},
};
use gpui::Point;
#[cfg(test)]
use gpui::{Bounds, Pixels, point, px};
pub use rovar_core::geometry::{bounds, intersects, normalize};

#[cfg(test)]
pub fn vector(p: Point<f32>, angle: f32) -> Point<f32> {
    ui(rovar_core::geometry::vector(local(p), angle))
}
pub fn center(r: Rect) -> Point<f32> {
    ui(rovar_core::geometry::center(r))
}
pub fn around(p: Point<f32>, center: Point<f32>, angle: f32) -> Point<f32> {
    ui(rovar_core::geometry::around(local(p), local(center), angle))
}

#[cfg(test)]
pub fn pixels(p: Point<Pixels>, center: Point<Pixels>, angle: f32) -> Point<Pixels> {
    center + vector((p - center).map(f32::from), angle).map(px)
}

#[cfg(test)]
pub fn pixel_bounds(rect: Bounds<Pixels>, pivot: Point<Pixels>, angle: f32) -> Bounds<Pixels> {
    let c = pixels(rect.center(), pivot, angle);
    let r = bounds(
        Rect {
            x: 0.,
            y: 0.,
            width: rect.size.width.into(),
            height: rect.size.height.into(),
        },
        angle,
    );
    Bounds::new(
        c - point(px(r.width / 2.), px(r.height / 2.)),
        gpui::size(px(r.width), px(r.height)),
    )
}

mod surface;
pub use surface::surface;
