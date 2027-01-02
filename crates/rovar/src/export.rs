mod text;
mod write;
pub use write::preview;

use crate::{
    app::{App, Studio},
    canvas,
    document::Canvas,
    media::{self, Picture, Source},
    ui::icons,
};
use anyhow::{Context as _, Result};
use base64::Engine as _;
use rovar_core::{
    asset::{self, AssetSource},
    export::Format,
    shape::ShapeKind,
    text::layout::TextFragment,
};
use rovar_export::{Backend, Glyphs, Output};
use rovar_i18n::{message, t};
use solor::{Context, ImageAsset, Instant, TextShaper};
use solor_widgets::MenuItem;

pub struct Host;
pub type Job = rovar_export::Job<Host>;

#[cfg(any(unix, windows))]
pub fn capture(
    page: rovar_core::document::Page<crate::document::Asset>,
    id: usize,
    shaper: &TextShaper,
) -> Result<Job> {
    rovar_export::Snapshot::<Host>::new(page)
        .jobs([id].into(), |t| text::fragments(shaper, t))?
        .into_iter()
        .next()
        .context("Empty capture")
}

pub fn jobs(s: &Studio, shaper: &TextShaper, quick: Option<Format>) -> Result<Vec<Job>> {
    let e = s.editor().context(t("export-empty-selection"))?;
    let page = e.resolved_page(canvas::measure(shaper))?;
    let snapshot = rovar_export::Snapshot::<Host>::new(page);
    let layout = |t: &rovar_core::document::Text| text::fragments(shaper, t);
    let selection = e.selection_ids();
    if let Some(format) = quick {
        let mut jobs = snapshot.jobs(selection, layout)?;
        for job in &mut jobs {
            job.preset.format = format;
        }
        Ok(jobs)
    } else {
        snapshot.configured_jobs(selection, layout)
    }
}

pub fn start(app: App, cx: &mut Context<'_>, quick: Option<Format>) -> Result<()> {
    cx.focus(app.focus)?;
    cx.set(app.menu, None)?;
    let shaper = cx.text_shaper();
    let Some(tab) = cx.read(app.state)?.tab().filter(|t| !t.exporting) else {
        return Ok(());
    };
    let path = tab.file.path.clone();
    let jobs = match jobs(cx.read(app.state)?, &shaper, quick) {
        Ok(jobs) => jobs,
        Err(error) => return cx.set(app.error, error.to_string()),
    };
    cx.update_in_place(app.state, |s| {
        if let Some(tab) = s.tab_at_mut(&path) {
            tab.exporting = true;
            tab.exported = None;
        }
    })?;
    cx.spawn(move |cx| async move {
        let result = write::save(jobs).await;
        let now = Instant::now();
        cx.update_in_place(app.state, |s| {
            s.finish_export(&path);
            if let Ok(Some(count)) = result
                && let Some(tab) = s.tab_at_mut(&path)
            {
                tab.exported = Some((now, count));
            }
        })?;
        match result {
            Err(error) => cx.set(
                app.error,
                message("export-failed", &[("error", format!("{error:#}"))]),
            )?,
            Ok(Some(_)) => {
                solor_io::sleep(std::time::Duration::from_secs(4)).await?;
                cx.update_in_place(app.state, |s| {
                    if let Some(tab) = s.tab_at_mut(&path)
                        && tab.exported.is_some_and(|(time, _)| time == now)
                    {
                        tab.exported = None;
                    }
                })?;
            }
            Ok(None) => {}
        }
        Ok(())
    })
    .detach();
    Ok(())
}

pub fn menu(app: App, e: &Canvas) -> MenuItem {
    let disabled = |s: &Studio| {
        s.tab().is_none_or(|t| t.exporting)
            || s.editor().is_none_or(|e| e.selection_ids().is_empty())
    };
    let ids = e.selection_ids();
    let media = !ids.is_empty()
        && e.shapes
            .iter()
            .filter(|shape| shape.kind.is_playable() && ids.contains(&shape.id))
            .count()
            == ids.len();
    let export = move |cx: &mut Context<'_>| start(app, cx, Some(Format::Png));
    if media {
        return MenuItem::action(t("export-video"), export)
            .icon(icons::DOWNLOAD)
            .disabled(app.state.map(disabled));
    }
    MenuItem::submenu(
        t("export-selection"),
        vec![
            MenuItem::action("PNG", export)
                .icon(icons::DOWNLOAD)
                .disabled(app.state.map(disabled)),
            MenuItem::action("SVG", move |cx| start(app, cx, Some(Format::Svg)))
                .icon(icons::DOWNLOAD)
                .disabled(app.state.map(disabled)),
        ],
    )
}

impl Backend for Host {
    type Source = Source;
    type Content = Picture;
    type Options = resvg::usvg::Options<'static>;
    type Run = text::Run;

    fn image_uri(source: &AssetSource<Source>, output: Output) -> Result<String> {
        let raw = source.path.bytes()?;
        if asset::kind(source.name.as_ref()) == ShapeKind::Svg {
            let svg = media::parse_svg(&raw)?.to_string(&Default::default());
            // Keep text in the nested image for the browser's font resolver.
            #[cfg(target_family = "wasm")]
            let svg = if media::svg_text(&raw) {
                raw.as_ref()
            } else {
                svg.as_bytes()
            };
            return Ok(format!(
                "data:image/svg+xml;base64,{}",
                base64::engine::general_purpose::STANDARD.encode(svg)
            ));
        }
        let bitmap = ImageAsset::from_bytes(&raw)?;
        let size = bitmap.dimensions();
        let mut rgba = bitmap.pixels().as_flattened().to_vec();
        media::unpremultiply(&mut rgba);
        output.bitmap_uri(size.width, size.height, rgba)
    }

    fn glyphs(fragment: &TextFragment<Self::Run>) -> Result<Glyphs<'_>> {
        #[cfg(target_family = "wasm")]
        {
            let family = &*fragment.style.family;
            Ok(Glyphs::Text {
                family: if family == rovar_core::text::SYSTEM_FONT {
                    "system-ui, sans-serif".into()
                } else {
                    family.to_owned()
                },
                text: &fragment.text,
            })
        }
        #[cfg(not(target_family = "wasm"))]
        text::outline(fragment).map(Glyphs::Path)
    }

    fn options(_: bool) -> Result<Self::Options> {
        let mut options = Self::Options::default();
        options.image_href_resolver.resolve_string = Box::new(|_, _| None);
        Ok(options)
    }

    fn render(
        svg: &str,
        size: [u32; 2],
        scale: f32,
        vector: bool,
        options: &Self::Options,
    ) -> Result<Vec<u8>> {
        rovar_svg::render(svg, size, scale, false, vector, options).map_err(anyhow::Error::msg)
    }
}
