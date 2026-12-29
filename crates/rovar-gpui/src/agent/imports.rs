use crate::{
    asset::{AssetContent, FileAsset},
    render::svg::Host,
};
use rovar_agent::imports::Input;
use rovar_core::asset::Import;
use std::io::Write;

pub(crate) type Prepared = rovar_agent::editor::Prepared<Host>;

#[cfg(test)]
pub(crate) fn prepare(
    sources: Vec<(usize, super::protocol::import::Source)>,
) -> super::protocol::Result<Prepared> {
    pollster::block_on(rovar_agent::imports::prepare::<Host>(sources, load))
}

pub(crate) async fn load(input: Input) -> anyhow::Result<rovar_agent::editor::Import<Host>> {
    solor_io::run_blocking(move || {
        let asset = match input {
            Input::Path(path) => FileAsset::load(path)?,
            Input::Data { bytes, name } => {
                let mut file = rovar_storage::tempfile::Builder::new()
                    .suffix(&format!(".{}", name.extension().unwrap().to_string_lossy()))
                    .tempfile()?;
                file.write_all(&bytes)?;
                file.flush()?;
                FileAsset::from_cached(
                    name,
                    crate::asset::Source::file(file.into_temp_path()),
                    rovar_core::asset::content_hash(&bytes),
                )?
            }
        };
        let mut imported = Import::material(asset);
        if let Some(AssetContent::Svg(svg)) = imported.asset.content() {
            imported.size = svg.size;
            imported.nodes = svg.editable.clone().unwrap_or_default();
        }
        Ok(imported)
    })
    .await?
}
