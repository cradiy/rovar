use serde::Deserialize;
use std::{f32::consts::TAU, sync::LazyLock};

pub static MOTION: LazyLock<Motion> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../assets/loading/motion.json"))
        .expect("embedded loading choreography must be valid")
});

#[derive(Deserialize)]
pub struct Motion {
    pub intro_ms: u64,
    pub rotation_ms: u64,
    pub mark_width: f32,
    pub pieces: Vec<Piece>,
}

#[derive(Deserialize)]
pub struct Piece {
    pub name: String,
    pivot: [f32; 2],
    offset: [f32; 2],
    turn: f32,
    wave: f32,
}

pub struct Pose {
    pub x: f32,
    pub y: f32,
    pub turn: f32,
    pub scale: f32,
}

impl Motion {
    pub fn progress(&self, stage: usize, phase: f32) -> (f32, f32) {
        let intro_turn = TAU * self.intro_ms as f32 / self.rotation_ms as f32;
        if stage == 0 {
            let spread = phase.powi(3) * (10. - 15. * phase + 6. * phase * phase);
            // Integrate a smooth angular-speed ramp into the constant-speed loop.
            let angle = intro_turn * (phase.powi(3) - 0.5 * phase.powi(4));
            (spread, angle)
        } else {
            (1., intro_turn * 0.5 + TAU * phase)
        }
    }
}

impl Piece {
    pub fn pose(&self, spread: f32, orbit: f32) -> Pose {
        let wave = (2. * orbit + self.wave).sin();
        let turn = orbit + (self.turn + 3. * wave).to_radians() * spread;
        let scale = 1. - spread * (0.045 - 0.015 * wave);
        let [px0, py0] = self.pivot;
        let x = px0 + self.offset[0] * spread;
        let y = py0 + self.offset[1] * spread;
        let (sin, cos) = orbit.sin_cos();
        let (local_sin, local_cos) = turn.sin_cos();
        // Orbit each ribbon's center, then turn its surface around that center.
        Pose {
            x: cos * x - sin * y - scale * (local_cos * px0 - local_sin * py0),
            y: sin * x + cos * y - scale * (local_sin * px0 + local_cos * py0),
            turn,
            scale,
        }
    }
}
