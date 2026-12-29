use super::*;
use gpui::{TestAppContext, VisualTestContext, WindowHandle};

#[gpui::test]
#[ignore = "manual canvas profiling; set ROVAR_PROFILE_DOCUMENT"]
fn profile_canvas_document(cx: &mut TestAppContext) {
    let path = std::env::var_os("ROVAR_PROFILE_DOCUMENT").expect("ROVAR_PROFILE_DOCUMENT");
    let started = std::time::Instant::now();
    let mut document = crate::document::load(std::path::Path::new(&path))
        .unwrap()
        .into_document()
        .unwrap();
    let copies: usize = std::env::var("ROVAR_PROFILE_COPIES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1);
    let template = document.pages[0].clone();
    for copy in 1..copies {
        let page = &mut document.pages[0];
        let ids = crate::scene::components::ids(&template)
            .into_iter()
            .enumerate()
            .map(|(i, id)| (id, page.next_id + i))
            .collect();
        let extra =
            crate::scene::components::place(&template, &ids, [copy as f32 * 50000., 0.], None);
        page.next_id = extra.next_id;
        page.boards.extend(extra.boards);
        page.shapes.extend(extra.shapes);
        page.texts.extend(extra.texts);
        page.assets.extend(extra.assets);
        page.hierarchy.groups.extend(extra.hierarchy.groups);
        page.hierarchy.parents.extend(extra.hierarchy.parents);
        page.hierarchy.names.extend(extra.hierarchy.names);
        page.hierarchy.order.extend(extra.hierarchy.order);
        page.hierarchy.layouts.extend(extra.hierarchy.layouts);
        page.hierarchy.sizing.extend(extra.hierarchy.sizing);
        page.hierarchy.effects.extend(extra.hierarchy.effects);
        page.hierarchy.exports.extend(extra.hierarchy.exports);
        page.hierarchy
            .interactions
            .extend(extra.hierarchy.interactions);
    }
    eprintln!(
        "read={:?} pages={} boards={} shapes={} texts={}",
        started.elapsed(),
        document.pages.len(),
        document.pages[0].boards.len(),
        document.pages[0].shapes.len(),
        document.pages[0].texts.len()
    );
    let handle = open(cx);
    handle
        .update(cx, |w, window, cx| {
            window.set_frame_diagnostics_enabled(true);
            let started = std::time::Instant::now();
            w.load_prepared_document(document, window, cx);
            eprintln!("load={:?}", started.elapsed());
            w.sidebar.collapsed = false;
        })
        .unwrap();
    let mut visual = VisualTestContext::from_window(handle.into(), cx);
    if std::env::var_os("ROVAR_PROFILE_PLAYBACK").is_some() {
        handle.update(&mut visual.cx, |w, window, cx| {
            w.suspend(window, cx);
            w.sync_components(window, cx);
            w.reflow_layout(cx);
            let started = std::time::Instant::now();
            let page = w.snapshot_page(cx);
            let snapshot = started.elapsed();
            let started = std::time::Instant::now();
            let duplicate = page.clone();
            let clone = started.elapsed();
            let started = std::time::Instant::now();
            let player = cx.new(|cx| Workspace::new(window, cx));
            let construction = started.elapsed();
            let started = std::time::Instant::now();
            player.update(cx, |player, cx| player.load_page(duplicate, window, cx));
            let load = started.elapsed();
            let started = std::time::Instant::now();
            player.update(cx, |player, _| {
                player.presentation.scroll.active = true;
                player.refresh_playback_scroll();
            });
            eprintln!("playback parts: snapshot={snapshot:?} clone={clone:?} construction={construction:?} load={load:?} scroll_all_frames={:?}", started.elapsed());
        }).unwrap();
        for run in 0..5 {
            handle
                .update(&mut visual.cx, |w, window, cx| {
                    let started = std::time::Instant::now();
                    w.start_presentation(window, cx);
                    eprintln!("playback run={run} start={:?}", started.elapsed());
                })
                .unwrap();
            let build = visual.update(|window, _| window.frame_diagnostics().unwrap().build_time);
            eprintln!("playback run={run} frame_build={build:?}");
            handle
                .update(&mut visual.cx, |w, window, cx| {
                    if let Some(player) = w.presentation.player.take() {
                        player.update(cx, |player, cx| player.pause_media(cx));
                    }
                    w.focus.focus(window, cx);
                    cx.notify();
                })
                .unwrap();
        }
        handle
            .update(&mut visual.cx, |w, window, cx| {
                w.suspend(window, cx);
                window.remove_window();
            })
            .unwrap();
        visual.cx.run_until_parked();
        return;
    }
    if std::env::var_os("ROVAR_PROFILE_PROTOTYPE").is_some() {
        handle
            .update(&mut visual.cx, |w, window, cx| {
                w.set_presentation_tab(true, window, cx);
                w.view.zoom = 0.1;
                w.view.pan = rovar_core::geometry::point(200., 200.);
                w.set_selection(Default::default(), cx);
                eprintln!(
                    "prototype sources={} actions={}",
                    w.hierarchy.interactions.len(),
                    w.hierarchy
                        .interactions
                        .values()
                        .flat_map(|i| [&i.click, &i.hover])
                        .flatten()
                        .map(|a| a.steps().len())
                        .sum::<usize>()
                );
            })
            .unwrap();
        for focused in [false, true] {
            handle
                .update(&mut visual.cx, |w, _, cx| {
                    let selected = focused
                        .then(|| {
                            w.hierarchy
                                .groups
                                .iter()
                                .filter(|(_, group)| group.name == "Action editor")
                                .map(|(id, _)| *id)
                                .min()
                                .or_else(|| w.shapes.first().map(|shape| shape.id))
                        })
                        .flatten();
                    w.set_selection(selected.into_iter().collect(), cx);
                    w.view.zoom = 0.1;
                    w.view.pan = rovar_core::geometry::point(200., 200.);
                    cx.notify();
                })
                .unwrap();
            for zooming in [false, true] {
                let mut frames = Vec::new();
                for i in 0..16 {
                    handle
                        .update(&mut visual.cx, |w, _, cx| {
                            if zooming {
                                w.view.zoom_at(
                                    rovar_core::geometry::point(640., 400.),
                                    0.08 + i as f32 * 0.005,
                                );
                            } else {
                                w.view.pan.x += 2.;
                            }
                            cx.notify();
                        })
                        .unwrap();
                    let elapsed =
                        visual.update(|window, _| window.frame_diagnostics().unwrap().build_time);
                    if i > 1 {
                        frames.push(elapsed);
                    }
                }
                frames.sort_unstable();
                eprintln!(
                    "prototype focused={focused} {}: p50={:?} p95={:?}",
                    if zooming { "zoom" } else { "pan" },
                    frames[frames.len() / 2],
                    frames[frames.len() - 1]
                );
            }
        }
        handle
            .update(&mut visual.cx, |w, window, cx| {
                w.suspend(window, cx);
                window.remove_window();
            })
            .unwrap();
        visual.cx.run_until_parked();
        return;
    }
    for zoom in [0.25, 0.5, 1.] {
        handle
            .update(&mut visual.cx, |w, _, cx| {
                w.view.zoom = zoom;
                w.view.pan = rovar_core::geometry::point(0., 0.);
                let started = std::time::Instant::now();
                let order = w.canvas_layer_order();
                eprintln!("zoom={zoom} order={} {:?}", order.len(), started.elapsed());
                cx.notify();
            })
            .unwrap();
        let frame_time = |visual: &mut VisualTestContext| {
            visual.update(|window, _| window.frame_diagnostics().unwrap().build_time)
        };
        eprintln!("first draw={:?}", frame_time(&mut visual));
        let mut elapsed = std::time::Duration::ZERO;
        for _ in 0..5 {
            handle
                .update(&mut visual.cx, |w, _, cx| {
                    w.view.pan.x += 1.;
                    cx.notify();
                })
                .unwrap();
            elapsed += frame_time(&mut visual);
        }
        eprintln!("pan frame average={:?}", elapsed / 5);
        let mut elapsed = std::time::Duration::ZERO;
        for _ in 0..5 {
            handle
                .update(&mut visual.cx, |w, _, cx| {
                    w.view.zoom *= 1.01;
                    cx.notify();
                })
                .unwrap();
            elapsed += frame_time(&mut visual);
        }
        eprintln!("zoom frame average={:?}", elapsed / 5);
        let hover = handle
            .update(&mut visual.cx, |w, _, _| w.shapes.first().map(|s| s.id))
            .unwrap();
        let mut frames = Vec::new();
        for i in 0..40 {
            handle
                .update(&mut visual.cx, |w, _, cx| {
                    w.pick_hover = if i % 2 == 0 { hover } else { None };
                    cx.notify();
                })
                .unwrap();
            let elapsed = frame_time(&mut visual);
            if i >= 5 {
                frames.push(elapsed);
            }
        }
        frames.sort_unstable();
        eprintln!("hover frame: p50={:?} p95={:?}", frames[17], frames[33]);
    }
    let mut frames = Vec::new();
    for i in 0..120 {
        let phase = (i % 60) as f32 / 30.;
        let zoom = 0.08 * 10_f32.powf(if phase <= 1. { phase } else { 2. - phase });
        handle
            .update(&mut visual.cx, |w, _, cx| {
                w.view
                    .zoom_at(rovar_core::geometry::point(640., 400.), zoom);
                cx.notify();
            })
            .unwrap();
        frames.push(visual.update(|window, _| window.frame_diagnostics().unwrap().build_time));
    }
    frames.sort_unstable();
    eprintln!(
        "rapid zoom: p50={:?} p95={:?} max={:?}",
        frames[60], frames[114], frames[119]
    );
    handle
        .update(&mut visual.cx, |w, _, cx| {
            w.snapping.enabled = true;
            let ids = w
                .shapes
                .first()
                .map(|s| ("shape", s.id))
                .into_iter()
                .chain(w.texts.first().map(|t| ("text", t.id)))
                .chain(w.hierarchy.groups.keys().min().map(|id| ("group", *id)))
                .collect::<Vec<_>>();
            for (kind, id) in ids {
                let mut select = std::time::Duration::ZERO;
                let mut snapping = std::time::Duration::ZERO;
                for _ in 0..5 {
                    w.select(None, cx);
                    let started = std::time::Instant::now();
                    w.set_selection([id].into(), cx);
                    select += started.elapsed();
                    let started = std::time::Instant::now();
                    w.begin_snapping(GestureKind::SelectionMove);
                    snapping += started.elapsed();
                }
                eprintln!(
                    "select {kind}: sync={:?} snapping={:?}",
                    select / 5,
                    snapping / 5
                );
                if let Some(rect) = w.world_rect(id) {
                    let position = w.bounds.get().origin
                        + w.view.screen(crate::scene::rotation::center(rect)).map(px);
                    let started = std::time::Instant::now();
                    let hits = w.layers_at(position);
                    eprintln!("pick {kind}: hits={} {:?}", hits.len(), started.elapsed());
                }
            }
            w.snapping.clear();
            w.select(None, cx);
        })
        .unwrap();
    handle
        .update(&mut visual.cx, |w, window, cx| {
            w.suspend(window, cx);
            window.remove_window();
        })
        .unwrap();
    visual.cx.run_until_parked();
}

#[gpui::test]
fn canvas_culls_offscreen_artwork_but_preserves_edges_and_editing(cx: &mut TestAppContext) {
    let handle = open(cx);
    handle
        .update(cx, |this, window, cx| {
            this.view.zoom = 1.;
            this.view.pan = rovar_core::geometry::point(0., 0.);
            this.bounds.set(Bounds::new(
                point(px(0.), px(0.)),
                size(px(1280.), px(800.)),
            ));
            this.shapes.push(Shape::new(
                1,
                None,
                ShapeKind::Rectangle,
                Rect {
                    x: 10000.,
                    y: 10000.,
                    width: 50.,
                    height: 50.,
                },
            ));
            assert!(this.content_elements(window, cx).is_empty());
            this.shapes[0].layer.blend = crate::scene::blend::Mode::Multiply;
            assert!(
                this.content_elements(window, cx).is_empty(),
                "Offscreen blended artwork must not allocate an empty capture"
            );
            this.shapes[0].layer.blend = Default::default();
            this.view.pan = rovar_core::geometry::point(-10000., -10000.);
            assert_eq!(this.content_elements(window, cx).len(), 1);
            this.view.pan = rovar_core::geometry::point(0., 0.);
            let mut rotated = Shape::new(
                2,
                None,
                ShapeKind::Rectangle,
                Rect {
                    x: 1300.,
                    y: 200.,
                    width: 20.,
                    height: 200.,
                },
            );
            rotated.layer.rotation = 90.;
            this.shapes.push(rotated);
            let mut stroked = Shape::new(
                3,
                None,
                ShapeKind::Rectangle,
                Rect {
                    x: 1300.,
                    y: 400.,
                    width: 20.,
                    height: 20.,
                },
            );
            stroked.stroke.enabled = true;
            stroked.stroke.width = 100.;
            stroked.stroke.align = crate::scene::shape::StrokeAlign::Outside;
            this.shapes.push(stroked);
            assert_eq!(this.content_elements(window, cx).len(), 2);
            this.hierarchy.order = vec![2, 3, 1];
            this.hierarchy.effects.insert(
                1,
                vec![crate::scene::effects::Effect::BackgroundBlur {
                    enabled: true,
                    radius: 24.,
                }],
            );
            assert_eq!(
                this.content_elements(window, cx).len(),
                2,
                "Offscreen background filters must not capture visible artwork"
            );
            this.hierarchy.effects.remove(&1);
            this.hierarchy.order.clear();
            let text = this.make_text(
                4,
                None,
                Rect {
                    x: 10000.,
                    y: 0.,
                    width: 100.,
                    height: 50.,
                },
                window,
                cx,
            );
            this.texts.push(text);
            cx.notify();
        })
        .unwrap();
    let mut visual = VisualTestContext::from_window(handle.into(), cx);
    draw(&mut visual);
    assert!(visual.debug_bounds("text-box-4").is_some());
    handle
        .update(&mut visual.cx, |this, _, cx| {
            this.texts[0].editor.update(cx, |text, cx| {
                text.set_editing(false);
                cx.notify();
            });
        })
        .unwrap();
    draw(&mut visual);
    assert!(visual.debug_bounds("text-box-4").is_none());
}

#[gpui::test]
fn caret_movement_does_not_invalidate_layout_but_ime_preedit_does(cx: &mut TestAppContext) {
    use gpui::EntityInputHandler;

    let handle = open(cx);
    handle
        .update(cx, |this, window, cx| {
            this.add_artboard(
                Rect {
                    x: 0.,
                    y: 0.,
                    width: 600.,
                    height: 400.,
                },
                cx,
            );
            this.enable_auto_layout(window, cx);
            let board = this.boards[0].id;
            this.add_text(
                Some(board),
                Rect {
                    x: 200.,
                    y: 100.,
                    width: 300.,
                    height: 100.,
                },
                window,
                cx,
            );
        })
        .unwrap();
    let mut visual = VisualTestContext::from_window(handle.into(), cx);
    draw(&mut visual);
    visual.simulate_input("你好");
    draw(&mut visual);
    let reflows = handle
        .update(&mut visual.cx, |this, _, _| this.auto_layout.reflows)
        .unwrap();
    visual.simulate_keystrokes("left");
    draw(&mut visual);
    handle
        .update(&mut visual.cx, |this, window, cx| {
            assert_eq!(this.auto_layout.reflows, reflows);
            this.texts[0].editor.update(cx, |text, cx| {
                text.replace_and_mark_text_in_range(None, "ni", None, window, cx);
            });
        })
        .unwrap();
    draw(&mut visual);
    handle
        .update(&mut visual.cx, |this, _, _| {
            assert!(this.auto_layout.reflows > reflows);
        })
        .unwrap();
}

pub(super) fn open(cx: &mut TestAppContext) -> WindowHandle<Workspace> {
    cx.update(uic::init);
    let window = cx.open_window(size(px(1280.), px(800.)), |window, cx| {
        // Canvas gesture fixtures use the full editor area. Sidebar tests expand it explicitly.
        let mut workspace = Workspace::new(window, cx);
        workspace.sidebar.collapsed = true;
        workspace.snapping.enabled = false; // Geometry fixtures exercise unsnapped coordinates.
        workspace
    });
    cx.set_subtree_effects_supported(window.into(), true);
    window
        .update(cx, |_, window, _| window.activate_window())
        .unwrap();
    window
}

pub(super) fn draw(visual: &mut VisualTestContext) {
    visual.cx.run_until_parked();
    visual.update(|window, cx| window.draw(cx).clear());
    visual.cx.run_until_parked();
}

#[gpui::test]
fn canvas_tools_allow_pointer_anchored_wheel_zoom_and_pan(cx: &mut TestAppContext) {
    let window = open(cx);
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    let pointer = point(px(500.), px(350.));
    for tool in ["tool-hand", "add-rectangle", "tool-move"] {
        click(&mut visual, tool);
        let (zoom, anchor) = window
            .update(&mut visual.cx, |this, _, _| {
                let local = pointer - this.bounds.get().origin;
                (
                    this.view.zoom,
                    this.view
                        .world(point(f32::from(local.x), f32::from(local.y))),
                )
            })
            .unwrap();
        visual.simulate_event(gpui::ScrollWheelEvent {
            position: pointer,
            delta: gpui::ScrollDelta::Pixels(point(px(0.), px(100.))),
            modifiers: gpui::Modifiers {
                control: true,
                ..Default::default()
            },
            ..Default::default()
        });
        draw(&mut visual);
        let pan = window
            .update(&mut visual.cx, |this, _, _| {
                assert!(
                    (this.view.zoom - zoom * 0.4_f32.exp()).abs() < 0.001,
                    "{tool}"
                );
                let screen = this.view.screen(anchor);
                let local = pointer - this.bounds.get().origin;
                assert!((screen.x - f32::from(local.x)).abs() < 0.01);
                assert!((screen.y - f32::from(local.y)).abs() < 0.01);
                this.view.pan
            })
            .unwrap();
        visual.simulate_event(gpui::ScrollWheelEvent {
            position: pointer,
            delta: gpui::ScrollDelta::Pixels(point(px(15.), px(-30.))),
            ..Default::default()
        });
        draw(&mut visual);
        window
            .update(&mut visual.cx, |this, _, _| {
                assert_eq!(
                    this.view.pan,
                    pan + rovar_core::geometry::point(15., -30.),
                    "{tool}"
                );
                assert!((this.view.zoom - zoom * 0.4_f32.exp()).abs() < 0.001);
            })
            .unwrap();
    }
}

#[gpui::test]
fn high_zoom_keeps_pointer_anchor_and_grid_allows_object_selection(cx: &mut TestAppContext) {
    let window = open(cx);
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    create(&mut visual, "add-rectangle");
    let pointer = point(px(500.), px(350.));
    let (id, original, anchor) = window
        .update(&mut visual.cx, |this, _, _| {
            let shape = this.selected_shape().unwrap().clone();
            let local = pointer - this.bounds.get().origin;
            let local = point(f32::from(local.x), f32::from(local.y));
            this.view.zoom = 4.;
            this.view.pan = crate::scene::bezier::local(
                local - crate::scene::rotation::center(shape.rect) * this.view.zoom,
            );
            (shape.id, shape.rect, this.view.world(local))
        })
        .unwrap();
    draw(&mut visual);
    visual.simulate_event(gpui::ScrollWheelEvent {
        position: pointer,
        delta: gpui::ScrollDelta::Pixels(point(px(0.), px(1200.))),
        modifiers: gpui::Modifiers {
            control: true,
            ..Default::default()
        },
        ..Default::default()
    });
    draw(&mut visual);
    window
        .update(&mut visual.cx, |this, _, cx| {
            assert_eq!(this.view.zoom, 256.);
            let screen = this.view.screen(anchor);
            let local = pointer - this.bounds.get().origin;
            assert!((screen.x - f32::from(local.x)).abs() < 0.05);
            assert!((screen.y - f32::from(local.y)).abs() < 0.05);
            this.select(None, cx);
            assert!(this.selected_shape.is_none());
        })
        .unwrap();
    draw(&mut visual);
    visual.simulate_mouse_down(pointer, MouseButton::Left, Default::default());
    visual.simulate_mouse_up(pointer, MouseButton::Left, Default::default());
    window
        .update(&mut visual.cx, |this, _, _| {
            assert_eq!(this.selected_shape, Some(id));
            assert_eq!(this.selected_shape().unwrap().rect, original);
        })
        .unwrap();
    click(&mut visual, "inspector-zoom");
    click(&mut visual, "zoom-reset");
    window
        .update(&mut visual.cx, |this, _, _| assert_eq!(this.view.zoom, 1.))
        .unwrap();
}

pub(super) fn click(visual: &mut VisualTestContext, selector: &'static str) {
    draw(visual);
    if matches!(selector, "property-drag-5" | "property-drag-16") {
        reveal_paint_swatch(visual, selector);
    }
    // Paint controls now live in a swatch popover. Open it through the real trigger.
    if visual.debug_bounds(selector).is_none()
        && (matches!(
            selector,
            "fill-linear"
                | "fill-solid"
                | "property-7"
                | "property-8"
                | "property-12"
                | "property-13"
        ) || selector.starts_with("gradient-"))
    {
        let stroke = visual.update(|window, cx| {
            window
                .root::<Workspace>()
                .unwrap()
                .unwrap()
                .read(cx)
                .selected_shape
                .is_some()
                && window
                    .root::<Workspace>()
                    .unwrap()
                    .unwrap()
                    .read(cx)
                    .inspector
                    .stroke_editing
        });
        let swatch = if stroke {
            "property-drag-16"
        } else {
            "property-drag-5"
        };
        reveal_paint_swatch(visual, swatch);
        if visual.debug_bounds(swatch).is_none() {
            click(visual, if stroke { "shape-stroke" } else { "shape-fill" });
        }
        click(visual, swatch);
    }
    let mut bounds = visual.debug_bounds(selector);
    if bounds.is_none() && matches!(selector, "property-5" | "property-6") {
        bounds = visual.debug_bounds(if selector == "property-5" {
            "property-16"
        } else {
            "property-17"
        });
    }
    if bounds.is_none() {
        let group = match selector {
            "add-rectangle" | "add-ellipse" | "draw-line" | "draw-arrow" | "add-polygon"
            | "add-star" | "import-image" | "import-video" | "import-audio" => Some("shapes-menu"),
            "draw-bezier" | "draw-pen" => Some("pen-menu"),
            "tool-move" | "tool-hand" => Some("navigation-menu"),
            _ => None,
        };
        if let Some(group) = group {
            click(visual, group);
            bounds = visual.debug_bounds(match selector {
                "add-rectangle" => "option-add-rectangle",
                "add-ellipse" => "option-add-ellipse",
                "draw-line" => "option-draw-line",
                "draw-arrow" => "option-draw-arrow",
                "add-polygon" => "option-add-polygon",
                "add-star" => "option-add-star",
                "import-image" => "option-import-image",
                "import-video" => "option-import-video",
                "import-audio" => "option-import-audio",
                "draw-bezier" => "option-draw-bezier",
                "draw-pen" => "option-draw-pen",
                "tool-move" => "option-tool-move",
                "tool-hand" => "option-tool-hand",
                _ => unreachable!(),
            });
        }
    }
    let bounds = bounds.expect(selector);
    if let Some(panel) = visual.debug_bounds("color-panel")
        && !panel.contains(&bounds.center())
    {
        visual.simulate_keystrokes("escape");
        draw(visual);
    }
    visual.simulate_click(bounds.center(), Default::default());
    draw(visual);
}

fn reveal_paint_swatch(visual: &mut VisualTestContext, selector: &'static str) {
    if visual.debug_bounds("color-panel").is_some() {
        return;
    }
    let Some(panel) = visual.debug_bounds("properties-panel") else {
        return;
    };
    for _ in 0..12 {
        let delta = if let Some(bounds) = visual.debug_bounds(selector) {
            if bounds.center().y >= panel.top() + px(100.)
                && bounds.center().y <= panel.bottom() - px(24.)
            {
                return;
            }
            if bounds.center().y > panel.bottom() - px(24.) {
                -100.
            } else {
                100.
            }
        } else {
            -100.
        };
        visual.simulate_event(gpui::ScrollWheelEvent {
            position: panel.center(),
            delta: gpui::ScrollDelta::Pixels(point(px(0.), px(delta))),
            ..Default::default()
        });
        draw(visual);
    }
}

// Existing inspector/history tests use this helper to draw a predictable fixture.
// Tool activation remains a separate click; creation goes through real pointer events.
pub(super) fn create(visual: &mut VisualTestContext, selector: &'static str) {
    click(visual, selector);
    let (start, end) = visual.update(|window, cx| {
        window
            .root::<Workspace>()
            .unwrap()
            .unwrap()
            .update(cx, |this, cx| {
                let rect = if selector == "add-artboard" {
                    let x = this
                        .boards
                        .iter()
                        .map(|b| b.rect.x + b.rect.width + 80.)
                        .reduce(f32::max)
                        .unwrap_or(0.);
                    Rect {
                        x,
                        y: 0.,
                        width: 640.,
                        height: 480.,
                    }
                } else {
                    let board = this.selected_board();
                    let area = board.map_or(
                        Rect {
                            x: 0.,
                            y: 0.,
                            width: 640.,
                            height: 480.,
                        },
                        |b| b.rect,
                    );
                    let (width, height, count) = if selector == "add-text" {
                        (
                            320_f32.min(area.width),
                            120_f32.min(area.height),
                            this.texts
                                .iter()
                                .filter(|t| t.board == board.map(|b| b.id))
                                .count(),
                        )
                    } else {
                        (
                            200_f32.min(area.width),
                            160_f32.min(area.height),
                            this.shapes
                                .iter()
                                .filter(|s| s.board == board.map(|b| b.id))
                                .count(),
                        )
                    };
                    let offset = (count % 8) as f32 * 16.;
                    Rect {
                        x: area.x + (area.width - width) / 2. + offset,
                        y: area.y + (area.height - height) / 2. + offset,
                        width,
                        height,
                    }
                };
                if selector == "add-artboard" {
                    let size = this.bounds.get().size;
                    let width = f32::from(size.width);
                    let height = f32::from(size.height);
                    this.view.zoom = ((width - 96.) / rect.width)
                        .min((height - 120.) / rect.height)
                        .clamp(0.1, 1.);
                    this.view.pan = rovar_core::geometry::point(
                        width / 2. - (rect.x + rect.width / 2.) * this.view.zoom,
                        height / 2. - (rect.y + rect.height / 2.) * this.view.zoom,
                    );
                    cx.notify();
                }
                let screen = |p| {
                    let p = this.view.screen(p);
                    this.bounds.get().origin + point(px(p.x), px(p.y))
                };
                (
                    screen(point(rect.x, rect.y)),
                    screen(point(rect.x + rect.width, rect.y + rect.height)),
                )
            })
    });
    draw(visual);
    visual.simulate_mouse_down(start, MouseButton::Left, Default::default());
    visual.simulate_mouse_move(end, MouseButton::Left, Default::default());
    visual.simulate_mouse_up(end, MouseButton::Left, Default::default());
    draw(visual);
}

#[gpui::test]
fn selection_properties_and_gradient_keep_other_characters_unchanged(cx: &mut TestAppContext) {
    cx.update(uic::init);
    let window = cx.open_window(size(px(1280.), px(1200.)), |window, cx| {
        Workspace::new(window, cx)
    });
    window
        .update(cx, |_, window, _| window.activate_window())
        .unwrap();
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    click(&mut visual, "toggle-layers");
    create(&mut visual, "add-artboard");
    create(&mut visual, "add-text");
    visual.simulate_input("abcd");
    visual.simulate_keystrokes("secondary-home shift-right shift-right");
    draw(&mut visual);
    click(&mut visual, "property-7");
    visual.simulate_keystrokes("secondary-a 4 8");
    draw(&mut visual);
    click(&mut visual, "fill-linear");
    click(&mut visual, "gradient-add");
    click(&mut visual, "gradient-add");
    click(&mut visual, "property-5");
    visual.simulate_keystrokes("secondary-a f f 0 0 0 0");
    draw(&mut visual);
    window
        .update(&mut visual.cx, |this, window, cx| {
            let text = this.texts[0].editor.read(cx);
            assert!(text.has_style_selection());
            assert_eq!(text.style_range(), 0..2);
            assert_eq!(text.effective_style().size, 48.);
            assert_eq!(text.effective_style().fill_mode, FillMode::Linear);
            assert_eq!(text.effective_style().gradient.stops().len(), 4);
            assert_eq!(
                text.effective_style()
                    .editable_color(this.inspector.active_stop),
                rovar_core::paint::rgb(0xff0000)
            );
            assert_eq!(this.boards[0].fill_mode, FillMode::Solid);
            let focus = text.focus.clone();
            focus.focus(window, cx);
        })
        .unwrap();
    draw(&mut visual);
    visual.simulate_keystrokes("secondary-a");
    draw(&mut visual);
    window
        .update(&mut visual.cx, |this, _, cx| {
            let text = this.texts[0].editor.read(cx);
            assert!(text.mixed(TextProperty::Size));
            assert!(text.mixed(TextProperty::FillMode));
            assert_eq!(this.inspector.fields[7].read(cx).value().as_ref(), "");
            assert_eq!(text.content, "abcd");
        })
        .unwrap();
    visual.simulate_keystrokes("secondary-end shift-left shift-left");
    draw(&mut visual);
    window
        .update(&mut visual.cx, |this, _, cx| {
            let text = this.texts[0].editor.read(cx);
            assert_eq!(text.style_range(), 2..4);
            assert_eq!(text.effective_style().size, 24.);
            assert_eq!(text.effective_style().fill_mode, FillMode::Solid);
            assert_eq!(this.inspector.fields[7].read(cx).value().as_ref(), "24");
        })
        .unwrap();
    // Escape switches the target back to the entire box without flattening other properties.
    visual.simulate_keystrokes("escape");
    click(&mut visual, "property-10");
    visual.simulate_keystrokes("secondary-a 7 0 0");
    draw(&mut visual);
    window
        .update(&mut visual.cx, |this, _, cx| {
            let text = this.texts[0].editor.read(cx);
            assert!(!text.mixed(TextProperty::Weight));
            assert!(text.mixed(TextProperty::Size));
            assert_eq!(text.effective_style().weight, 700.);
            assert_eq!(this.texts[0].rect.width, 320.);
        })
        .unwrap();
}

#[gpui::test]
fn text_creation_typing_properties_and_escape_preserve_the_artboard(cx: &mut TestAppContext) {
    let window = open(cx);
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    click(&mut visual, "add-text");
    window
        .update(&mut visual.cx, |this, _, _| assert!(this.texts.is_empty()))
        .unwrap();
    create(&mut visual, "add-artboard");
    create(&mut visual, "add-text");
    visual.simulate_keystrokes("h e l l o space w o r l d enter a backspace");
    draw(&mut visual);
    window
        .update(&mut visual.cx, |this, window, cx| {
            assert_eq!(this.texts[0].editor.read(cx).content, "hello world\n");
            assert!(this.texts[0].editor.read(cx).focus.is_focused(window));
            assert!(!this.space_down);
            assert_eq!(this.boards.len(), 1);
            assert_eq!(this.texts[0].board, Some(1));
            assert_eq!(this.texts[0].rect.height, 120.);
        })
        .unwrap();
    click(&mut visual, "property-4");
    visual.simulate_keystrokes("secondary-a 1");
    click(&mut visual, "property-7");
    visual.simulate_keystrokes("secondary-a 4 8");
    click(&mut visual, "align-center");
    window
        .update(&mut visual.cx, |this, _, cx| {
            assert_eq!(this.texts[0].rect.height, 1.);
            assert_eq!(this.texts[0].editor.read(cx).effective_style().size, 48.);
            assert_eq!(
                this.texts[0].editor.read(cx).effective_style().align,
                rovar_core::text::TextAlign::Center
            );
            assert_eq!(this.texts[0].editor.read(cx).content, "hello world\n");
            assert_eq!(this.boards[0].rect.height, 480.);
        })
        .unwrap();
    click(&mut visual, "property-4");
    visual.simulate_keystrokes("secondary-a 1 2 0");
    draw(&mut visual);
    // Re-enter through the actual double-click event, then continue at the retained caret.
    let position = visual.debug_bounds("text-box-2").unwrap().center();
    visual.simulate_event(gpui::MouseDownEvent {
        position,
        button: MouseButton::Left,
        click_count: 2,
        modifiers: Default::default(),
        first_mouse: false,
    });
    draw(&mut visual);
    visual.simulate_keystrokes("b escape");
    draw(&mut visual);
    window
        .update(&mut visual.cx, |this, window, cx| {
            assert_eq!(this.texts[0].editor.read(cx).content, "hello world\nb");
            assert!(this.focus.is_focused(window));
            assert_eq!(this.selected_text, Some(2));
        })
        .unwrap();
    visual.simulate_keystrokes("delete");
    draw(&mut visual);
    window
        .update(&mut visual.cx, |this, _, _| {
            assert!(this.texts.is_empty());
            assert_eq!(this.boards.len(), 1);
        })
        .unwrap();
}

#[gpui::test]
fn text_resize_keeps_font_size_and_children_follow_board_without_clipping(cx: &mut TestAppContext) {
    let window = open(cx);
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    create(&mut visual, "add-artboard");
    create(&mut visual, "add-text");
    visual.simulate_input("第一行文字\n第二行文字");
    draw(&mut visual);
    let original = window
        .update(&mut visual.cx, |this, _, _| this.texts[0].rect)
        .unwrap();
    let start = visual.debug_bounds("text-handle-4").unwrap().center();
    let end = start + point(px(-45.), px(20.));
    visual.simulate_mouse_down(start, MouseButton::Left, Default::default());
    visual.simulate_mouse_move(end, MouseButton::Left, Default::default());
    visual.simulate_mouse_up(end, MouseButton::Left, Default::default());
    draw(&mut visual);
    window
        .update(&mut visual.cx, |this, _, cx| {
            assert!(
                (this.texts[0].rect.width - original.width + 45. / this.view.zoom).abs() < 0.01
            );
            assert_eq!(this.texts[0].editor.read(cx).effective_style().size, 24.);
            assert_eq!(
                this.texts[0].editor.read(cx).content,
                "第一行文字\n第二行文字"
            );
            // Leave the board's boundary, but stay within the editor viewport.
            this.texts[0].rect.x = -20.;
            cx.notify();
        })
        .unwrap();
    draw(&mut visual);
    let text_before = visual.debug_bounds("text-box-2").unwrap();
    let board_before = visual.debug_bounds("artboard-1").unwrap();
    assert!(text_before.left() < board_before.left());
    let grab = board_before.origin + point(px(10.), px(10.));
    visual.simulate_mouse_down(grab, MouseButton::Left, Default::default());
    visual.simulate_mouse_move(
        grab + point(px(30.), px(25.)),
        MouseButton::Left,
        Default::default(),
    );
    visual.simulate_mouse_up(
        grab + point(px(30.), px(25.)),
        MouseButton::Left,
        Default::default(),
    );
    draw(&mut visual);
    let after = visual.debug_bounds("text-box-2").unwrap();
    assert!((f32::from(after.left() - text_before.left()) - 30.).abs() < 0.01);
    assert!((f32::from(after.top() - text_before.top()) - 25.).abs() < 0.01);
    // The part outside the board can still be selected and moved.
    let outside = point(after.left() + px(1.), after.top() + px(20.));
    visual.simulate_click(outside, Default::default());
    draw(&mut visual);
    window
        .update(&mut visual.cx, |this, _, _| {
            assert_eq!(this.selected_text, Some(2))
        })
        .unwrap();
}

#[gpui::test]
fn text_selection_survives_zoom_and_multiple_text_boxes_keep_independent_content(
    cx: &mut TestAppContext,
) {
    let window = open(cx);
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    create(&mut visual, "add-artboard");
    create(&mut visual, "add-text");
    visual.simulate_input("first");
    visual.simulate_keystrokes("secondary-a");
    window
        .update(&mut visual.cx, |this, _, cx| {
            this.view
                .zoom_at(rovar_core::geometry::point(400., 300.), 0.75);
            cx.notify();
        })
        .unwrap();
    draw(&mut visual);
    visual.simulate_keystrokes("secondary-c");
    visual.update(|_, cx| assert_eq!(cx.read_from_clipboard().unwrap().text().unwrap(), "first"));
    create(&mut visual, "add-text");
    visual.simulate_input("second");
    draw(&mut visual);
    let bounds = visual.debug_bounds("text-box-3").unwrap();
    // Drag beyond the box, ending over the inspector; release must stop selection.
    let start = bounds.origin + point(px(1.), px(8.));
    visual.simulate_mouse_down(start, MouseButton::Left, Default::default());
    draw(&mut visual);
    let end = point(px(1200.), bounds.bottom() + px(20.));
    visual.simulate_mouse_move(end, MouseButton::Left, Default::default());
    visual.simulate_mouse_up(end, MouseButton::Left, Default::default());
    draw(&mut visual);
    visual.simulate_keystrokes("secondary-c");
    visual.update(|_, cx| assert_eq!(cx.read_from_clipboard().unwrap().text().unwrap(), "second"));
    window
        .update(&mut visual.cx, |this, _, cx| {
            assert_eq!(this.texts[0].editor.read(cx).content, "first");
            assert_eq!(this.texts[1].editor.read(cx).content, "second");
            assert!(this.gesture.is_none());
        })
        .unwrap();
}

#[gpui::test]
fn creation_and_property_editing_keep_boards_independent(cx: &mut TestAppContext) {
    let window = open(cx);
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    create(&mut visual, "add-artboard");
    click(&mut visual, "property-3");
    visual.simulate_keystrokes("secondary-a 3 2 0");
    draw(&mut visual);
    window
        .update(&mut visual.cx, |this, _, cx| {
            assert_eq!(this.boards.len(), 1);
            assert_eq!(this.boards[0].rect.width, 320.);
            assert_eq!(this.inspector.fields[3].read(cx).value().as_ref(), "320");
        })
        .unwrap();
    click(&mut visual, "property-6");
    visual.simulate_keystrokes("secondary-a 0");
    draw(&mut visual);
    create(&mut visual, "add-artboard");
    window
        .update(&mut visual.cx, |this, _, cx| {
            assert_eq!(this.boards.len(), 2);
            assert_eq!(this.boards[0].color.a, 1.);
            assert_eq!(this.boards[0].fill_opacity, 0.);
            assert_eq!(this.boards[0].rect.width, 320.);
            assert_eq!(this.boards[1].color.a, 1.);
            assert_eq!(this.boards[1].rect.width, 640.);
            assert_eq!(this.inspector.fields[6].read(cx).value().as_ref(), "100");
            assert_eq!(this.selected, Some(2));
        })
        .unwrap();
}

#[gpui::test]
fn resized_handle_uses_world_delta_and_escape_restores_original(cx: &mut TestAppContext) {
    let window = open(cx);
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    create(&mut visual, "add-artboard");
    let (original, zoom) = window
        .update(&mut visual.cx, |this, _, cx| {
            this.model.view.zoom_at(
                rovar_core::geometry::point(400., 350.),
                this.model.view.zoom * 0.5,
            );
            cx.notify();
            (this.boards[0].rect, this.view.zoom)
        })
        .unwrap();
    draw(&mut visual);
    let start = visual.debug_bounds("handle-4").unwrap().center();
    let end = start + point(px(40.), px(-20.));
    visual.simulate_mouse_down(start, MouseButton::Left, Default::default());
    draw(&mut visual);
    visual.simulate_mouse_move(end, MouseButton::Left, Default::default());
    draw(&mut visual);
    window
        .update(&mut visual.cx, |this, _, _| {
            assert!((this.boards[0].rect.width - original.width - 40. / zoom).abs() < 0.01);
            assert!((this.boards[0].rect.height - original.height + 20. / zoom).abs() < 0.01);
            assert_eq!(this.boards[0].rect.x, original.x);
            assert_eq!(this.boards[0].rect.y, original.y);
        })
        .unwrap();
    visual.simulate_keystrokes("escape");
    visual.simulate_mouse_up(end, MouseButton::Left, Default::default());
    draw(&mut visual);
    window
        .update(&mut visual.cx, |this, _, _| {
            assert_eq!(this.boards[0].rect, original);
            assert!(this.gesture.is_none());
        })
        .unwrap();
}

#[gpui::test]
fn artboard_edges_resize_away_from_midpoints_with_only_four_visible_corners(
    cx: &mut TestAppContext,
) {
    let window = open(cx);
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    create(&mut visual, "add-artboard");
    let original = Rect {
        x: 0.,
        y: 0.,
        width: 300.,
        height: 200.,
    };
    window
        .update(&mut visual.cx, |this, _, cx| {
            this.boards[0].rect = original;
            this.view.zoom = 1.5;
            this.view.pan = rovar_core::geometry::point(100., 80.);
            this.sync_fields(cx);
        })
        .unwrap();
    draw(&mut visual);
    for (index, selector) in [
        "board-corner-0",
        "board-corner-1",
        "board-corner-2",
        "board-corner-3",
        "board-corner-4",
        "board-corner-5",
        "board-corner-6",
        "board-corner-7",
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(visual.debug_bounds(selector).is_some(), index % 2 == 0);
    }
    for (selector, delta, expected) in [
        (
            "handle-1",
            point(0., -30.),
            Rect {
                y: -20.,
                height: 220.,
                ..original
            },
        ),
        (
            "handle-3",
            point(30., 0.),
            Rect {
                width: 320.,
                ..original
            },
        ),
        (
            "handle-5",
            point(0., 30.),
            Rect {
                height: 220.,
                ..original
            },
        ),
        (
            "handle-7",
            point(-30., 0.),
            Rect {
                x: -20.,
                width: 320.,
                ..original
            },
        ),
    ] {
        draw(&mut visual);
        let edge = visual.debug_bounds(selector).unwrap();
        let start = if delta.x == 0. {
            point(edge.left() + edge.size.width * 0.25, edge.center().y)
        } else {
            point(edge.center().x, edge.top() + edge.size.height * 0.25)
        };
        let end = start + point(px(delta.x), px(delta.y));
        visual.simulate_mouse_down(start, MouseButton::Left, Default::default());
        visual.simulate_mouse_move(end, MouseButton::Left, Default::default());
        visual.simulate_mouse_up(end, MouseButton::Left, Default::default());
        draw(&mut visual);
        window
            .update(&mut visual.cx, |this, window, cx| {
                assert_eq!(this.boards[0].rect, expected);
                this.replay_history(false, window, cx);
                assert_eq!(this.boards[0].rect, original);
            })
            .unwrap();
    }
}

#[gpui::test]
fn drag_releases_over_sidebar_and_updates_inspector(cx: &mut TestAppContext) {
    let window = open(cx);
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    create(&mut visual, "add-artboard");
    let start = visual.debug_bounds("artboard-1").unwrap().center();
    let (original, zoom) = window
        .update(&mut visual.cx, |this, _, _| {
            (this.boards[0].rect, this.view.zoom)
        })
        .unwrap();
    let end = point(px(1120.), start.y + px(30.));
    visual.simulate_mouse_down(start, MouseButton::Left, Default::default());
    draw(&mut visual);
    visual.simulate_mouse_move(end, MouseButton::Left, Default::default());
    draw(&mut visual);
    visual.simulate_mouse_up(end, MouseButton::Left, Default::default());
    draw(&mut visual);
    window
        .update(&mut visual.cx, |this, window, cx| {
            assert!(this.gesture.is_none());
            assert!(window.captured_hitbox().is_none());
            assert!(
                (this.boards[0].rect.x - original.x - f32::from(end.x - start.x) / zoom).abs()
                    < 0.01
            );
            assert_eq!(this.boards[0].rect.width, original.width);
            let shown = this.inspector.fields[1]
                .read(cx)
                .value()
                .parse::<f32>()
                .unwrap();
            assert!((shown - this.boards[0].rect.x).abs() < 0.01);
        })
        .unwrap();
}

#[gpui::test]
fn invalid_input_does_not_resize_and_normalizes_on_blur(cx: &mut TestAppContext) {
    let window = open(cx);
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    create(&mut visual, "add-artboard");
    click(&mut visual, "property-3");
    visual.simulate_keystrokes("secondary-a 0");
    draw(&mut visual);
    window
        .update(&mut visual.cx, |this, _, _| {
            assert_eq!(this.boards[0].rect.width, 640.);
            assert!(this.inspector.invalid[3]);
        })
        .unwrap();
    click(&mut visual, "property-4");
    window
        .update(&mut visual.cx, |this, _, cx| {
            assert_eq!(this.inspector.fields[3].read(cx).value().as_ref(), "640");
            assert!(!this.inspector.invalid[3]);
        })
        .unwrap();
}

#[gpui::test]
fn inspector_name_does_not_expand_to_fill_unused_panel_height(cx: &mut TestAppContext) {
    let window = open(cx);
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    create(&mut visual, "add-artboard");
    let name = visual.debug_bounds("property-0").unwrap();
    let x = visual.debug_bounds("property-1").unwrap();
    // The layout heading and alignment toolbar now sit between the name and position.
    assert!(
        x.origin.y - name.bottom() < px(100.),
        "name: {name:?}, x: {x:?}"
    );
    assert_eq!(name.size.height, px(30.));
}

#[gpui::test]
fn gradient_editor_targets_selected_stop_and_preserves_each_fill_mode(cx: &mut TestAppContext) {
    let window = open(cx);
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    visual.simulate_resize(size(px(1280.), px(1100.)));
    create(&mut visual, "add-artboard");
    click(&mut visual, "property-6");
    visual.simulate_keystrokes("secondary-a 5 0");
    draw(&mut visual);
    click(&mut visual, "fill-linear");
    click(&mut visual, "gradient-stop-1");
    click(&mut visual, "property-5");
    visual.simulate_keystrokes("secondary-a F F 0 0 0 0");
    draw(&mut visual);
    click(&mut visual, "property-6");
    visual.simulate_keystrokes("secondary-a 2 5");
    draw(&mut visual);
    click(&mut visual, "property-7");
    visual.simulate_keystrokes("secondary-a 4 5");
    draw(&mut visual);
    click(&mut visual, "property-8");
    visual.simulate_keystrokes("secondary-a 7 0");
    draw(&mut visual);
    window
        .update(&mut visual.cx, |this, _, _| {
            let board = &this.boards[0];
            assert_eq!(board.fill_mode, FillMode::Linear);
            assert_eq!(board.color.a, 1.);
            assert_eq!(board.fill_opacity, 0.5);
            let end = board.gradient.stop(1).unwrap();
            assert_eq!(end.color.r, 1.);
            assert_eq!(end.color.g, 0.);
            assert_eq!(end.color.a, 0.25);
            assert_eq!(end.position, 0.7);
            assert_eq!(board.gradient.angle, 45.);
        })
        .unwrap();
    click(&mut visual, "gradient-add");
    click(&mut visual, "property-8");
    visual.simulate_keystrokes("secondary-a 9 0");
    draw(&mut visual);
    let saved = window
        .update(&mut visual.cx, |this, _, cx| {
            assert_eq!(this.inspector.active_stop, 2);
            assert_eq!(this.boards[0].gradient.stops().last().unwrap().id, 2);
            assert_eq!(this.inspector.fields[8].read(cx).value().as_ref(), "90");
            this.boards[0].gradient.clone()
        })
        .unwrap();
    click(&mut visual, "fill-solid");
    window
        .update(&mut visual.cx, |this, _, cx| {
            assert_eq!(this.boards[0].fill_opacity, 0.5);
            assert_eq!(this.inspector.fields[5].read(cx).value().as_ref(), "FFFFFF");
        })
        .unwrap();
    click(&mut visual, "fill-linear");
    window
        .update(&mut visual.cx, |this, _, _| {
            assert_eq!(this.boards[0].gradient, saved);
        })
        .unwrap();
    click(&mut visual, "gradient-remove");
    window
        .update(&mut visual.cx, |this, _, _| {
            assert_eq!(this.boards[0].gradient.stops().len(), 2);
            assert!(
                this.boards[0]
                    .gradient
                    .stop(this.inspector.active_stop)
                    .is_some()
            );
        })
        .unwrap();
    create(&mut visual, "add-artboard");
    window
        .update(&mut visual.cx, |this, _, _| {
            assert_eq!(this.boards[1].fill_mode, FillMode::Solid);
            assert_eq!(this.boards[1].color.a, 1.);
            assert_eq!(this.boards[0].gradient.angle, 45.);
        })
        .unwrap();
}

#[gpui::test]
fn vertical_alignment_targets_selection_and_supports_mixed_state_and_undo(cx: &mut TestAppContext) {
    use crate::scene::text::VerticalAlign;
    let window = open(cx);
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    visual.simulate_resize(size(px(1280.), px(1200.)));
    create(&mut visual, "add-artboard");
    create(&mut visual, "add-text");
    visual.simulate_input("AB");
    visual.simulate_keystrokes("secondary-home shift-right");
    click(&mut visual, "property-7");
    visual.simulate_keystrokes("secondary-a 7 2");
    window
        .update(&mut visual.cx, |this, window, cx| {
            this.texts[0]
                .editor
                .read(cx)
                .focus
                .clone()
                .focus(window, cx);
        })
        .unwrap();
    draw(&mut visual);
    visual.simulate_keystrokes("secondary-end shift-left");
    click(&mut visual, "vertical-top");
    window
        .update(&mut visual.cx, |this, _, cx| {
            let editor = this.texts[0].editor.read(cx);
            assert_eq!(editor.style_range(), 1..2);
            assert_eq!(editor.effective_style().vertical_align, VerticalAlign::Top);
            assert_eq!(editor.effective_style().size, 24.);
        })
        .unwrap();
    click(&mut visual, "vertical-bottom");
    visual.simulate_keystrokes("secondary-z");
    draw(&mut visual);
    window
        .update(&mut visual.cx, |this, _, cx| {
            assert_eq!(
                this.texts[0]
                    .editor
                    .read(cx)
                    .effective_style()
                    .vertical_align,
                VerticalAlign::Top
            );
        })
        .unwrap();
    visual.simulate_keystrokes("secondary-shift-z secondary-a");
    draw(&mut visual);
    window
        .update(&mut visual.cx, |this, _, cx| {
            let editor = this.texts[0].editor.read(cx);
            assert!(editor.mixed(TextProperty::VerticalAlign));
            assert!(editor.mixed(TextProperty::Size));
        })
        .unwrap();
    // Whole-box alignment changes only this property, preserving the mixed sizes.
    visual.simulate_keystrokes("escape");
    click(&mut visual, "vertical-center");
    window
        .update(&mut visual.cx, |this, _, cx| {
            let editor = this.texts[0].editor.read(cx);
            assert!(!editor.mixed(TextProperty::VerticalAlign));
            assert!(editor.mixed(TextProperty::Size));
            assert_eq!(
                editor.effective_style().vertical_align,
                VerticalAlign::Center
            );
            assert_eq!(editor.content, "AB");
        })
        .unwrap();
}
