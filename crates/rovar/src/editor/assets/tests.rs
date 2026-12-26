use super::*;
use crate::scene::paint_layers::FillPaint;
use crate::{scene::artboard::Artboard, scene::layer::LayerGroup};
use gpui::{EntityInputHandler, TestAppContext, VisualTestContext};
use std::collections::BTreeSet;

#[gpui::test]
fn library_saves_preserve_action_and_paint_layer_only_images(cx: &mut TestAppContext) {
    use crate::scene::{
        artboard::FillMode,
        image_fill::ImageFill,
        presentation::{Action, Interaction, paint::Paint, property::Property},
    };
    let root = tempfile::tempdir().unwrap();
    let original = root.path().join("action.png");
    image::RgbaImage::from_pixel(2, 2, image::Rgba([90, 45, 190, 255]))
        .save(&original)
        .unwrap();
    let asset = crate::asset::FileAsset::load(original.clone()).unwrap();
    let layer_path = root.path().join("layer.png");
    image::RgbaImage::from_pixel(2, 2, image::Rgba([20, 130, 190, 255]))
        .save(&layer_path)
        .unwrap();
    let layer_asset = crate::asset::FileAsset::load(layer_path.clone()).unwrap();
    let window = crate::editor::tests::open(cx);
    let library = cx.update(|cx| Library::open(root.path(), cx));
    cx.run_until_parked();
    window
        .update(cx, |editor, window, cx| {
            editor.attach_library(library.clone(), cx);
            editor.add_artboard(
                Rect {
                    x: 0.,
                    y: 0.,
                    width: 200.,
                    height: 150.,
                },
                cx,
            );
            editor.shapes.push(Shape::new(
                2,
                Some(1),
                ShapeKind::Rectangle,
                Rect {
                    x: 10.,
                    y: 10.,
                    width: 50.,
                    height: 30.,
                },
            ));
            editor.next_id = 3;
            let mut fill = crate::scene::paint_layers::Fill::from_shape(&editor.shapes[0]);
            fill.fill_mode = FillMode::Image;
            fill.image_hash = Some(layer_asset.hash.clone());
            fill.image_fill.asset = Some(layer_asset.clone());
            editor.shapes[0].fill_layers.push(fill);
            editor.set_selection(BTreeSet::from([1]), cx);
            editor.create_component(window, cx);
            let component = editor.components.definitions.keys().next().unwrap().clone();
            let paint = Paint::new(
                rovar_core::paint::rgb(0xffffff),
                FillMode::Image,
                Default::default(),
                ImageFill {
                    asset: Some(asset.clone()),
                    ..Default::default()
                },
            );
            editor.hierarchy.interactions.insert(
                2,
                Interaction {
                    click: Some(Action::Multiple {
                        actions: vec![
                            Action::SetProperty {
                                target: 2,
                                property: Property::Fill(paint.clone()),
                            },
                            Action::SetProperty {
                                target: 2,
                                property: Property::Opacity(0.5),
                            },
                        ],
                    }),
                    hover: Some(Action::SetProperty {
                        target: 2,
                        property: Property::Fill(paint),
                    }),
                    ..Default::default()
                },
            );
            editor.history.borrow_mut().mark_changed();
            editor.save_document_component_local(&component, window, cx);
            assert!(matches!(editor.assets.dialog, Some(Dialog::Save(_))));
            editor.confirm_asset_dialog(window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    library.read_with(cx, |library, _| {
        assert!(library.error.is_none(), "{:?}", library.error)
    });
    window
        .update(cx, |editor, window, cx| {
            editor.begin_save_asset(window, cx);
            assert!(matches!(editor.assets.dialog, Some(Dialog::Save(_))));
            editor.confirm_asset_dialog(window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    std::fs::remove_file(original).unwrap();
    std::fs::remove_file(layer_path).unwrap();
    library.read_with(cx, |library, _| {
        assert!(library.error.is_none(), "{:?}", library.error);
        assert_eq!(library.entries.len(), 2);
        for entry in &library.entries {
            let loaded = crate::document::load(&entry.path).unwrap();
            assert_eq!(loaded.assets.len(), 2);
            let document = loaded.into_document().unwrap();
            let layer = document.pages[0]
                .extra_fills()
                .next()
                .unwrap()
                .image_fill
                .asset
                .as_ref()
                .unwrap();
            assert_eq!(layer.hash, layer_asset.hash);
            image::load_from_memory(&layer.source.bytes()).unwrap();
            let images: Vec<_> = document.pages[0].action_images().collect();
            assert_eq!(images.len(), 2);
            for image in images {
                assert_eq!(image.hash, asset.hash);
                image::load_from_memory(&image.source.bytes()).unwrap();
            }
        }
    });
}

#[gpui::test]
fn saved_group_embeds_media_and_inserts_independent_objects_with_one_undo(cx: &mut TestAppContext) {
    cx.update(uic::init);
    let root = tempfile::tempdir().unwrap();
    let library = cx.update(|cx| Library::open(root.path(), cx));
    cx.run_until_parked();
    let original = root.path().join("image.png");
    image::RgbaImage::from_pixel(2, 2, image::Rgba([90, 45, 190, 255]))
        .save(&original)
        .unwrap();
    let asset = crate::asset::FileAsset::load(original.clone()).unwrap();
    let source = cx.open_window(size(px(1280.), px(800.)), |window, cx| {
        Workspace::new(window, cx)
    });
    source
        .update(cx, |editor, window, cx| {
            editor.attach_library(library.clone(), cx);
            editor.boards.push(board(
                1,
                Rect {
                    x: 100.,
                    y: 200.,
                    width: 600.,
                    height: 500.,
                },
            ));
            let mut image = Shape::new(
                2,
                Some(1),
                ShapeKind::Image,
                Rect {
                    x: 30.,
                    y: 40.,
                    width: 80.,
                    height: 60.,
                },
            );
            image.asset = Some(asset.clone());
            image.layer.rotation = 17.;
            editor.shapes.push(image);
            let text = editor.make_text(
                3,
                Some(1),
                Rect {
                    x: 120.,
                    y: 50.,
                    width: 130.,
                    height: 40.,
                },
                window,
                cx,
            );
            text.editor.update(cx, |text, cx| {
                text.replace_text_in_range(None, "Reusable 组件", window, cx)
            });
            editor.texts.push(text);
            editor.hierarchy.groups.insert(
                4,
                LayerGroup {
                    boolean: None,
                    mask: None,
                    uid: uuid::Uuid::new_v4(),
                    name: "Card".into(),
                    board: Some(1),
                    layer: Default::default(),
                },
            );
            editor.hierarchy.parents.extend([(2, 4), (3, 4)]);
            editor.hierarchy.order = vec![1, 4, 3, 2];
            editor.next_id = 5;
            editor.set_selection(BTreeSet::from([4]), cx);
            editor.begin_save_asset(window, cx);
            assert!(matches!(editor.assets.dialog, Some(Dialog::Save(_))));
            editor
                .assets
                .name
                .update(cx, |input, cx| input.set_value("Photo card", cx));
            editor.confirm_asset_dialog(window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    let entry = library.read_with(cx, |lib, _| {
        assert!(lib.error.is_none(), "{:?}", lib.error);
        lib.entries[0].clone()
    });
    source
        .update(cx, |editor, _, _| {
            editor.shapes.clear();
            editor.texts.clear();
        })
        .unwrap();
    std::fs::remove_file(original).unwrap();
    drop(asset);
    let destination = cx.open_window(size(px(1280.), px(800.)), |window, cx| {
        Workspace::new(window, cx)
    });
    destination
        .update(cx, |editor, window, cx| {
            editor.attach_library(library.clone(), cx);
            editor.boards.push(board(
                1,
                Rect {
                    x: 0.,
                    y: 0.,
                    width: 1000.,
                    height: 1000.,
                },
            ));
            editor.next_id = 10;
            editor.insert_asset(entry.clone(), Some(point(400., 350.)), window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    destination
        .update(cx, |editor, window, cx| {
            assert!(editor.assets.error.is_none(), "{:?}", editor.assets.error);
            assert_eq!(editor.shapes.len(), 1);
            assert_eq!(editor.texts.len(), 1);
            assert_eq!(editor.boards.len(), 1);
            let selected = *editor.selection_ids().first().unwrap();
            assert!(selected >= 10);
            assert_eq!(editor.layer_name(selected, cx), "Photo card");
            let bounds = editor.world_bounds(selected).unwrap();
            assert!((bounds.x + bounds.width / 2. - 400.).abs() < 0.01);
            assert!((bounds.y + bounds.height / 2. - 350.).abs() < 0.01);
            assert_eq!(editor.shapes[0].layer.rotation, 17.);
            assert_eq!(editor.shapes[0].board, Some(1));
            assert!(
                editor.shapes[0]
                    .asset
                    .as_ref()
                    .unwrap()
                    .source
                    .open()
                    .is_ok()
            );
            assert_eq!(editor.texts[0].editor.read(cx).content, "Reusable 组件");
            let order = editor.hierarchy.order.clone();
            assert!(
                order
                    .iter()
                    .position(|id| *id == editor.texts[0].id)
                    .unwrap()
                    < order
                        .iter()
                        .position(|id| *id == editor.shapes[0].id)
                        .unwrap()
            );
            editor.replay_history(false, window, cx);
            assert!(
                editor.shapes.is_empty()
                    && editor.texts.is_empty()
                    && editor.hierarchy.groups.is_empty()
            );
            editor.replay_history(true, window, cx);
            assert_eq!(editor.shapes.len(), 1);
            editor.insert_asset(entry.clone(), Some(point(600., 500.)), window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    library.update(cx, |lib, cx| lib.delete(entry.clone(), cx));
    cx.run_until_parked();
    destination
        .update(cx, |editor, _, cx| {
            assert_eq!(editor.shapes.len(), 2);
            assert_ne!(editor.shapes[0].id, editor.shapes[1].id);
            assert_eq!(editor.components.definitions.len(), 1);
            assert_eq!(editor.hierarchy.components.len(), 2);
            editor.shapes[0].color = rovar_core::paint::rgb(0xff0000);
            assert_ne!(editor.shapes[0].color, editor.shapes[1].color);
            let (json, sources) = editor
                .snapshot_document(&uuid::Uuid::new_v4().to_string(), cx)
                .unwrap();
            crate::document::save_as(
                &root.path().join("copy.rovar"),
                &json,
                &sources,
                cx.text_system(),
            )
            .unwrap();
        })
        .unwrap();
    assert_eq!(
        crate::document::load(&root.path().join("copy.rovar"))
            .unwrap()
            .into_document()
            .unwrap()
            .pages[0]
            .shapes
            .len(),
        2
    );
}

#[gpui::test]
fn assets_panel_search_save_cancel_and_drop_respect_the_canvas(cx: &mut TestAppContext) {
    cx.update(uic::init);
    let root = tempfile::tempdir().unwrap();
    let library = cx.update(|cx| Library::open(root.path(), cx));
    cx.run_until_parked();
    let window = cx.open_window(size(px(1280.), px(800.)), |window, cx| {
        Workspace::new(window, cx)
    });
    window
        .update(cx, |editor, _, cx| {
            editor.attach_library(library.clone(), cx);
            editor.shapes.push(Shape::new(
                1,
                None,
                ShapeKind::Rectangle,
                Rect {
                    x: 0.,
                    y: 0.,
                    width: 100.,
                    height: 80.,
                },
            ));
            editor.shapes.push(Shape::new(
                2,
                None,
                ShapeKind::Ellipse,
                Rect {
                    x: 130.,
                    y: 20.,
                    width: 50.,
                    height: 50.,
                },
            ));
            editor.next_id = 3;
            editor.set_selection(BTreeSet::from([1, 2]), cx);
            editor.sidebar.resources = true;
            editor.assets.scope = Scope::Local;
        })
        .unwrap();
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    crate::editor::tests::draw(&mut visual);
    crate::editor::tests::click(&mut visual, "save-selection-to-assets");
    assert!(visual.debug_bounds("asset-dialog").is_some());
    visual.simulate_keystrokes("escape");
    crate::editor::tests::draw(&mut visual);
    assert!(visual.debug_bounds("asset-dialog").is_none());
    assert!(library.read_with(&visual.cx, |lib, _| lib.entries.is_empty()));
    window
        .update(&mut visual.cx, |editor, window, cx| {
            editor.begin_save_asset(window, cx);
            editor
                .assets
                .name
                .update(cx, |input, cx| input.set_value("Two shapes", cx));
            editor.confirm_asset_dialog(window, cx);
        })
        .unwrap();
    visual.cx.run_until_parked();
    let entry = library.read_with(&visual.cx, |lib, _| lib.entries[0].clone());
    crate::editor::tests::draw(&mut visual);
    let document = crate::document::load(&entry.path)
        .unwrap()
        .into_document()
        .unwrap();
    assert_eq!(document.pages[0].hierarchy.groups.len(), 1);
    assert_eq!(document.pages[0].hierarchy.parents.len(), 2);
    assert_eq!(entry.size, [180., 80.]);
    window
        .update(&mut visual.cx, |editor, window, cx| {
            editor.edit_asset(entry.clone(), true, window, cx);
            editor.cancel_asset_dialog(window, cx);
        })
        .unwrap();
    assert!(entry.path.exists());
    let selector: &'static str = Box::leak(format!("asset-card-{}", entry.id).into_boxed_str());
    window
        .update(&mut visual.cx, |editor, _, cx| {
            editor
                .assets
                .search
                .update(cx, |input, cx| input.set_value("no match", cx));
        })
        .unwrap();
    crate::editor::tests::draw(&mut visual);
    assert!(visual.debug_bounds(selector).is_none());
    window
        .update(&mut visual.cx, |editor, _, cx| {
            editor
                .assets
                .search
                .update(cx, |input, cx| input.set_value("TWO", cx));
        })
        .unwrap();
    crate::editor::tests::draw(&mut visual);
    let card = visual.debug_bounds(selector).unwrap();
    assert!(card.size.width > px(60.));
    let drag = AssetDrag {
        entry: entry.clone(),
        library: library.clone(),
    };
    visual.simulate_mouse_move(card.center(), None, Default::default());
    window
        .update(&mut visual.cx, |editor, window, cx| {
            editor.drop_asset(&drag, window, cx)
        })
        .unwrap();
    visual.cx.run_until_parked();
    window
        .update(&mut visual.cx, |editor, _, _| {
            assert_eq!(editor.shapes.len(), 2)
        })
        .unwrap();
    // Exercise the actual GPUI drag payload and the canvas drop handler.
    visual.simulate_mouse_down(card.center(), MouseButton::Left, Default::default());
    visual.simulate_mouse_move(
        card.center() + point(px(12.), px(0.)),
        MouseButton::Left,
        Default::default(),
    );
    visual.simulate_mouse_move(
        point(px(600.), px(340.)),
        MouseButton::Left,
        Default::default(),
    );
    visual.simulate_mouse_up(
        point(px(600.), px(340.)),
        MouseButton::Left,
        Default::default(),
    );
    visual.cx.run_until_parked();
    window
        .update(&mut visual.cx, |editor, window, cx| {
            assert_eq!(editor.shapes.len(), 4);
            let bounds = editor
                .world_bounds(*editor.selection_ids().first().unwrap())
                .unwrap();
            assert!((bounds.x + bounds.width / 2. - 600.).abs() < 0.01);
            assert!((bounds.y + bounds.height / 2. - 340.).abs() < 0.01);
            // Leaving a tab cancels a pending insert instead of stealing focus later.
            let mut uncached = entry.clone();
            uncached.id = uuid::Uuid::new_v4().to_string();
            editor.insert_asset(uncached, None, window, cx);
            editor.suspend(window, cx);
        })
        .unwrap();
    visual.cx.run_until_parked();
    window
        .update(&mut visual.cx, |editor, _, _| {
            assert_eq!(editor.shapes.len(), 4)
        })
        .unwrap();
}

fn board(id: usize, rect: Rect) -> Artboard {
    Artboard {
        fill_enabled: true,
        fill_opacity: 1.,
        fill_hidden: false,
        fill_layers: Vec::new(),
        uid: uuid::Uuid::new_v4(),
        color_style: None,
        id,
        rect,
        name: "Frame".into(),
        color: rovar_core::paint::rgb(0xffffff),
        fill_mode: crate::scene::artboard::FillMode::Solid,
        gradient: Default::default(),
        image_fill: Default::default(),
        layer: Default::default(),
    }
}

#[gpui::test]
fn failed_asset_card_can_be_removed_without_a_dialog(cx: &mut TestAppContext) {
    cx.update(uic::init);
    let root = tempfile::tempdir().unwrap();
    let directory = root.path().join("components");
    std::fs::create_dir_all(&directory).unwrap();
    let id = uuid::Uuid::new_v4().to_string();
    std::fs::write(directory.join(format!("{id}.rovar")), b"unsupported").unwrap();
    let library = cx.update(|cx| Library::open(root.path(), cx));
    cx.run_until_parked();
    let window = cx.open_window(size(px(1280.), px(800.)), |window, cx| {
        let mut editor = Workspace::new(window, cx);
        editor.attach_library(library.clone(), cx);
        editor.sidebar.resources = true;
        editor.sidebar.collapsed = false;
        editor.assets.scope = Scope::Local;
        editor
    });
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    crate::editor::tests::draw(&mut visual);
    assert!(visual.debug_bounds("asset-dialog").is_none());
    let selector: &'static str = Box::leak(format!("remove-failed-asset-{id}").into_boxed_str());
    let button = visual.debug_bounds(selector).unwrap();
    let panel = visual.debug_bounds("layers-panel").unwrap();
    assert!(panel.contains(&button.center()));
    let remove = button.center();
    visual.simulate_click(remove, Default::default());
    crate::editor::tests::draw(&mut visual);
    assert!(
        library.read_with(&visual.cx, |lib, _| lib.entries.is_empty()),
        "{:?}",
        library.read_with(&visual.cx, |lib, _| (lib.busy, lib.error.clone()))
    );
    assert!(visual.debug_bounds(selector).is_none());
    assert!(visual.debug_bounds("asset-dialog").is_none());
    assert!(
        library.read_with(&visual.cx, |lib, _| lib.entries.is_empty()
            && lib.error.is_none())
    );
}
