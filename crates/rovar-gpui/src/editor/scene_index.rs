pub(super) use rovar_core::scene_index::Index;

#[cfg(test)]
mod tests {
    use super::super::*;
    use std::rc::Rc;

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
