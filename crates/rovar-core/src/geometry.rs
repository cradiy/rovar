pub const MIN_SIZE: f32 = 1.;
pub const MAX_SIZE: f32 = 100_000.;

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

pub fn bounds(rect: Rect, angle: f32) -> Rect {
    let (s, c) = angle.to_radians().sin_cos();
    let width = c.abs() * rect.width + s.abs() * rect.height;
    let height = s.abs() * rect.width + c.abs() * rect.height;
    Rect {
        x: rect.x + (rect.width - width) / 2.,
        y: rect.y + (rect.height - height) / 2.,
        width,
        height,
    }
}
