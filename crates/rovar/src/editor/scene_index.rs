use super::*;
pub(super) use rovar_core::scene_index::{Cache, Index};
use rovar_core::scene_index::{Kind, Node};
use std::rc::Rc;

impl Workspace {
    // Edits may move vector entries before the next render refreshes the index.
    // Validate cached positions against the live ID and search on a cache miss.
    pub(super) fn board_by_id(&self, id: usize) -> Option<&Artboard> {
        self.scene_index
            .borrow()
            .current()
            .and_then(|index| index.boards.get(&id))
            .and_then(|i| self.boards.get(*i))
            .filter(|b| b.id == id)
            .or_else(|| self.boards.iter().find(|b| b.id == id))
    }

    pub(super) fn object_info(
        &self,
        id: usize,
    ) -> Option<(Option<usize>, Rect, crate::scene::layer::LayerState)> {
        let cache = self.scene_index.borrow();
        let cached = cache.current().and_then(|index| {
            index
                .boards
                .get(&id)
                .and_then(|i| self.boards.get(*i))
                .filter(|b| b.id == id)
                .map(|b| (None, b.rect, b.layer))
                .or_else(|| {
                    index
                        .shapes
                        .get(&id)
                        .and_then(|i| self.shapes.get(*i))
                        .filter(|s| s.id == id)
                        .map(|s| (s.board, s.rect, s.layer))
                })
                .or_else(|| {
                    index
                        .texts
                        .get(&id)
                        .and_then(|i| self.texts.get(*i))
                        .filter(|t| t.id == id)
                        .map(|t| (t.board, t.rect, t.layer))
                })
        });
        cached.or_else(|| {
            self.boards
                .iter()
                .find(|b| b.id == id)
                .map(|b| (None, b.rect, b.layer))
                .or_else(|| {
                    self.shapes
                        .iter()
                        .find(|s| s.id == id)
                        .map(|s| (s.board, s.rect, s.layer))
                })
                .or_else(|| {
                    self.texts
                        .iter()
                        .find(|t| t.id == id)
                        .map(|t| (t.board, t.rect, t.layer))
                })
        })
    }

    // Compare geometry directly: previews can change it before history is committed.
    // Pan, zoom, selection and paint changes reuse the index without rebuilding maps.
    pub(super) fn scene_index(&self) -> Rc<Index> {
        self.scene_index.borrow_mut().resolve(
            || self.geometry_nodes(),
            &self.hierarchy.order,
            &self.hierarchy.parents,
            &self.presentation.raised,
        )
    }

