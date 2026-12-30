use super::*;
use rovar_core::asset::FileAsset;
use std::sync::Arc;
use uuid::Uuid;

struct Picture;
impl Media for Picture {
    fn svg_editability(&self) -> Option<std::result::Result<(), &str>> {
        None
    }
}

type Scene = Page<Arc<FileAsset<(), Picture>>>;

fn sample() -> Scene {
    let mut page = Scene::empty("Scene".into());
    for id in [1, 2] {
        page.hierarchy.groups.insert(
            id,
            LayerGroup {
                uid: Uuid::new_v4(),
                board: None,
                name: format!("Group {id}"),
                layer: Default::default(),
                mask: None,
                boolean: None,
            },
        );
    }
    for id in [3, 4] {
        page.shapes.push(Shape::named(
            Uuid::new_v4(),
            format!("Shape {id}"),
            id,
            None,
            ShapeKind::Rectangle,
            Rect {
                x: 10.,
                y: 20.,
                width: 60.,
                height: 30.,
            },
        ));
    }
    page.hierarchy.parents.extend([(2, 1), (3, 2)]);
    page.hierarchy.order.extend([1, 2, 3, 4]);
    page.next_id = 5;
    page
}

fn skipped(a: &Scene, b: &Scene) -> HashSet<usize> {
    let (old, new) = (NodeIndex::new(a), NodeIndex::new(b));
    let (before, after) = (a.node_ids(), b.node_ids());
    let skipped = unchanged_nodes(a, b, &old, &new, &before, &after);
    for &id in &skipped {
        assert_eq!(node(a, id, &before, &old), node(b, id, &after, &new));
    }
    skipped
}

#[test]
fn skip_only_unchanged_subtrees_when_appending_moving_and_reordering() {
    let before = sample();
    let mut after = before.clone();
    let mut shape = after.shapes[0].clone();
    shape.uid = Uuid::new_v4();
    shape.id = 5;
    after.shapes.push(shape);
    after.hierarchy.order.push(5);
    after.hierarchy.parents.insert(5, 2);
    assert_eq!(skipped(&before, &after), HashSet::from([3, 4]));

    let mut after = before.clone();
    after.shapes[0].rect.x += 5.;
    assert_eq!(skipped(&before, &after), HashSet::from([4]));

    let mut after = before.clone();
    after.hierarchy.order.reverse();
    let same = skipped(&before, &after);
    assert!(!same.contains(&1) && !same.contains(&4));
}

#[test]
fn parent_lock_and_identity_changes_invalidate_cached_node_descriptions() {
    let before = sample();
    let mut after = before.clone();
    after.hierarchy.groups.get_mut(&1).unwrap().layer.locked = true;
    assert!(!skipped(&before, &after).contains(&3));
    let mut after = before.clone();
    after.shapes[0].uid = Uuid::new_v4();
    assert!(!skipped(&before, &after).contains(&2));
}
