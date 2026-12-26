use super::*;
use rovar_format::{Reader, Writer};

use crate::scene::color_styles::ColorStyle;
use rovar_core::document::{Index, METADATA_LIMIT};

fn manifest(reader: &Reader) -> Result<Index<ColorStyle>> {
    rovar_core::document::manifest(reader)
}

pub(crate) fn read_id(reader: &Reader) -> Result<String> {
    Ok(manifest(reader)?.id().to_owned())
}

pub(crate) fn save(
    path: &Path,
    json: &[u8],
    sources: &[AssetSource],
    expected: &[u8],
    text_system: &Arc<gpui::TextSystem>,
) -> Result<()> {
    if !rovar_storage::exists(path) {
        ensure!(
            expected.is_empty(),
            "The document was removed from its save location"
        );
        return save_as(path, json, sources, text_system);
    }
    let mut writer = Writer::open(path)?;
    write_document(&mut writer, json, Some(expected), sources, text_system)?;
    // Reclaim superseded blocks only when there is substantial garbage.
    if let Err(error) = writer.compact_if_needed(path, 4 * 1024 * 1024) {
        log::warn!("Document saved; container compaction deferred: {error:#}");
    }
    Ok(())
}

fn write_document(
    writer: &mut Writer,
    json: &[u8],
    expected: Option<&[u8]>,
    sources: &[AssetSource],
    text_system: &Arc<gpui::TextSystem>,
) -> Result<()> {
    Document::write_archive(
        writer,
        json,
        expected,
        sources,
        crate::asset::Source::open,
        |cover| {
            preview::render(cover, sources, text_system)
                .inspect_err(|error| log::warn!("Could not render document preview: {error:#}"))
                .ok()
        },
    )
}

pub(super) fn cache_preview(
    reader: &Reader,
    directory: &Path,
) -> Result<Option<(String, Vec<u8>)>> {
    if reader.entry("preview").is_none() {
        return Ok(None);
    }
    let png = reader.read("preview", METADATA_LIMIT)?;
    let name = format!("{}.png", hex::encode(Sha256::digest(&png)));
    rovar_storage::fs::create_dir_all(directory)?;
    let path = directory.join(&name);
    if !rovar_storage::exists(&path) {
        rovar_storage::fs::write(path, &png)?;
    }
    Ok(Some((name, png)))
}

pub(crate) fn save_as(
    path: &Path,
    json: &[u8],
    sources: &[AssetSource],
    text_system: &Arc<gpui::TextSystem>,
) -> Result<()> {
    let directory = path.parent().context("Invalid save location")?;
    let temporary = rovar_storage::tempfile::Builder::new()
        .suffix(".rovar")
        .tempfile_in(directory)?
        .into_temp_path();
    let mut writer = Writer::create(&temporary)?;
    write_document(&mut writer, json, None, sources, text_system)?;
    drop(writer);
    rovar_storage::fs::rename(&temporary, path)?;
    rovar_format::sync_parent(path)?;
    Ok(())
}

pub(crate) fn open_reader(path: &Path) -> Result<Reader> {
    #[cfg(not(target_family = "wasm"))]
    let reader = Reader::from_file(solor_io::open_regular_file(path)?.0)?;
    #[cfg(target_family = "wasm")]
    let reader = Reader::open(path)?;
    Ok(reader)
}

pub(crate) fn load(path: &Path) -> Result<Loaded> {
    load_snapshot(&open_reader(path)?)
}

pub(crate) fn load_snapshot(reader: &Reader) -> Result<Loaded> {
    Loaded::read(reader, |meta, hash, block| {
        let source = crate::asset::Source::block(block, &meta.name);
        crate::asset::FileAsset::deferred(
            meta.name.clone().into(),
            source,
            hash.to_owned(),
            meta.size,
        )
    })
}
