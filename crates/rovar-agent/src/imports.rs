use crate::{
    editor::{Import, Media, Prepared},
    protocol::{
        Error, Result,
        import::{ImageSource, Source, SvgSource},
    },
};
use base64::Engine as _;
use rovar_core::shape::ShapeKind;
use rovar_export::Backend;
use std::path::PathBuf;

pub const MAX_DATA_BYTES: usize = 16 * 1024 * 1024;

pub enum Input {
    Path(PathBuf),
    Data { name: PathBuf, bytes: Vec<u8> },
}

fn data(name: &str, bytes: Vec<u8>) -> Result<Input> {
    if bytes.is_empty() || bytes.len() > MAX_DATA_BYTES {
        return Err(Error::invalid("Import data must contain 1 byte to 16 MiB"));
    }
    Ok(Input::Data {
        name: name.into(),
        bytes,
    })
}

fn decode(source: Source) -> Result<Input> {
    match source {
        Source::Image {
            source: ImageSource::Path { path },
        }
        | Source::Svg {
            source: SvgSource::Path { path },
            ..
        }
        | Source::Video { path }
        | Source::Audio { path } => {
            let path = PathBuf::from(path);
            if !path.is_absolute() || solor_io::open_regular_file(&path).is_err() {
                return Err(Error::invalid(
                    "Import path must name an existing absolute local file",
                ));
            }
            Ok(Input::Path(path))
        }
        Source::Image {
            source: ImageSource::Data { base64 },
        } => {
            if base64.len() > MAX_DATA_BYTES.div_ceil(3) * 4 {
                return Err(Error::new("LIMIT_REACHED", "Image data exceeds 16 MiB"));
            }
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(base64)
                .map_err(|_| Error::invalid("Image data must be standard base64"))?;
            let format = image::guess_format(&bytes)
                .map_err(|error| Error::new("IMPORT_FAILED", error.to_string()))?;
            data(&format!("image.{}", format.extensions_str()[0]), bytes)
        }
        Source::Svg {
            source: SvgSource::Data { svg },
            ..
        } => data("image.svg", svg.into_bytes()),
    }
}

pub async fn prepare<B: Backend<Content: Media>>(
    sources: Vec<(usize, Source)>,
    load: impl AsyncFn(Input) -> anyhow::Result<Import<B>>,
) -> Result<Prepared<B>> {
    let mut assets = Prepared::<B>::new();
    for (index, source) in sources {
        let kind = match source {
            Source::Image { .. } => ShapeKind::Image,
            Source::Svg { .. } => ShapeKind::Svg,
            Source::Video { .. } => ShapeKind::Video,
            Source::Audio { .. } => ShapeKind::Audio,
        };
        let editable = matches!(source, Source::Svg { editable: true, .. });
        let result = async {
            let input = solor_io::run_blocking(move || decode(source))
                .await
                .map_err(|e| Error::new("IMPORT_FAILED", e.to_string()))??;
            let mut imported = load(input)
                .await
                .map_err(|e| Error::new("IMPORT_FAILED", e.to_string()))?;
            let asset = &imported.asset;
            if asset.kind() != kind || asset.content().is_none() {
                return Err(Error::invalid(
                    "File content does not match the requested import type",
                ));
            }
            if editable {
                if let Some(Err(reason)) = asset.content().and_then(Media::svg_editability) {
                    return Err(Error::new("SVG_NOT_EDITABLE", reason));
                }
                if imported.nodes.is_empty() {
                    return Err(Error::new("SVG_NOT_EDITABLE", "SVG has no editable paths"));
                }
            } else {
                imported.nodes = Default::default();
            }
            Ok(imported)
        }
        .await;
        assets.insert(
            index,
            result.map_err(|mut error| {
                error.operation = Some(index);
                error
            })?,
        );
    }
    Ok(assets)
}
