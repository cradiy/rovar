use rovar_core::{
    asset::FileAsset,
    document::{Document, Page, Text},
    editor::{Editor, GroupKind, Placement},
    geometry::{Rect, point},
    paint::{ColorStyle, rgb},
    shape::{Shape, ShapeKind},
    text::{StyleChange, TextBuffer},
};
use std::sync::Arc;

type Asset = Arc<FileAsset<(), ()>>;

fn measure(text: &Text, _: f32) -> [f32; 2] {
    [text.rect.width, text.rect.height]
}

#[test]
fn session_keeps_each_page_center_after_rotation_and_reopen() -> anyhow::Result<()> {
    let mut document = Document::single(Page::<Asset>::empty("A".into()));
    document.pages.push(Page::empty("B".into()));
    let first = document.pages[0].id.clone();
    let second = document.pages[1].id.clone();
    let (_, mut editor) = Editor::open_document(document.clone());
    editor.view.restore([15., -40., 0.5]);
    let portrait = point(800., 1280.);
    let landscape = point(1280., 800.);
    assert!(editor.resize_page_views(portrait));
    let a = editor.view.unproject(portrait * 0.5);
    editor.switch_page(&second, measure)?;
    editor.view.restore([-120., 60., 2.]);
    let b = editor.view.unproject(portrait * 0.5);
    let session = serde_json::to_vec(&editor.page_views())?;
    let (_, mut editor) = Editor::open_with_views(document, serde_json::from_slice(&session)?);
    assert!(editor.resize_page_views(landscape));
    assert!(!editor.resize_page_views(landscape));
    assert_eq!(editor.view.unproject(landscape * 0.5), b);
    editor.switch_page(&first, measure)?;
    assert_eq!(editor.view.unproject(landscape * 0.5), a);
    editor.resize_page_views(portrait);
    assert_eq!(editor.view.state(), [15., -40., 0.5]);
    Ok(())
}

#[test]
fn first_layout_frames_unsaved_pages_and_preserves_saved_ones() -> anyhow::Result<()> {
    let mut doc = Document::single(Page::<Asset>::empty("Artwork".into()));
    let art = Rect {
        x: -2300.,
        y: 600.,
        width: 800.,
        height: 400.,
    };
    doc.pages[0].shapes.push(Shape::named(
        uuid::Uuid::new_v4(),
        "Background".into(),
        1,
        None,
        ShapeKind::Rectangle,
        art,
    ));
    doc.pages[0].next_id = 2;
    let (_, mut board) = Editor::open_document(Document::single(Page::empty("Frame".into())));
    let id = board.add_artboard(art, "Frame".into());
    board.add_shape(Shape::named(
        uuid::Uuid::new_v4(),
        "Child".into(),
        0,
        Some(id),
        ShapeKind::Rectangle,
        Rect {
            x: 10.,
            y: 30.,
            width: 20.,
            height: 20.,
        },
    ));
    doc.pages.push(board.resolved_page(measure)?);
    let second = doc.pages[1].id.clone();
    let mut saved = rovar_core::pages::PageViews::default();
    let size = point(1000., 760.);
    let insets = (280., 120.);
    let (_, mut editor) = Editor::open_document(doc.clone());
    editor.frame_new_pages(size, insets);
    editor.resize_page_views(size);
    let initial = editor.view;
    assert_eq!(initial.project(point(-1900., 800.)), point(580., 364.));
    assert!(initial.project(point(art.x, art.y)).x >= insets.0);
    editor.switch_page(&second, measure)?;
    assert_eq!(editor.view, initial);
    editor.view = Default::default();
    editor.frame_new_pages(size, insets);
    assert_eq!(editor.view.state(), [0., 0., 1.]);

    let custom = [55., -25., 1.5];
    saved.pages.insert(doc.pages[0].id.clone(), custom);
    saved.pages.insert(second.clone(), [0., 0., 1.]);
    let (_, mut editor) = Editor::open_with_views(doc, saved);
    editor.frame_new_pages(size, insets);
    assert_eq!(editor.view.state(), custom);
    editor.switch_page(&second, measure)?;
    assert_eq!(editor.view, initial);
    Ok(())
}

