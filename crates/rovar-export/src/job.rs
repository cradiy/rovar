use crate::{Backend, Output, Page, Scene};
use anyhow::{Context, Result, ensure};
use rovar_core::{
    asset::AssetSource,
    export::{Format, Preset},
    geometry::Rect,
    text::layout::TextFragment,
};
use std::{collections::BTreeMap, sync::Arc};
pub struct Job<B: Backend> {
    pub preset: Preset,
    pub original: Option<AssetSource<B::Source>>,
    pub name: String,
    pub json: Arc<Vec<u8>>,
    pub assets: Arc<Vec<AssetSource<B::Source>>>,
    pub order: Vec<usize>,
    pub bounds: Rect,
    pub clips: BTreeMap<usize, Rect>,
    pub text: BTreeMap<usize, Vec<TextFragment<B::Run>>>,
}

impl<B: Backend> Job<B> {
    pub(super) fn with_preset(&self, preset: Preset) -> Self {
        Self {
            preset,
            original: self.original.clone(),
            name: self.name.clone(),
            json: self.json.clone(),
            assets: self.assets.clone(),
            order: self.order.clone(),
            bounds: self.bounds,
            clips: self.clips.clone(),
            text: self.text.clone(),
        }
    }

    pub fn extension(&self, format: Format) -> Result<String> {
        match &self.original {
            Some(source) => std::path::Path::new(&source.name)
                .extension()
                .and_then(|ext| ext.to_str())
                .filter(|ext| !ext.is_empty())
                .map(|ext| ext.to_ascii_lowercase())
                .context("Missing video format"),
            None => Ok(format.extension().into()),
        }
    }
    pub fn output_name(&self, format: Format) -> Result<String> {
        let extension = self.extension(format)?;
        let name = filename(&self.name);
        let stem = if self.original.is_some()
            && std::path::Path::new(&name)
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case(&extension))
        {
            std::path::Path::new(&name)
                .file_stem()
                .unwrap()
                .to_string_lossy()
                .into_owned()
        } else {
            name
        };
        Ok(format!(
            "{}.{}",
            filename(&format!("{stem}{}", self.preset.suffix)),
            extension
        ))
    }

    pub fn svg(&self) -> Result<String> {
        self.svg_at_scale(1.)
    }

    fn svg_at_scale(&self, scale: f32) -> Result<String> {
        let document = Page::<B>::decode(&self.json)?;
        ensure!(
            !document
                .shapes
                .iter()
                .any(|shape| self.order.contains(&shape.id)
                    && shape.kind == rovar_core::shape::ShapeKind::Video),
            "{}",
            rovar_i18n::t("export-video-unsupported")
        );
        Scene::<B> {
            document: &document,
            assets: &self.assets,
            order: &self.order,
            bounds: self.bounds,
            clips: &self.clips,
            text: &self.text,
        }
        .svg(Output::Export, scale)
    }
    pub fn preview(&self) -> Result<Vec<u8>> {
        let scale = (320. / self.bounds.width.max(self.bounds.height).max(1.)).min(1.);
        let size = [
            (self.bounds.width * scale).ceil().max(1.) as u32,
            (self.bounds.height * scale).ceil().max(1.) as u32,
        ];
        let options = B::options(!self.text.is_empty())?;
        B::render(&self.svg_at_scale(scale)?, size, scale, false, &options)
    }

    pub fn render(&self, format: Format, scale: u32, options: &B::Options) -> Result<Vec<u8>> {
        if format == Format::Svg {
            let svg = self.svg()?;
            return B::render(&svg, [0, 0], 1., true, options);
        }
        let (width, height) = (
            (self.bounds.width * scale as f32).ceil(),
            (self.bounds.height * scale as f32).ceil(),
        );
        ensure!(
            scale > 0 && width <= 16384. && height <= 16384. && width * height <= 64_000_000.,
            "{}",
            rovar_i18n::t("export-size-limit")
        );
        let svg = self.svg_at_scale(scale as f32)?;
        B::render(
            &svg,
            [width as u32, height as u32],
            scale as f32,
            false,
            options,
        )
    }
}

pub fn numbered_filename(name: &str, suffix: usize) -> String {
    if suffix == 0 {
        return name.to_owned();
    }
    if let Some((stem, extension)) = name.rsplit_once('.') {
        format!("{stem} ({suffix}).{extension}")
    } else {
        format!("{name} ({suffix})")
    }
}

fn filename(name: &str) -> String {
    let clean = rovar_core::export::sanitize_name(name);
    let clean = clean.trim().trim_matches('.');
    if clean.is_empty() {
        "Export".into()
    } else {
        clean.into()
    }
}
