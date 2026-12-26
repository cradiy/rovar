use crate::{geometry::Rect, layer::LayerState, text::StyledText};
use anyhow::{Context, Result, ensure};
use rovar_format::Reader;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Text<S> {
    #[serde(default, skip_serializing_if = "uuid::Uuid::is_nil")]
    pub uid: uuid::Uuid,
    pub id: usize,
    pub board: Option<usize>,
    pub rect: Rect,
    pub layer: LayerState,
    pub content: String,
    pub styles: StyledText<S>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct AssetUse {
    pub object: usize,
    pub fill: bool,
    pub hash: String,
}
pub type Sets = BTreeMap<String, ComponentSet>;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ComponentSet {
    pub name: String,
    pub variants: BTreeMap<String, String>,
}
pub const METADATA_LIMIT: u64 = 64 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields, bound(deserialize = "Color: Deserialize<'de>"))]
pub struct Manifest<Color> {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub colors: BTreeMap<String, Color>,
    pub schema: u32,
    pub id: String,
    #[serde(default, skip_serializing, rename = "cover")]
    pub previous_cover: Option<String>,
    pub pages: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub components: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub component_sets: Sets,
    pub media: BTreeMap<String, Media>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PageIndex {
    pub id: String,
    pub name: String,
    pub next_id: usize,
    pub boards: Vec<usize>,
    pub shapes: Vec<usize>,
    pub texts: Vec<usize>,
    pub assets: Vec<AssetUse>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SinglePageManifest {
    pub schema: u32,
    pub id: String,
    pub next_id: usize,
    pub boards: Vec<usize>,
    pub shapes: Vec<usize>,
    pub texts: Vec<usize>,
    pub assets: Vec<AssetUse>,
    pub media: BTreeMap<String, Media>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Media {
    pub name: String,
    pub size: [u32; 2],
}

pub enum Index<Color> {
    Pages(Manifest<Color>),
    Single(SinglePageManifest),
}
impl<Color> Index<Color> {
    pub fn id(&self) -> &str {
        match self {
            Self::Pages(info) => &info.id,
            Self::Single(info) => &info.id,
        }
    }
    pub fn media(&self) -> &BTreeMap<String, Media> {
        match self {
            Self::Pages(info) => &info.media,
            Self::Single(info) => &info.media,
        }
    }
}

pub fn manifest<Color: serde::de::DeserializeOwned>(reader: &Reader) -> Result<Index<Color>> {
    let value: serde_json::Value =
        serde_json::from_slice(&reader.read("document", METADATA_LIMIT)?)?;
    let schema = value
        .get("schema")
        .and_then(|v| v.as_u64())
        .context("Missing document schema")?;
    let index = match schema {
        1 => Index::Single(serde_json::from_value(value)?),
        2 | 3 => Index::Pages(serde_json::from_value(value)?),
        _ => anyhow::bail!("Unsupported Rovar document schema: {schema}"),
    };
    ensure!(
        uuid::Uuid::parse_str(index.id()).is_ok(),
        "Invalid document ID"
    );
    Ok(index)
}
pub fn objects<T: serde::de::DeserializeOwned>(
    reader: &Reader,
    prefix: &str,
    kind: &str,
    ids: &[usize],
) -> Result<Vec<T>> {
    ids.iter()
        .map(|id| {
            Ok(serde_json::from_slice(
                &reader.read(&format!("{prefix}{kind}/{id}"), METADATA_LIMIT)?,
            )?)
        })
        .collect()
}
