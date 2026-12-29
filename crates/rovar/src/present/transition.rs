mod cpu;

use rovar_core::presentation::{Transition, TransitionEffect as Effect, WipeDirection};
use solor::{CpuLayerPair, LayerShader, SnapshotTransitionSpec};
use solor_effects::{BlindsWipe, CircularReveal, CrossFade, DirectionalWipe};
use std::{
    f32::consts::{FRAC_PI_2, PI},
    sync::OnceLock,
    time::Duration,
};

// The mode is passed in params.y. The direction vector occupies params.zw.
#[derive(Clone, Copy)]
#[repr(u8)]
enum Mode {
    Slide,
    Push,
    ZoomIn,
    ZoomOut,
    Rotate,
    Flip,
    Pixelate,
    Noise,
    Blur,
}

fn axis(direction: WipeDirection) -> (f32, f32, f32) {
    match direction {
        WipeDirection::Left => (-1., 0., PI),
        WipeDirection::Right => (1., 0., 0.),
        WipeDirection::Up => (0., -1., -FRAC_PI_2),
        WipeDirection::Down => (0., 1., FRAC_PI_2),
    }
}

fn motion(kind: Mode, dir: WipeDirection, duration: Duration) -> SnapshotTransitionSpec {
    static SHADER: OnceLock<LayerShader> = OnceLock::new();
    let shader = SHADER.get_or_init(|| LayerShader::new(include_str!("transition.wgsl")));
    let (x, y, _) = axis(dir);
    SnapshotTransitionSpec::new(shader.clone(), duration)
        .params([kind as u8 as f32, x, y])
        .with_cpu(CpuLayerPair::new(move |a, b, out, region, params| {
            cpu::compose(kind, a, b, out, region, params)
        }))
}

pub fn spec(transition: Transition) -> SnapshotTransitionSpec {
    let duration = Duration::from_millis(u64::from(transition.duration_ms().unwrap_or(0)));
    let spec = match transition {
        Transition::Instant | Transition::Dissolve { .. } => {
            CrossFade::new().duration(duration).into_spec()
        }
        Transition::Blur { .. } => motion(Mode::Blur, WipeDirection::Right, duration),
        Transition::Wipe { direction, .. } => DirectionalWipe::new()
            .duration(duration)
            .angle(axis(direction).2)
            .feather(0.01)
            .into_spec(),
        Transition::Effect {
            effect, direction, ..
        } => match effect {
            Effect::Iris => CircularReveal::new()
                .duration(duration)
                .origin(0.5, 0.5)
                .feather(3.)
                .into_spec(),
            Effect::Blinds => BlindsWipe::new()
                .duration(duration)
                .angle(axis(direction).2)
                .slats(10)
                .feather(0.03)
                .into_spec(),
            Effect::Slide => motion(Mode::Slide, direction, duration),
            Effect::Push => motion(Mode::Push, direction, duration),
            Effect::ZoomIn => motion(Mode::ZoomIn, direction, duration),
            Effect::ZoomOut => motion(Mode::ZoomOut, direction, duration),
            Effect::Rotate => motion(Mode::Rotate, direction, duration),
            Effect::Flip => motion(Mode::Flip, direction, duration),
            Effect::Pixelate => motion(Mode::Pixelate, direction, duration),
            Effect::Noise => motion(Mode::Noise, direction, duration),
        },
    };
    spec.easing_fn(move |v| transition.easing().sample(v))
}
