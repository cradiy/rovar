use super::{Asset, Canvas, Frame, Images, Scene, State, Viewport, point, typography};
use anyhow::{Context, Result};
use image::{ExtendedColorType, ImageEncoder, codecs::png::PngEncoder};
use rovar_core::{
    document::{Document, Page},
    geometry::{center, union},
};
use solor::{
    Styled, Ui, component, div,
    platform::{ViewRenderer, WindowBackground},
    raster::{DeviceSize, RasterScale},
};
use solor_render_cpu::CpuRenderer;
use std::collections::BTreeMap;

const WIDTH: u32 = 560;
const HEIGHT: u32 = 336;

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
    let pad = (bounds.width.max(bounds.height) * 0.06).max(4.);
    let zoom = (w / (bounds.width + 2. * pad)).min(h / (bounds.height + 2. * pad));
    editor.view = Viewport {
        zoom,
        pan: point(w * 0.5, h * 0.5) - center(bounds) * zoom,
    };
    let mut ui = Ui::new();
    let size = DeviceSize {
        width: WIDTH,
        height: HEIGHT,
    }
    .at_unit_scale();
    let view = ui.mount(component(move |_| {
        div().w_full().h_full().paint(move |cx| {
            let scroll = State::default();
            let mut frame = Frame {
                editor: &editor,
                index: &index,
                view: editor.view,
                scroll: &scroll,
                typing: None,
                paragraphs: &typography::Cache::default(),
                images: &Images::default(),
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
    }))?;
    ui.layout(view, size)?;
    let mut cpu = CpuRenderer::from(WindowBackground::Transparent);
    let frame = cpu.render(ui.record_frame(view)?, size, RasterScale::ONE, false)?;
    let mut pixels = frame.rgba.to_vec();
    // The CPU renderer emits premultiplied RGBA. PNG stores unassociated alpha.
    for pixel in pixels.as_chunks_mut::<4>().0 {
        let alpha = u16::from(pixel[3]);
        if (1..255).contains(&alpha) {
            for channel in &mut pixel[..3] {
                *channel = ((255 * u16::from(*channel) + alpha / 2) / alpha).min(255) as u8;
            }
        }
    }
    let mut bytes = Vec::new();
    PngEncoder::new(&mut bytes).write_image(&pixels, WIDTH, HEIGHT, ExtendedColorType::Rgba8)?;
    Ok(bytes)
}