    fn geometry_nodes(&self) -> impl Iterator<Item = Node> + '_ {
        self.boards
            .iter()
            .map(|b| (Kind::Board, b.id, None, Some(b.rect), b.layer, 0.))
            .chain(self.shapes.iter().map(|s| {
                (
                    Kind::Shape,
                    s.id,
                    s.board,
                    Some(s.rect),
                    s.layer,
                    shapes::GeometryKey::outset(s, 1.),
                )
            }))
            .chain(
                self.texts
                    .iter()
                    .map(|t| (Kind::Text, t.id, t.board, Some(t.rect), t.layer, 0.)),
            )
            .chain(self.hierarchy.groups.iter().map(|(id, g)| {
                (
                    Kind::Group,
                    *id,
                    g.board,
                    self.hierarchy.layouts.get(id).map(|layout| layout.frame),
                    g.layer,
                    0.,
                )
            }))
            .map(|(kind, id, board, rect, layer, outset)| Node {
                kind,
                id,
                board,
                rect,
                rotation: layer.rotation,
                hidden: layer.hidden,
                outset: outset
                    + self
                        .hierarchy
                        .effects
                        .get(&id)
                        .map_or(0., |effects| crate::scene::effects::padding(effects)),
                unbounded: kind == Kind::Group
                    && (self.hierarchy.layouts.contains_key(&id)
                        || self
                            .hierarchy
                            .groups
                            .get(&id)
                            .is_some_and(|g| g.boolean.is_some())),
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gpui::test]
    fn viewport_queries_keep_order_and_refresh_stroke_and_effect_extents(
        cx: &mut gpui::TestAppContext,
    ) {
        let handle = crate::editor::tests::open(cx);
        handle
            .update(cx, |w, _, cx| {
                let viewport = Rect {
                    x: 0.,
                    y: 0.,
                    width: 100.,
                    height: 100.,
                };
                // The frame is offscreen, but its first child extends into the viewport.
                w.add_artboard(
                    Rect {
                        x: 10000.,
                        ..viewport
                    },
                    cx,
                );
                let board = w.boards[0].id;
                for i in 0..64 {
                    w.shapes.push(Shape::new(
                        100 + i,
                        Some(board),
                        ShapeKind::Rectangle,
                        Rect {
                            x: i as f32 * 1000. - 10000.,
                            ..viewport
                        },
                    ));
                }
                w.hierarchy.order = (100..164).rev().collect();
                let query = |w: &Workspace| {
                    w.scene_index()
                        .visible_order(viewport, 1., [163, 100].into_iter())
                };
                assert_eq!(query(w), vec![163, 100]);

                w.shapes[1].rect.x = -9500.;
                w.shapes[1].stroke.enabled = true;
                w.shapes[1].stroke.align = crate::scene::shape::StrokeAlign::Outside;
                w.shapes[1].stroke.width = 450.;
                assert_eq!(query(w), vec![163, 101, 100]);
                w.shapes[1].stroke.enabled = false;
                assert_eq!(query(w), vec![163, 100]);

                w.hierarchy.effects.insert(
                    101,
                    vec![crate::scene::effects::Effect::Shadow(
                        crate::scene::effects::Shadow {
                            x: -450.,
                            ..Default::default()
                        },
                    )],
                );
                assert_eq!(query(w), vec![163, 101, 100]);
                w.hierarchy.effects.clear();
                w.shapes[1].rect = Rect {
                    x: -9400.,
                    y: -500.,
                    width: 10.,
                    height: 1000.,
                };
                w.shapes[1].layer.rotation = 90.;
                assert_eq!(query(w), vec![163, 101, 100]);
                w.shapes[1].layer.hidden = true;
                assert_eq!(query(w), vec![163, 100]);
                w.boards[0].rect.x += 10000.;
                assert_eq!(
                    w.scene_index()
                        .visible_order(viewport, 1., std::iter::empty()),
                    Vec::<usize>::new()
                );
            })
            .unwrap();
    }

    #[gpui::test]
    fn index_tracks_uncommitted_geometry_hierarchy_and_visibility(cx: &mut gpui::TestAppContext) {
        let handle = crate::editor::tests::open(cx);
        handle
            .update(cx, |w, _, _| {
                let rect = Rect {
                    x: 10.,
                    y: 20.,
                    width: 30.,
                    height: 40.,
                };
                w.shapes
                    .push(Shape::new(1, None, ShapeKind::Rectangle, rect));
                for id in [10, 20] {
                    w.hierarchy.groups.insert(
                        id,
                        crate::scene::layer::LayerGroup {
                            uid: uuid::Uuid::new_v4(),
                            name: "Group".into(),
                            board: None,
                            layer: Default::default(),
                            mask: None,
                            boolean: None,
                        },
                    );
                }
                w.hierarchy.parents.extend([(1, 10), (10, 20)]);
                let original = w.scene_index();
                assert_eq!(original.groups[&20], rect);
                // Insertion and removal can shift cached positions between renders.
                w.shapes
                    .insert(0, Shape::new(2, None, ShapeKind::Rectangle, rect));
                w.shapes[1].layer.locked = true;
                assert!(!w.layer_editable(1));
                assert!(w.layer_editable(2));
                let shape = w.shapes.remove(1);
                assert!(w.object_info(1).is_none());
                assert_eq!(w.object_rect(2), Some((None, rect)));
                w.shapes.clear();
                w.shapes.push(shape);
                w.shapes[0].layer.locked = false;
                w.view.pan.x = 100.;
                w.view.zoom = 0.25;
                w.shapes[0].color = rovar_core::paint::rgb(0xff0000);
                assert!(Rc::ptr_eq(&original, &w.scene_index()));
                // Drag previews have not recorded a history change yet.
                w.shapes[0].rect.x = 50.;
                w.shapes[0].layer.hidden = true;
                let moved = w.scene_index();
                assert_eq!(moved.groups[&20].x, 50.);
                assert!(!moved.order.contains(&1));
                w.hierarchy.parents.insert(1, 20);
                assert!(!w.scene_index().groups.contains_key(&10));
                assert_eq!(w.descendants(&[10].into()), [10].into());
                assert_eq!(w.descendants(&[20].into()), [1, 10, 20].into());
                w.hierarchy.parents.insert(1, 10);
                w.shapes[0].rect = rect;
                w.shapes[0].layer.hidden = false;
                let restored = w.scene_index();
                assert_eq!(restored.groups[&20], rect);
                assert_eq!(restored.order, original.order);
                w.shapes.clear();
                // A conversion may reuse the same ID and geometry in another collection.
                w.boards.push(Artboard {
                    fill_enabled: true,
                    fill_opacity: 1.,
                    fill_hidden: false,
                    fill_layers: Vec::new(),
                    id: 1,
                    uid: uuid::Uuid::new_v4(),
                    name: "Frame".into(),
                    rect,
                    layer: Default::default(),
                    color: rovar_core::paint::rgb(0xffffff),
                    color_style: None,
                    image_fill: Default::default(),
                    fill_mode: FillMode::Solid,
                    gradient: Default::default(),
                });
                assert_eq!(w.object_rect(1), Some((None, rect)));
                assert_eq!(w.board_by_id(1).map(|b| b.rect), Some(rect));
                assert_eq!(w.scene_index().boards.get(&1), Some(&0));
                assert!(!w.scene_index().shapes.contains_key(&1));
                w.boards.clear();
                assert!(w.scene_index().groups.is_empty());
            })
            .unwrap();
    }
}
