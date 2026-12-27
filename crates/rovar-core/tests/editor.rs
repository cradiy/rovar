use rovar_core::{
    asset::FileAsset,
    document::{Document, Page, Text},
    editor::{Editor, GroupKind},
    geometry::{Rect, point},
    paint::rgb,
    shape::{Shape, ShapeKind},
    text::{StyleChange, TextBuffer},
};
use std::sync::Arc;

type Asset = Arc<FileAsset<(), ()>>;

fn measure(text: &Text, _: f32) -> [f32; 2] {
    [text.rect.width, text.rect.height]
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
