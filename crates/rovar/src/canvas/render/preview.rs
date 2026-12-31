use super::{Asset, Canvas, Frame, Scene, State, Surface, Viewport, point, typography};
use crate::media::Images;
use anyhow::{Context, Result};
use rovar_core::{
    document::{Document, Page},
    geometry::{center, union},
};
use solor::{
    Render, Styled, Ui, component, div,
    platform::{ViewRenderer, WindowBackground},
    raster::{DeviceSize, RasterScale},
};
use solor_render_cpu::CpuRenderer;
use std::{
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
};

const WIDTH: u32 = 560;
const HEIGHT: u32 = 336;
pub(crate) const COVER_PADDING: f32 = 0.06;

/// Share the decoded page, images and scene index across all visible cards.
pub fn board_previews(
    page: Page<Asset>,
    ids: &BTreeSet<usize>,
) -> Result<BTreeMap<usize, solor::ImageAsset>> {
    let (_, editor) = Canvas::open_document(Document::single(page));
    let editor = Rc::new(editor);
    let images = Rc::new(Images::default());
    let cache = Rc::new(typography::Cache::default());
    let mut result = BTreeMap::new();
    for &id in ids {
        let Some(rect) = editor.world_rect(id) else {
            continue;
        };
        let editor = editor.clone();
        let images = images.clone();
        let cache = cache.clone();
        let size = DeviceSize {
            width: 256,
            height: 152,
        };
        let (w, h) = (size.width as f32, size.height as f32);
        let zoom = (w / rect.width.max(1.)).min(h / rect.height.max(1.));
        let view = Viewport {
            zoom,
            pan: point(w * 0.5, h * 0.5) - center(rect) * zoom,
        };
        let mut scroll = State::default();
        scroll.active = true;
        scroll.refresh(&editor, Some([id, id]));
        let content = component(move |_| {
            div().w_full().h_full().paint(move |cx| {
                let media = Surface {
                    images: &images,
                    playback: None,
                    colors: crate::ui::Palette::new(true),
                };
                super::present(cx, &editor, Some(id), view, &scroll, &cache, media)
            })
        });
        let pixels = rasterize(content, size.at_unit_scale())?;
        let image = solor::ImageAsset::from_premultiplied_rgba8(size.width, size.height, pixels)?;
        result.insert(id, image);
    }
    Ok(result)
}

/// Render the persisted cover on the save worker, without editor chrome or canvas color.
pub fn render(cover: &Page<Asset>, assets: &BTreeMap<String, Asset>) -> Result<Vec<u8>> {
    let mut page = cover.clone();
    page.bind_assets(assets)?;
    let (_, mut editor) = Canvas::open_document(Document::single(page));
    let index = editor.scene_index();
    let bounds = index
        .included
        .iter()
        .filter_map(|&id| editor.indexed_world_bounds(id, &index))
        .reduce(union)
        .context("No visible layers")?;
    let (w, h) = (WIDTH as f32, HEIGHT as f32);
    let pad = (bounds.width.max(bounds.height) * COVER_PADDING).max(4.);
    let zoom = (w / (bounds.width + 2. * pad)).min(h / (bounds.height + 2. * pad));
    editor.view = Viewport {
        zoom,
        pan: point(w * 0.5, h * 0.5) - center(bounds) * zoom,
    };
    let size = DeviceSize {
        width: WIDTH,
        height: HEIGHT,
    }
    .at_unit_scale();
    let content = component(move |_| {
        div().w_full().h_full().paint(move |cx| {
            let scroll = State::default();
            let mut frame = Frame {
                editor: &editor,
                index: &index,
                view: editor.view,
                clip: super::screen(cx.size),
                scroll: &scroll,
                typing: None,
                selected_text: None,
                vector: None,
                crop: None,
                paragraphs: &typography::Cache::default(),
                media: Surface {
                    images: &Images::default(),
                    playback: None,
                    colors: crate::ui::Palette::new(true),
                },
            };
            let scene = Scene {
                index: &index,
                root: None,
                viewport: editor.view.visible_rect(w, h),
                scroll: &scroll,
            };
            let items = editor.render_canvas(scene, [], &mut frame);
            frame.draw_all(cx, items)
        })
    });
    let pixels = rasterize(content, size)?;
    crate::media::encode_png(pixels, WIDTH, HEIGHT)
}

pub(crate) fn rasterize(content: impl Render, size: solor::layout::Size) -> Result<Vec<u8>> {
    let mut ui = Ui::new();
    let view = ui.mount(content)?;
    ui.layout(view, size)?;
    let frame = ui.record_frame(view)?;
    ui.unmount(view)?;
    let mut cpu = CpuRenderer::from(WindowBackground::Transparent);
    let frame = cpu.render(frame, size, RasterScale::ONE, false)?;
    Ok(frame.rgba.to_vec())
}
