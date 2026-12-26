use crate::{
    bezier::Node,
    geometry::{Point, around, center, snap_line},
    shape::{Shape, StrokeAlign},
};

pub struct BezierDraft<A> {
    pub shape: Shape<A>,
    nodes: Vec<Node>,
    redo: Vec<Node>,
    pub hover: Option<Point>,
}

impl<A> BezierDraft<A> {
    pub fn new(mut shape: Shape<A>, start: Point, cursor: Point) -> Self {
        shape.fill_enabled = false;
        shape.stroke.enabled = true;
        shape.stroke.width = 2.;
        shape.stroke.align = StrokeAlign::Center;
        let nodes = vec![Node::corner(start)];
        shape.set_bezier(&nodes, false);
        Self {
            shape,
            nodes,
            redo: Vec::new(),
            hover: Some(cursor),
        }
    }

    pub fn nodes(&self) -> &[Node] {
        &self.nodes
    }

    fn closes(&self, p: Point, zoom: f32) -> bool {
        self.nodes.len() >= 2 && {
            let delta = self.nodes[0].anchor - p;
            delta.x.hypot(delta.y) * zoom <= 8.
        }
    }

    pub fn preview(&self, p: Point, zoom: f32) -> Option<[Node; 2]> {
        let last = *self.nodes.last()?;
        let end = if self.closes(p, zoom) {
            self.nodes[0]
        } else {
            Node::corner(p)
        };
        Some([last, end])
    }

    /// Returns true when the new point closes the path.
    pub fn place(&mut self, p: Point, zoom: f32) -> bool {
        let closed = self.closes(p, zoom);
        if !closed {
            self.nodes.push(Node::corner(p));
            self.redo.clear();
        }
        self.shape.set_bezier(&self.nodes, closed);
        closed
    }

    pub fn drag_handle(&mut self, mut p: Point, shift: bool, zoom: f32) {
        let Some(node) = self.nodes.last_mut() else {
            return;
        };
        if shift {
            p = snap_line(node.anchor, p);
        }
        if (p.x - node.anchor.x).hypot(p.y - node.anchor.y) * zoom < 2. {
            p = node.anchor;
        }
        node.outgoing = p;
        node.incoming = node.anchor + (node.anchor - p);
        self.shape.set_bezier(&self.nodes, false);
    }

    pub fn cancel_place(&mut self) {
        self.nodes.pop();
        self.shape.set_bezier(&self.nodes, false);
    }

    pub fn can_replay(&self, redo: bool) -> bool {
        if redo {
            !self.redo.is_empty()
        } else {
            !self.nodes.is_empty()
        }
    }

    pub fn replay(&mut self, redo: bool) {
        if redo {
            if let Some(node) = self.redo.pop() {
                self.nodes.push(node);
            }
        } else if let Some(node) = self.nodes.pop() {
            self.redo.push(node);
        }
        if self.nodes.is_empty() {
            self.shape.nodes = Default::default();
            self.shape.points = Default::default();
        } else {
            self.shape.set_bezier(&self.nodes, false);
        }
    }
}

pub enum PathDrag {
    Handle(usize),
    Segment { start: Point, t: Option<f32> },
}

pub fn edit_path<A>(
    shape: &mut Shape<A>,
    before: &Shape<A>,
    index: usize,
    drag: PathDrag,
    position: Point,
    shift: bool,
) {
    let pivot = center(before.rect);
    let unrotate = |p| around(p, pivot, -before.layer.rotation);
    let p = unrotate(position);
    let mut nodes = before.editable_nodes();
    match drag {
        PathDrag::Handle(part) => nodes[index].move_handle(part, p, shift),
        PathDrag::Segment { start, t } => {
            crate::bezier::move_segment(&mut nodes, index, p - unrotate(start), shift, t)
        }
    }
    shape.apply_vector_nodes(&nodes, before.editable_closed());
    shape.preserve_rotation_pivot(pivot);
}
