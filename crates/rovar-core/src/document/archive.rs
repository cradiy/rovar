use super::{Document, Index, METADATA_LIMIT, Media, Page, PageIndex, manifest, objects};
use crate::{
    asset::{AssetSource, FileAsset},
    paint::ColorStyle,
};
use anyhow::{Context, Result, ensure};
use rovar_format::Reader;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::sync::Arc;

/// An opaque cover can predate the current artwork. Include the live document
/// blocks so a regenerated transparent preview is shared only by this snapshot.
pub fn preview_cache_name(snapshot: &Reader) -> Option<String> {
    snapshot.entry("preview")?;
    let mut digest = Sha256::new();
    for (key, block) in snapshot.entries() {
        digest.update(key.len().to_le_bytes());
        digest.update(key.as_bytes());
        digest.update(block.hash);
    }
    Some(format!(
        "{}-transparent.png",
        hex::encode(digest.finalize())
    ))
}

pub struct Loaded<A> {
    pub json: Vec<u8>,
    pub needs_upgrade: bool,
    pub assets: BTreeMap<String, A>,
}

impl<S, C> Loaded<Arc<FileAsset<S, C>>> {
    pub fn sources(&self) -> Vec<AssetSource<S>> {
        self.assets
            .values()
            .map(|asset| asset.source_info())
            .collect()
    }
}

impl<A: Clone> Loaded<A> {
    pub fn into_document(self) -> Result<Document<A>> {
        let mut document = Document::<A>::decode(&self.json)?;
        for page in document
            .pages
            .iter_mut()
            .chain(document.components.values_mut().map(|c| &mut c.page))
        {
            page.bind_assets(&self.assets)?;
        }
        Ok(document)
    }
}

impl<A: Clone> Page<A> {
    /// Load one saved page and its media handles for offscreen rendering. Other
    /// pages and component definitions are not needed to draw the saved layers.
    pub fn read_preview(
        reader: &Reader,
        id: &str,
        defer: impl FnMut(&Media, &str, rovar_format::BlockHandle) -> A,
    ) -> Result<Self> {
        let (mut document, media) = match manifest::<serde::de::IgnoredAny>(reader)? {
            Index::Pages(info) => {
                ensure!(info.pages.iter().any(|p| p == id), "Unknown page");
                let prefix = format!("page/{id}");
                let index: PageIndex =
                    serde_json::from_slice(&reader.read(&prefix, METADATA_LIMIT)?)?;
                ensure!(index.id == id, "Page index differs from document");
                let page = read_page(reader, &format!("{prefix}/"), index, info.schema < 3)?;
                (Document::single(page), info.media)
            }
            Index::Single(info) => {
                ensure!(info.id == id, "Unknown page");
                let archive = Archive::read(reader)?;
                (archive.document, archive.media)
            }
        };
        let assets = media_handles(reader, &document, &media, defer)?;
        let mut page = document.pages.pop().context("Missing page")?;
        page.bind_assets(&assets)?;
        Ok(page)
    }

    /// Restore file-backed paints and media on one decoded page.
    pub fn bind_assets(&mut self, assets: &BTreeMap<String, A>) -> Result<()> {
        for fill in self
            .boards
            .iter_mut()
            .flat_map(|b| &mut b.fill_layers)
            .chain(self.shapes.iter_mut().flat_map(|s| &mut s.fill_layers))
        {
            if let Some(hash) = &fill.image_hash {
                fill.image_fill.asset =
                    Some(assets.get(hash).context("Missing paint image")?.clone());
            }
        }
        for use_ in &self.assets {
            let asset = assets.get(&use_.hash).context("Missing asset")?.clone();
            if use_.fill {
                if let Some(board) = self.boards.iter_mut().find(|b| b.id == use_.object) {
                    board.image_fill.asset = Some(asset);
                } else if let Some(shape) = self.shapes.iter_mut().find(|s| s.id == use_.object) {
                    shape.image_fill.asset = Some(asset);
                }
            } else if let Some(shape) = self.shapes.iter_mut().find(|s| s.id == use_.object) {
                shape.asset = Some(asset);
            }
        }
        for paint in self.action_paints_mut() {
            if let Some(hash) = &paint.image_hash {
                paint.image.asset = Some(assets.get(hash).context("Missing action image")?.clone());
            }
        }
        Ok(())
    }
}

