//! Import a normalized SVG subtree at a board-local destination.
use crate::{
    bezier::Node,
    document::Page,
    geometry::{Rect, point},
    layer::{LayerGroup, LayerState},
    paint::Rgba,
    shape::{Shape, ShapeKind, StrokeAlign},
};

pub struct Import<'a> {
    pub board: Option<usize>,
    pub parent: Option<usize>,
    pub name: &'a str,
    pub rect: Rect,
    pub size: [f32; 2],
    pub nodes: &'a [rovar_svg::Node],
}

impl Import<'_> {
    pub fn insert<A>(&self, page: &mut Page<A>, name: fn(usize) -> String) -> usize {
        let root = add_group(page, self.name, 1., self.board, self.parent);
        self.insert_nodes(page, self.nodes, root, name);
        root
    }
}

fn add_group<A>(
    page: &mut Page<A>,
    name: &str,
    opacity: f32,
    board: Option<usize>,
    parent: Option<usize>,
) -> usize {
    let id = page.next_id;
    page.next_id += 1;
    page.hierarchy.groups.insert(
        id,
        LayerGroup {
            uid: uuid::Uuid::new_v4(),
            name: if name.is_empty() {
                "SVG group".into()
            } else {
                name.into()
            },
            board,
            boolean: None,
            mask: None,
            layer: LayerState {
                opacity,
                ..Default::default()
            },
        },
    );
    if let Some(parent) = parent {
        page.hierarchy.parents.insert(id, parent);
    }
    page.hierarchy.order.push(id);
    id
}

impl Import<'_> {
    fn insert_nodes<A>(
        &self,
        page: &mut Page<A>,
        nodes: &[rovar_svg::Node],
        parent: usize,
        default_name: fn(usize) -> String,
    ) {
        let (board, rect, size) = (self.board, self.rect, self.size);
        for node in nodes {
            match node {
                rovar_svg::Node::Group {
                    name,
                    opacity,
                    children,
                } => {
                    let id = add_group(page, name, *opacity, board, Some(parent));
                    self.insert_nodes(page, children, id, default_name);
                }
                rovar_svg::Node::Path {
                    name,
                    color,
                    points,
                    closed,
                    stroke_width,
                } => {
                    let id = page.next_id;
                    page.next_id += 1;
                    let name = if name.is_empty() {
                        default_name(id)
                    } else {
                        name.clone()
                    };
                    let mut shape = Shape::named(
                        uuid::Uuid::new_v4(),
                        name,
                        id,
                        board,
                        ShapeKind::Bezier,
                        rect,
                    );
                    let transform = |p: [f32; 2]| {
                        point(
                            rect.x + p[0] * rect.width / size[0],
                            rect.y + p[1] * rect.height / size[1],
                        )
                    };
                    let nodes: Vec<_> = points
                        .iter()
                        .map(|p| Node {
                            anchor: transform(p.anchor),
                            incoming: transform(p.incoming),
                            outgoing: transform(p.outgoing),
                            smooth: false,
                        })
                        .collect();
                    shape.set_bezier(&nodes, *closed);
                    shape.color = Rgba {
                        r: color[0],
                        g: color[1],
                        b: color[2],
                        a: color[3],
                    };
                    if let Some(width) = stroke_width {
                        shape.fill_enabled = false;
                        shape.stroke.enabled = true;
                        shape.stroke.align = StrokeAlign::Center;
                        shape.stroke.width = width * rect.width / size[0];
                        shape.stroke.color = shape.color;
                    }
                    page.shapes.push(shape);
                    page.hierarchy.parents.insert(id, parent);
                    page.hierarchy.order.push(id);
                }
            }
        }
    }
}
