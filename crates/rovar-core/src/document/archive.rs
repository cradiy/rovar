use super::{Document, Index, METADATA_LIMIT, Media, Page, PageIndex, manifest, objects};
use crate::{
    asset::{AssetSource, FileAsset},
    paint::ColorStyle,
};
use anyhow::{Context, Result, ensure};
use rovar_format::Reader;
use std::collections::BTreeMap;
use std::sync::Arc;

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
            for fill in page
                .boards
                .iter_mut()
                .flat_map(|b| &mut b.fill_layers)
                .chain(page.shapes.iter_mut().flat_map(|s| &mut s.fill_layers))
            {
                if let Some(hash) = &fill.image_hash {
                    fill.image_fill.asset = Some(
                        self.assets
                            .get(hash)
                            .context("Missing paint image")?
                            .clone(),
                    );
                }
            }
            for use_ in &page.assets {
                let asset = self
                    .assets
                    .get(&use_.hash)
                    .ok_or_else(|| anyhow::anyhow!("Missing asset"))?
                    .clone();
                if use_.fill {
                    if let Some(board) = page.boards.iter_mut().find(|b| b.id == use_.object) {
                        board.image_fill.asset = Some(asset);
                    } else if let Some(shape) = page.shapes.iter_mut().find(|s| s.id == use_.object)
                    {
                        shape.image_fill.asset = Some(asset);
                    }
                } else if let Some(shape) = page.shapes.iter_mut().find(|s| s.id == use_.object) {
                    shape.asset = Some(asset);
                }
            }
            for interaction in page.hierarchy.interactions.values_mut() {
                for action in [&mut interaction.click, &mut interaction.hover]
                    .into_iter()
                    .flatten()
                    .flat_map(|action| action.steps_mut())
                {
                    if let crate::presentation::Action::SetProperty { property, .. } = action
                        && let Some(paint) = property.paint_mut()
                        && let Some(hash) = &paint.image_hash
                    {
                        paint.image.asset = Some(
                            self.assets
                                .get(hash)
                                .ok_or_else(|| anyhow::anyhow!("Missing action image"))?
                                .clone(),
                        );
                    }
                }
            }
        }
        Ok(document)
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
        mut defer: impl FnMut(&Media, &str, rovar_format::BlockHandle) -> A,
    ) -> Result<Self> {
        let Archive {
            document,
            media,
            needs_upgrade,
        } = Archive::<A>::read(reader)?;
        let json = serde_json::to_vec(&document)?;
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
        Ok(Self {
            json,
            assets,
            needs_upgrade,
        })
    }
}