fn read_page<A: Clone>(
    reader: &Reader,
    prefix: &str,
    info: PageIndex,
    legacy: bool,
) -> Result<Page<A>> {
    let mut page = Page {
        id: info.id,
        name: info.name,
        next_id: info.next_id,
        boards: objects(reader, prefix, "board", &info.boards)?,
        shapes: objects(reader, prefix, "shape", &info.shapes)?,
        texts: objects(reader, prefix, "text", &info.texts)?,
        hierarchy: serde_json::from_slice(
            &reader.read(&format!("{prefix}hierarchy"), METADATA_LIMIT)?,
        )?,
        assets: info.assets,
    };
    ensure!(
        page.boards.iter().map(|x| x.id).eq(info.boards)
            && page.shapes.iter().map(|x| x.id).eq(info.shapes)
            && page.texts.iter().map(|x| x.id).eq(info.texts),
        "Object index differs from page"
    );
    if legacy {
        page.upgrade_node_ids();
    }
    page.validate()?;
    Ok(page)
}

struct Archive<A> {
    document: Document<A>,
    media: BTreeMap<String, Media>,
    needs_upgrade: bool,
}

impl<A: Clone> Archive<A> {
    fn read(reader: &Reader) -> Result<Self> {
        let index = manifest::<ColorStyle>(reader)?;
        let needs_upgrade = match &index {
            Index::Single(_) => true,
            Index::Pages(info) => info.schema < 3 || info.previous_cover.is_some(),
        };
        let media;
        let document = match index {
            Index::Pages(info) => {
                media = info.media;
                let mut pages = Vec::with_capacity(info.pages.len());
                for id in info.pages {
                    let index: PageIndex = serde_json::from_slice(
                        &reader.read(&format!("page/{id}"), METADATA_LIMIT)?,
                    )?;
                    ensure!(index.id == id, "Page index differs from document");
                    pages.push(read_page(
                        reader,
                        &format!("page/{id}/"),
                        index,
                        info.schema < 3,
                    )?);
                }
                let mut components = BTreeMap::new();
                for id in info.components {
                    ensure!(uuid::Uuid::parse_str(&id).is_ok(), "Invalid component ID");
                    let mut definition: crate::components::Definition<Page<A>> =
                        serde_json::from_slice(
                            &reader.read(&format!("component/{id}"), METADATA_LIMIT)?,
                        )?;
                    if info.schema < 3 {
                        definition.page.upgrade_node_ids();
                    }
                    ensure!(
                        components.insert(id, definition).is_none(),
                        "Duplicate component ID"
                    );
                }
                Document {
                    id: info.id,
                    colors: info.colors,
                    pages,
                    components,
                    component_sets: info.component_sets,
                }
            }
            Index::Single(info) => {
                media = info.media;
                ensure!(info.schema == 1, "Invalid single-page schema");
                let page = read_page(
                    reader,
                    "",
                    PageIndex {
                        id: info.id.clone(),
                        name: "Page 1".into(),
                        next_id: info.next_id,
                        boards: info.boards,
                        shapes: info.shapes,
                        texts: info.texts,
                        assets: info.assets,
                    },
                    true,
                )?;
                Document {
                    id: info.id,
                    colors: Default::default(),
                    pages: vec![page],
                    components: Default::default(),
                    component_sets: Default::default(),
                }
            }
        };
        document.validate()?;
        Ok(Self {
            document,
            media,
            needs_upgrade,
        })
    }
}
impl<A: Clone> Document<A> {
    pub fn read(reader: &Reader) -> Result<Self> {
        Ok(Archive::read(reader)?.document)
    }
}

pub(super) fn decode_hash(value: &str) -> Result<[u8; 32]> {
    ensure!(value.len() == 64 && value.is_ascii(), "Invalid media hash");
    let mut digest = [0; 32];
    for (i, byte) in digest.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&value[i * 2..i * 2 + 2], 16)?;
    }
    Ok(digest)
}

impl<A: Clone> Loaded<A> {
    pub fn read(
        reader: &Reader,
        defer: impl FnMut(&Media, &str, rovar_format::BlockHandle) -> A,
    ) -> Result<Self> {
        let Archive {
            document,
            media,
            needs_upgrade,
        } = Archive::<A>::read(reader)?;
        let json = serde_json::to_vec(&document)?;
        let assets = media_handles(reader, &document, &media, defer)?;
        Ok(Self {
            json,
            assets,
            needs_upgrade,
        })
    }
}

fn media_handles<A: Clone>(
    reader: &Reader,
    document: &Document<A>,
    media: &BTreeMap<String, Media>,
    mut defer: impl FnMut(&Media, &str, rovar_format::BlockHandle) -> A,
) -> Result<BTreeMap<String, A>> {
    let mut assets = BTreeMap::new();
    for hash in document.asset_hashes() {
        if assets.contains_key(hash) {
            continue;
        }
        let meta = media.get(hash).context("Missing media metadata")?;
        ensure!(meta.size.iter().all(|v| *v > 0), "Invalid media dimensions");
        let block = reader.block(&format!("media/{hash}"))?;
        ensure!(
            block.info.kind == "media" && block.info.hash == decode_hash(hash)?,
            "Invalid media block"
        );
        assets.insert(hash.to_owned(), defer(meta, hash, block));
    }
    Ok(assets)
}
