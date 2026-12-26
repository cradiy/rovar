#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ShapeKind {
    Rectangle,
    Ellipse,
    Polygon,
    Star,
    Arrow,
    Image,
    Svg,
    Video,
    Audio,
    Line,
    Pen,
    Bezier,
}

impl ShapeKind {
    pub fn is_path(self) -> bool {
        matches!(self, Self::Line | Self::Arrow | Self::Pen | Self::Bezier)
    }
    pub fn is_line(self) -> bool {
        matches!(self, Self::Line | Self::Arrow)
    }
    pub fn is_polygon(self) -> bool {
        matches!(self, Self::Polygon | Self::Star)
    }
    pub fn is_asset(self) -> bool {
        matches!(self, Self::Image | Self::Video | Self::Audio | Self::Svg)
    }
    pub fn is_playable(self) -> bool {
        matches!(self, Self::Video | Self::Audio)
    }
    pub fn supports_corners(self) -> bool {
        matches!(self, Self::Rectangle | Self::Image)
    }
    pub fn can_fill(self, closed: bool) -> bool {
        !self.is_asset() && (!self.is_path() || (self == Self::Bezier && closed))
    }
    pub fn editable_closed(self, closed: bool) -> bool {
        matches!(self, Self::Rectangle | Self::Ellipse) || self.is_polygon() || closed
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum StrokeAlign {
    Inside,
    Center,
    Outside,
}
impl StrokeAlign {
    pub fn outset(self, width: f32) -> f32 {
        match self {
            Self::Inside => 0.,
            Self::Center => width / 2.,
            Self::Outside => width,
        }
    }
}
