use rovar_core::{
    blend::Mode,
    paint::{self, FillMode, LinearGradient},
};
use solor::{
    BlendMode, Fill, Gradient, GradientKind, GradientPoint, Ink, PointGradient, Rgba, color_stop,
};

pub fn rgba(value: paint::Rgba) -> Rgba {
    Rgba::from(<[f32; 4]>::from(value).map(|v| (v * 255.).round() as u8))
}

pub fn blend(mode: Mode) -> BlendMode {
    match mode {
        Mode::Normal => BlendMode::Normal,
        Mode::Multiply => BlendMode::Multiply,
        Mode::Screen => BlendMode::Screen,
        Mode::Overlay => BlendMode::Overlay,
        Mode::Darken => BlendMode::Darken,
        Mode::Lighten => BlendMode::Lighten,
    }
}

fn gradient(model: &LinearGradient, alpha: f32) -> Result<Gradient, solor::GradientError> {
    let kind = match model.kind {
        paint::GradientKind::Linear => GradientKind::Linear,
        paint::GradientKind::Radial => GradientKind::Radial,
        paint::GradientKind::Angular => GradientKind::Angular,
        paint::GradientKind::Diamond => GradientKind::Diamond,
    };
    let stops = model.stops();
    let mut gradient = Gradient::new(
        kind,
        model.angle,
        stops.iter().map(|s| color_stop(rgba(s.color), s.position)),
    )?
    .angular_seam_width(model.seam_width)?
    .opacity(alpha)?;
    for (i, stop) in stops.iter().take(stops.len().saturating_sub(1)).enumerate() {
        if stop.midpoint != 0.5 {
            gradient = gradient.gradient_midpoint(i, stop.midpoint)?;
        }
    }
    Ok(gradient)
}

pub fn ink(mode: FillMode, color: paint::Rgba, ramp: &LinearGradient, alpha: f32) -> Ink {
    if mode == FillMode::Linear
        && let Ok(paint) = gradient(ramp, alpha)
    {
        return paint.into();
    }
    rgba(color.opacity(alpha)).into()
}

pub fn fill(mode: FillMode, color: paint::Rgba, ramp: &LinearGradient, alpha: f32) -> Fill {
    if let FillMode::Points(points) = mode
        && let Ok(fill) = PointGradient::new(points.points.map(|p| GradientPoint {
            position: [p.position.x, p.position.y],
            color: rgba(p.color.opacity(alpha)),
            radius: p.radius,
        }))
    {
        return fill.into();
    }
    ink(mode, color, ramp, alpha).into()
}
