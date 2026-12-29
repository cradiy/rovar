pub const CANVAS_SPACE: f32 = 312.;
const FLOATING_GAPS: f32 = 56.;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

impl Side {
    pub fn minimum(self) -> f32 {
        match self {
            Self::Left => 216.,
            Self::Right => 256.,
        }
    }

    fn maximum(self) -> f32 {
        match self {
            Self::Left => 420.,
            Self::Right => 480.,
        }
    }
}

#[derive(Clone, PartialEq)]
pub struct Panels {
    left: f32,
    right: f32,
    pub right_collapsed: bool,
    pub window_width: f32,
}

impl Default for Panels {
    fn default() -> Self {
        Self {
            left: 280.,
            right: 288.,
            right_collapsed: false,
            window_width: 1280.,
        }
    }
}

impl Panels {
    pub fn canvas_insets(&self, left_collapsed: bool, preview: bool) -> (f32, f32) {
        if preview {
            return (16., 16.);
        }
        let left = if left_collapsed {
            46.
        } else {
            self.width(Side::Left)
        };
        let right = if self.right_collapsed {
            46.
        } else {
            self.width(Side::Right)
        };
        (left + FLOATING_GAPS / 2., right + FLOATING_GAPS / 2.)
    }

    pub fn preferred(&self, side: Side) -> f32 {
        match side {
            Side::Left => self.left,
            Side::Right => self.right,
        }
    }

    pub fn set(&mut self, side: Side, value: f32) {
        match side {
            Side::Left => self.left = value,
            Side::Right => self.right = value,
        }
    }

    // Keep the user's preferred sizes when a smaller window temporarily constrains them.
    pub fn width(&self, side: Side) -> f32 {
        let other = match side {
            Side::Left if self.right_collapsed => 46.,
            Side::Left => self.width(Side::Right),
            Side::Right => Side::Left.minimum(),
        };
        self.preferred(side)
            .clamp(side.minimum(), self.limit(side, other))
    }

    pub fn limit(&self, side: Side, other: f32) -> f32 {
        (self.window_width - other - CANVAS_SPACE - FLOATING_GAPS)
            .clamp(side.minimum(), side.maximum())
    }
}
