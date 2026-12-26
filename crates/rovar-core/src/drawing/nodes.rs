use crate::{
    bezier::{self, Node, Nodes},
    geometry::{Point, around, center, point, vector},
    shape::Shape,
};
use std::sync::Arc;

#[derive(Clone, Copy)]
pub enum NodeAction {
    Insert,
    Delete,
    Corner,
    Smooth,
    ToggleClosed,
}

/// A primitive stays intact until an edit changes its path.
pub struct EditablePath {
    nodes: Vec<Node>,
    closed: bool,
    selected: Option<usize>,
}

impl EditablePath {
    pub fn new<A>(shape: &Shape<A>, selected: Option<usize>) -> Self {
        let nodes = shape.editable_nodes();
        Self {
            selected: selected.filter(|&i| i < nodes.len()),
            nodes,
            closed: shape.editable_closed(),
        }
    }

    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    pub fn smooth(&self) -> bool {
        self.selected.is_some_and(|i| self.nodes[i].smooth)
    }

    pub fn closed(&self) -> bool {
        self.closed
    }

    pub fn enabled(&self, action: NodeAction) -> bool {
        match action {
            NodeAction::ToggleClosed => self.nodes.len() >= 2,
            NodeAction::Delete => self.selected.is_some() && self.nodes.len() > 2,
            _ => self.selected.is_some() && self.nodes.len() >= 2,
        }
    }

    pub fn perform(&mut self, action: NodeAction) -> bool {
        if !self.enabled(action) {
            return false;
        }
        if matches!(action, NodeAction::ToggleClosed) {
            self.closed = !self.closed;
            return true;
        }
        let Some(i) = self.selected else { return false };
        match action {
            NodeAction::Insert => {
                let segment = if !self.closed && i + 1 == self.nodes.len() {
                    i - 1
                } else {
                    i
                };
                return self.split(segment, 0.5);
            }
            NodeAction::Delete => {
                self.nodes.remove(i);
                self.selected = Some(i.min(self.nodes.len() - 1));
            }
            NodeAction::Corner => {
                let corner = Node::corner(self.nodes[i].anchor);
                if self.nodes[i] == corner {
                    return false;
                }
                self.nodes[i] = corner;
            }
            NodeAction::Smooth if !self.nodes[i].smooth => {
                bezier::smooth_node(&mut self.nodes, i, self.closed)
            }
            _ => return false,
        }
        true
    }

    pub fn split(&mut self, segment: usize, t: f32) -> bool {
        let count = self.nodes.len().saturating_sub(1) + usize::from(self.closed);
        if self.nodes.len() < 2 || segment >= count {
            return false;
        }
        self.selected = Some(bezier::split_segment(&mut self.nodes, segment, t));
        true
    }

    pub fn nudge(&mut self, delta: Point, rotation: f32) {
        if let Some(i) = self.selected {
            let delta = vector(delta, -rotation);
            self.nodes[i] = self.nodes[i].map(|p| p + delta);
        }
    }

    pub fn apply<A>(&self, shape: &mut Shape<A>) -> bool {
        if self.closed == shape.editable_closed() && self.nodes == shape.editable_nodes() {
            return false;
        }
        let pivot = center(shape.rect);
        shape.apply_vector_nodes(&self.nodes, self.closed);
        shape.preserve_rotation_pivot(pivot);
        true
    }
}

pub fn segment_at<A>(
    shape: &Shape<A>,
    position: Point,
    zoom: f32,
    prioritize_handles: bool,
) -> Option<(usize, f32)> {
    let p = around(position, center(shape.rect), -shape.layer.rotation);
    let nodes = shape.editable_nodes();
    if prioritize_handles
        && nodes
            .iter()
            .flat_map(|n| [n.anchor, n.incoming, n.outgoing])
            .any(|n| (n.x - p.x).hypot(n.y - p.y) * zoom < 10.)
    {
        return None;
    }
    bezier::nearest_segment(&nodes, shape.editable_closed(), p, 8. / zoom)
}

pub fn handle_shape<A: Clone>(shape: &Shape<A>) -> Shape<A> {
    let mut handles = shape.clone();
    handles.rect.width = shape.rect.width.max(1.);
    handles.rect.height = shape.rect.height.max(1.);
    handles.nodes = Nodes(Arc::new(
        shape
            .editable_nodes()
            .into_iter()
            .map(|n| {
                n.map(|p| {
                    point(
                        (p.x - shape.rect.x) / handles.rect.width,
                        (p.y - shape.rect.y) / handles.rect.height,
                    )
                })
            })
            .collect(),
    ));
    handles.closed = shape.editable_closed();
    handles
}
