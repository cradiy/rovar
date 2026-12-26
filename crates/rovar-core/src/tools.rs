use crate::shape::ShapeKind;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Move,
    Hand,
    Board,
    Rectangle,
    Ellipse,
    Arrow,
    Polygon,
    Star,
    Image,
    Video,
    Audio,
    Svg,
    Line,
    Bezier,
    Pencil,
    Text,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DrawTool {
    Board,
    Text,
    Shape(ShapeKind),
}

impl Tool {
    pub fn shortcut(key: &str, shift: bool) -> Option<Self> {
        Some(match (key, shift) {
            ("v", false) => Tool::Move,
            ("h", false) => Tool::Hand,
            ("f", false) => Tool::Board,
            ("r", false) => Tool::Rectangle,
            ("o", false) => Tool::Ellipse,
            ("l", false) => Tool::Line,
            ("l" | "L", true) => Tool::Arrow,
            ("p", false) => Tool::Bezier,
            ("p" | "P", true) => Tool::Pencil,
            ("t", false) => Tool::Text,
            _ => return None,
        })
    }
}

pub struct Tools {
    pub hand: bool,
    pub drawing: Option<DrawTool>,
    pub shape: Tool,
    pub pen: Tool,
}

impl Default for Tools {
    fn default() -> Self {
        Self {
            hand: false,
            drawing: None,
            shape: Tool::Rectangle,
            pen: Tool::Bezier,
        }
    }
}

impl Tools {
    pub fn choose(&mut self, tool: Tool) {
        use Tool::*;
        self.drawing = match tool {
            Move | Hand => None,
            Board => Some(DrawTool::Board),
            Text => Some(DrawTool::Text),
            Image | Video | Audio | Svg => return,
            Rectangle => Some(DrawTool::Shape(ShapeKind::Rectangle)),
            Ellipse => Some(DrawTool::Shape(ShapeKind::Ellipse)),
            Arrow => Some(DrawTool::Shape(ShapeKind::Arrow)),
            Polygon => Some(DrawTool::Shape(ShapeKind::Polygon)),
            Star => Some(DrawTool::Shape(ShapeKind::Star)),
            Line => Some(DrawTool::Shape(ShapeKind::Line)),
            Bezier => Some(DrawTool::Shape(ShapeKind::Bezier)),
            Pencil => Some(DrawTool::Shape(ShapeKind::Pen)),
        };
        if let Some(DrawTool::Shape(kind)) = self.drawing {
            if matches!(kind, ShapeKind::Pen | ShapeKind::Bezier) {
                self.pen = tool;
            } else {
                self.shape = tool;
            }
        }
        self.hand = tool == Hand;
    }

    pub fn active(&self, editing_text: bool) -> Tool {
        if self.hand {
            return Tool::Hand;
        }
        match self.drawing {
            Some(DrawTool::Board) => Tool::Board,
            Some(DrawTool::Text) => Tool::Text,
            Some(DrawTool::Shape(ShapeKind::Rectangle)) => Tool::Rectangle,
            Some(DrawTool::Shape(ShapeKind::Ellipse)) => Tool::Ellipse,
            Some(DrawTool::Shape(ShapeKind::Arrow)) => Tool::Arrow,
            Some(DrawTool::Shape(ShapeKind::Polygon)) => Tool::Polygon,
            Some(DrawTool::Shape(ShapeKind::Star)) => Tool::Star,
            Some(DrawTool::Shape(ShapeKind::Line)) => Tool::Line,
            Some(DrawTool::Shape(ShapeKind::Pen)) => Tool::Pencil,
            Some(DrawTool::Shape(ShapeKind::Bezier)) => Tool::Bezier,
            _ if editing_text => Tool::Text,
            _ => Tool::Move,
        }
    }
}
