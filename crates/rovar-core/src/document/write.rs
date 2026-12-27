use super::{Document, METADATA_LIMIT, Manifest, Media, Page, PageIndex, archive::decode_hash};
use crate::asset::AssetSource;
use anyhow::{Result, ensure};
use rovar_format::Writer;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Read,
};

impl<A: Clone> Document<A> {
    /// Commit a validated snapshot and return its encoded cover for the preview cache.
    pub fn write_archive<S, R: Read>(
        writer: &mut Writer,
        json: &[u8],
        expected: Option<&[u8]>,
        sources: &[AssetSource<S>],
        open: impl FnMut(&S) -> Result<R>,
        preview: impl FnOnce(&Page<A>) -> Option<Vec<u8>>,
    ) -> Result<Option<Vec<u8>>> {
        let document = Self::decode(json)?;
        if let Some(expected) = expected {
            let previous = Self::read(writer.committed())?;
            ensure!(
                serde_json::to_vec(&previous)? == expected,
                "The file changed outside this tab. Export your changes separately"
            );
            ensure!(
                previous.id == document.id,
                "A different document now exists at this location"
            );
        } else {
            ensure!(!writer.contains("document"), "Document already exists");
        }
        let mut keys = BTreeSet::from(["document".to_owned()]);
        // Component metadata survives document edits.
        if writer.contains("component") {
            keys.insert("component".into());
        }
        let media = write_media(writer, &document, sources, open, &mut keys)?;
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
        let png = if cover.boards.is_empty() && cover.shapes.is_empty() && cover.texts.is_empty() {
            None
        } else {
            preview(cover)
        };
        if let Some(bytes) = &png {
            writer.put_bytes("preview", "png", bytes)?;
            keys.insert("preview".into());
        }
        writer.retain(&keys);
        writer.commit()?;
        Ok(png)
    }
}

fn write_media<A: Clone, S, R: Read>(
    writer: &mut Writer,
    document: &Document<A>,
    sources: &[AssetSource<S>],
    mut open: impl FnMut(&S) -> Result<R>,
    keys: &mut BTreeSet<String>,
) -> Result<BTreeMap<String, Media>> {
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
            let mut input = open(&source.path)?;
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
            writer.put(&key, "media", open(&source.path)?, Some(digest))?;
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

    Ok(media)
}

fn put_json(writer: &mut Writer, key: &str, kind: &str, value: &impl Serialize) -> Result<()> {
    let bytes = serde_json::to_vec(value)?;
    ensure!(
        bytes.len() as u64 <= METADATA_LIMIT,
        "Metadata block is too large: {key}"
    );
    writer.put_bytes(key, kind, &bytes)
}