#[test]
fn nested_group_bounds_use_only_members_and_include_hidden_children() -> anyhow::Result<()> {
    let page = Page::<Asset>::empty("Page".into());
    let (_, mut editor) = Editor::open_document(Document::single(page));
    let frame = Rect {
        x: 100.,
        y: 50.,
        width: 500.,
        height: 400.,
    };
    let board = editor.add_artboard(frame, "Frame".into());
    let mut add = |x, y| {
        editor.add_shape(Shape::named(
            uuid::Uuid::new_v4(),
            "Item".into(),
            0,
            None,
            ShapeKind::Rectangle,
            Rect {
                x,
                y,
                width: 40.,
                height: 20.,
            },
        ))
    };
    let first = add(120., 70.);
    let second = add(180., 120.);
    let third = add(300., 100.);
    let _sibling = add(540., 380.);
    editor.select_layers([first, second].into());
    let inner = editor
        .group_selection("Inner".into(), GroupKind::Group)
        .unwrap();
    editor.select_layers([inner, third].into());
    let outer = editor
        .group_selection("Outer".into(), GroupKind::Group)
        .unwrap();
    let mut page = editor.resolved_page(measure)?;
    page.shapes
        .iter_mut()
        .find(|s| s.id == second)
        .unwrap()
        .layer
        .hidden = true;
    let bounds = |id| rovar_core::components::bounds(&page, id);
    assert_eq!(bounds(board), Some(frame));
    assert_eq!(
        bounds(inner),
        Some(Rect {
            x: 120.,
            y: 70.,
            width: 100.,
            height: 70.
        })
    );
    assert_eq!(
        bounds(outer),
        Some(Rect {
            x: 120.,
            y: 70.,
            width: 220.,
            height: 70.
        })
    );
    assert_eq!(bounds(usize::MAX), None);
    Ok(())
}

#[test]
fn edit_across_pages_and_reopen() -> anyhow::Result<()> {
    let page = Page::<Asset>::empty("Page 1".into());
    let first = page.id.clone();
    let (id, mut editor) = Editor::open_document(Document::single(page));
    let frame = Rect {
        x: 100.,
        y: 50.,
        width: 500.,
        height: 400.,
    };
    let board = editor.add_artboard(frame, "Frame".into());
    let rect = Rect {
        x: 140.,
        y: 80.,
        width: 120.,
        height: 40.,
    };
    let shape = editor.add_shape(Shape::named(
        uuid::Uuid::new_v4(),
        "Field".into(),
        0,
        None,
        ShapeKind::Rectangle,
        rect,
    ));
    assert_eq!(editor.world_rect(shape), Some(rect));
    let (parent, local) = editor.object_rect(shape).unwrap();
    assert_eq!(parent, Some(board));
    let text = editor.add_text(parent, local, TextBuffer::new());
    let buffer = &mut editor.texts[0].editor;
    editor
        .history
        .borrow_mut()
        .replace_text(text, buffer, 0..0, "文字", false);
    buffer.select_all();
    editor.history.borrow_mut().style_text(
        text,
        buffer,
        &StyleChange::Background(Some(rgb(0xffcc00))),
    );
    editor.select_layers([shape, text].into());
    let group = editor
        .group_selection("Input".into(), GroupKind::Group)
        .unwrap();
    let before = editor.before_geometry();
    editor.move_selection(&before, point(16., 12.));
    editor.finish_selection_move(before);
    let moved = Rect {
        x: 156.,
        y: 92.,
        ..rect
    };
    assert_eq!(editor.world_rect(text), Some(moved));
    let selected = editor.selected_uids();
    let second = Page::empty("Page 2".into());
    let other = second.id.clone();
    assert!(editor.insert_page(&first, second, measure)?);
    assert!(editor.replay_history(false, measure)?);
    assert_eq!(editor.pages.active, first);
    assert_eq!(editor.selected_uids(), selected);
    assert!(editor.replay_history(true, measure)?);
    assert_eq!(editor.pages.active, other);
    assert!(editor.switch_page(&first, measure)?);
    assert!(editor.move_selection_to_page(&other, measure)?);
    assert_eq!(editor.pages.active, other);
    assert_eq!(editor.world_rect(editor.texts[0].id), Some(moved));
    assert!(editor.replay_history(false, measure)?);
    assert_eq!(editor.pages.active, first);
    assert_eq!(editor.selected_uids(), selected);
    assert!(editor.pages.entries[1].page.texts.is_empty());
    editor.delete_selection(TextBuffer::snapshot);
    assert!(editor.texts.is_empty());
    editor.switch_page(&other, measure)?;
    assert!(editor.replay_history(false, measure)?);
    assert_eq!(editor.selection_ids(), [group].into());
    assert!(editor.remove_page(&other, measure)?);
    assert!(editor.replay_history(false, measure)?);
    let snapshot = editor.snapshot_document(&id, editor.resolved_page(measure)?)?;
    let (reopened_id, reopened) = Editor::open_document(snapshot.into_document()?);
    assert_eq!(reopened_id, id);
    assert_eq!(reopened.pages.entries.len(), 2);
    assert_eq!(reopened.layer_parent(shape), Some(group));
    assert_eq!(reopened.world_rect(text), Some(moved));
    assert_eq!(reopened.texts[0].editor.content, "文字");
    assert_eq!(
        reopened.texts[0].editor.effective_style().background,
        Some(rgb(0xffcc00))
    );
    assert_eq!(reopened.scene_index().order, editor.scene_index().order);
    Ok(())
}

