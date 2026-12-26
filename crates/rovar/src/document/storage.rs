use super::*;
use rovar_format::{Reader, Writer};
use std::io::Read;

use crate::scene::color_styles::ColorStyle;
use rovar_core::document::{Index, METADATA_LIMIT, Manifest, Media, PageIndex, decode_hash};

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
    let document = Document::decode(json)?;
    if !rovar_storage::exists(path) {
        ensure!(
            expected.is_empty(),
            "The document was removed from its save location"
        );
        return save_as(path, json, sources, text_system);
    }
    let mut writer = Writer::open(path)?;
    let previous = Document::read(&writer.snapshot())?;
    ensure!(
        serde_json::to_vec(&previous)? == expected,
        "The file changed outside this tab. Export your changes separately"
    );
    ensure!(
        previous.id == document.id,
        "A different document now exists at this location"
    );
    write_document(&mut writer, &document, sources, text_system)?;
    // Reclaim superseded blocks only when there is substantial garbage.
    if let Err(error) = writer.compact_if_needed(path, 4 * 1024 * 1024) {
        log::warn!("Document saved; container compaction deferred: {error:#}");
    }
    Ok(())
}

fn write_document(
    writer: &mut Writer,
    document: &Document,
    sources: &[AssetSource],
    text_system: &Arc<gpui::TextSystem>,
) -> Result<()> {
    let mut keys = BTreeSet::from(["document".to_owned()]);
    // Component metadata survives document edits.
    if writer.contains("component") {
        keys.insert("component".into());
    }
    let mut media = BTreeMap::new();
    let used: BTreeSet<_> = document.asset_hashes().collect();
    for source in sources {
        let digest: [u8; 32] = decode_hash(&source.hash)?;
        ensure!(
            source.size.iter().all(|v| *v > 0),
            "Invalid media dimensions"
        );
        // Validate supplied sources even if a caller accidentally passes an unused one.
        if !used.contains(source.hash.as_str()) {
            let mut input = source.path.open()?;
            let mut hash = Sha256::new();
            let mut buffer = vec![0; 1024 * 1024];
            loop {
                match input.read(&mut buffer) {
                    Ok(0) => break,
                    Ok(count) => hash.update(&buffer[..count]),
                    Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(error) => return Err(error.into()),
                }
            }
            ensure!(hash.finalize()[..] == digest, "Asset changed during save");
            continue;
        }
        let key = format!("media/{}", source.hash);
        keys.insert(key.clone());
        if !writer.contains(&key) {
            writer.put(&key, "media", source.path.open()?, Some(digest))?;
        }
        media.insert(
            source.hash.clone(),
            Media {
                name: source.name.clone(),
                size: source.size,
            },
        );
    }
    ensure!(
        used.iter().all(|hash| media.contains_key(*hash)),
        "Missing media source"
    );
    let info = Manifest {
        colors: document.colors.clone(),
        schema: 3,
        id: document.id.clone(),
        previous_cover: None,
        pages: document.pages.iter().map(|page| page.id.clone()).collect(),
        components: document.components.keys().cloned().collect(),
        component_sets: document.component_sets.clone(),
        media,
    };
    put_json(writer, "document", "document", &info)?;
    for (id, definition) in &document.components {
        let key = format!("component/{id}");
        put_json(writer, &key, "json", definition)?;
        keys.insert(key);
    }
    for page in &document.pages {
        let key = format!("page/{}", page.id);
        let index = PageIndex {
            id: page.id.clone(),
            name: page.name.clone(),
            next_id: page.next_id,
            boards: page.boards.iter().map(|x| x.id).collect(),
            shapes: page.shapes.iter().map(|x| x.id).collect(),
            texts: page.texts.iter().map(|x| x.id).collect(),
            assets: page.assets.clone(),
        };
        put_json(writer, &key, "page", &index)?;
        keys.insert(key.clone());
        let hierarchy = format!("{key}/hierarchy");
        put_json(writer, &hierarchy, "json", &page.hierarchy)?;
        keys.insert(hierarchy);
        macro_rules! objects {
            ($items:expr, $kind:literal) => {
                for item in $items {
                    let key = format!("{}/{}/{}", key, $kind, item.id);
                    put_json(writer, &key, "json", item)?;
                    keys.insert(key);
                }
            };
        }
        objects!(&page.boards, "board");
        objects!(&page.shapes, "shape");
        objects!(&page.texts, "text");
    }
    let cover = document.first_page();
    if !(cover.boards.is_empty() && cover.shapes.is_empty() && cover.texts.is_empty()) {
        match preview::render(cover, sources, text_system) {
            Ok(png) => {
                writer.put_bytes("preview", "png", &png)?;
                keys.insert("preview".into());
            }
            Err(error) => log::warn!("Could not render document preview: {error:#}"),
        }
    }
    writer.retain(&keys);
    writer.commit()?;
    Ok(())
}

fn put_json(writer: &mut Writer, key: &str, kind: &str, value: &impl Serialize) -> Result<()> {
    let bytes = serde_json::to_vec(value)?;
    ensure!(
        bytes.len() as u64 <= METADATA_LIMIT,
        "Metadata block is too large: {key}"
    );
    writer.put_bytes(key, kind, &bytes)
}

pub(crate) fn cache_preview(path: &Path, directory: &Path) -> Result<Option<String>> {
    let reader = Reader::open(path)?;
    if reader.entry("preview").is_none() {
        return Ok(None);
    }
    let png = reader.read("preview", METADATA_LIMIT)?;
    let name = format!("{}.png", hex::encode(Sha256::digest(&png)));
    rovar_storage::fs::create_dir_all(directory)?;
    let path = directory.join(&name);
    if !rovar_storage::exists(&path) {
        rovar_storage::fs::write(path, png)?;
    }
    Ok(Some(name))
}

pub(crate) fn save_as(
    path: &Path,
    json: &[u8],
    sources: &[AssetSource],
    text_system: &Arc<gpui::TextSystem>,
) -> Result<()> {
    let document = Document::decode(json)?;
    let directory = path.parent().context("Invalid save location")?;
    let temporary = rovar_storage::tempfile::Builder::new()
        .suffix(".rovar")
        .tempfile_in(directory)?
        .into_temp_path();
    let mut writer = Writer::create(&temporary)?;
    write_document(&mut writer, &document, sources, text_system)?;
    drop(writer);
    rovar_storage::fs::rename(&temporary, path)?;
    rovar_format::sync_parent(path)?;
    Ok(())
}

pub(crate) fn load(path: &Path) -> Result<Loaded> {
    #[cfg(not(target_family = "wasm"))]
    let reader = Reader::from_file(solor_io::open_regular_file(path)?.0)?;
    #[cfg(target_family = "wasm")]
    let reader = Reader::open(path)?;
    Loaded::read(&reader, |meta, hash, block| {
        let source = crate::asset::Source::block(block, &meta.name);
        crate::asset::FileAsset::deferred(
            meta.name.clone().into(),
            source,
            hash.to_owned(),
            meta.size,
        )
    })
}