#[test]
fn linked_variants_across_pages() -> anyhow::Result<()> {
    let page = Page::<Asset>::empty("Components".into());
    let first = page.id.clone();
    let (id, mut e) = Editor::open_document(Document::single(page));
    let token = uuid::Uuid::new_v4().to_string();
    let color = |hex| ColorStyle {
        name: "Primary".into(),
        color: rgb(hex),
        gradient: None,
    };
    e.set_document_color(token.clone(), Some(color(0x3646cc)))?;
    let mut shape = Shape::named(
        uuid::Uuid::new_v4(),
        "Button".into(),
        0,
        None,
        ShapeKind::Rectangle,
        Rect {
            x: 8.,
            y: 8.,
            width: 120.,
            height: 40.,
        },
    );
    shape.color = rgb(0x3646cc);
    shape.color_style = Some(token.clone());
    let root = e.add_shape(shape);
    e.select_layer(Some(root));
    e.create_component(e.resolved_page(measure)?, "Button".into())?;
    let normal = e.hierarchy.components[&root].component.clone();
    e.insert_component(Placement::Variant(&normal), point(160., 8.))?;
    let (variant, binding) = e.selected_component().unwrap();
    let pressed = binding.component.clone();
    assert!(e.rename_variant(&pressed, false, "Pressed"));
    e.edit_shape_at(variant, |s| s.layer.opacity = 0.5);
    e.reflow(measure, true)?;
    e.insert_page(&first, Page::empty("Screen".into()), measure)?;
    e.insert_component(Placement::Instance(&normal), point(32., 48.))?;
    let instance = e.selected_component().unwrap().0;
    e.switch_variant(instance, &pressed)?;
    assert_eq!(e.shapes[0].layer.opacity, 0.5);
    e.set_document_color(token, Some(color(0x11dd66)))?;
    assert_eq!(e.shapes[0].color, rgb(0x11dd66));
    assert!(
        e.pages.entries[0]
            .page
            .shapes
            .iter()
            .all(|s| s.color == rgb(0x11dd66))
    );
    e.replay_history(false, measure)?;
    assert_eq!(e.shapes[0].color, rgb(0x3646cc));
    assert_eq!(e.shapes[0].layer.opacity, 0.5);
    e.replay_history(false, measure)?;
    assert_eq!(e.hierarchy.components[&instance].component, normal);
    assert_eq!(e.shapes[0].layer.opacity, 1.);
    e.replay_history(true, measure)?;
    let snapshot = e.snapshot_document(&id, e.resolved_page(measure)?)?;
    let (_, mut reopened) = Editor::open_document(snapshot.into_document()?);
    reopened.switch_page(&e.pages.active, measure)?;
    assert_eq!(reopened.hierarchy.components[&instance].component, pressed);
    assert_eq!(reopened.shapes[0].layer.opacity, 0.5);
    Ok(())
}
