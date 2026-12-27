mod archive;
pub use archive::{Loaded, preview_cache_name};
pub mod identity;
pub mod merge;
mod snapshot;
mod validation;
mod write;
use crate::{geometry::Rect, layer::LayerState, text::StyledText};
use anyhow::{Context, Result, ensure};
use rovar_format::Reader;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Text {
    #[serde(default, skip_serializing_if = "uuid::Uuid::is_nil")]
    pub uid: uuid::Uuid,
    pub id: usize,
    pub board: Option<usize>,
    pub rect: Rect,
    pub layer: LayerState,
    pub content: String,
    pub styles: StyledText,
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

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(bound(serialize = "", deserialize = ""))]
pub struct Page<A> {
    pub id: String,
    pub name: String,
    pub boards: Vec<crate::shape::Artboard<A>>,
    pub shapes: Vec<crate::shape::Shape<A>>,
    pub texts: Vec<Text>,
    pub hierarchy: crate::layer::Hierarchy<A>,
    pub next_id: usize,
    pub assets: Vec<AssetUse>,
}

impl<A: Clone> Page<A> {
    pub fn extra_fills(&self) -> impl Iterator<Item = &crate::paint::Fill<A>> {
        self.boards
            .iter()
            .flat_map(|b| &b.fill_layers)
            .chain(self.shapes.iter().flat_map(|s| &s.fill_layers))
    }
    pub fn media(&self) -> impl Iterator<Item = &A> {
        self.boards
            .iter()
            .filter_map(|b| b.image_fill.asset.as_ref())
            .chain(self.shapes.iter().flat_map(|s| {
                [s.asset.as_ref(), s.image_fill.asset.as_ref()]
                    .into_iter()
                    .flatten()
            }))
            .chain(self.action_images())
            .chain(
                self.extra_fills()
                    .filter_map(|f| f.image_fill.asset.as_ref()),
            )
    }

    pub(crate) fn action_paints_mut(
        &mut self,
    ) -> impl Iterator<Item = &mut crate::presentation::paint::Paint<A>> {
        self.hierarchy
            .interactions
            .values_mut()
            .flat_map(|i| [i.click.as_mut(), i.hover.as_mut()].into_iter().flatten())
            .flat_map(|action| action.steps_mut())
            .filter_map(|action| match action {
                crate::presentation::Action::SetProperty { property, .. } => property.paint_mut(),
                _ => None,
            })
    }

    pub fn action_images(&self) -> impl Iterator<Item = &A> {
        self.hierarchy
            .interactions
            .values()
            .flat_map(|i| [i.click.as_ref(), i.hover.as_ref()].into_iter().flatten())
            .flat_map(|action| action.steps())
            .filter_map(|action| {
                if let crate::presentation::Action::SetProperty { property, .. } = action {
                    property.paint()?.image.asset.as_ref()
                } else {
                    None
                }
            })
    }
    pub fn empty(name: String) -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            name,
            boards: Vec::new(),
            shapes: Vec::new(),
            texts: Vec::new(),
            hierarchy: Default::default(),
            next_id: 1,
            assets: Vec::new(),
        }
    }
    pub fn parent(&self, id: usize) -> Option<usize> {
        self.hierarchy
            .parents
            .get(&id)
            .copied()
            .or_else(|| self.board(id))
    }
    pub fn board(&self, id: usize) -> Option<usize> {
        self.shapes
            .iter()
            .find(|x| x.id == id)
            .and_then(|x| x.board)
            .or_else(|| self.texts.iter().find(|x| x.id == id).and_then(|x| x.board))
            .or_else(|| self.hierarchy.groups.get(&id).and_then(|x| x.board))
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(bound(serialize = "", deserialize = ""))]
pub struct Document<A> {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub colors: crate::paint::Palette,
    pub id: String,
    pub pages: Vec<Page<A>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub components: BTreeMap<String, crate::components::Definition<Page<A>>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub component_sets: Sets,
}

impl<A: Clone> Document<A> {
    pub fn single(page: Page<A>) -> Self {
        Self {
            colors: Default::default(),
            id: uuid::Uuid::new_v4().to_string(),
            pages: vec![page],
            components: Default::default(),
            component_sets: Default::default(),
        }
    }
    pub fn decode(json: &[u8]) -> Result<Self> {
        let mut document: Self = serde_json::from_slice(json)?;
        document.upgrade_node_ids();
        document.validate()?;
        Ok(document)
    }
    pub fn validate(&self) -> Result<()> {
        crate::components::validate_sets(&self.component_sets, &self.components)?;
        for (id, style) in &self.colors {
            ensure!(uuid::Uuid::parse_str(id).is_ok(), "Invalid color style ID");
            style.validate()?;
        }
        ensure!(
            uuid::Uuid::parse_str(&self.id).is_ok(),
            "Invalid document ID"
        );
        ensure!(
            !self.pages.is_empty(),
            "A document must contain at least one page"
        );
        let mut ids = BTreeSet::new();
        for page in &self.pages {
            ensure!(ids.insert(&page.id), "Duplicate page ID");
            page.validate()?;
        }
        for (id, component) in &self.components {
            ensure!(uuid::Uuid::parse_str(id).is_ok(), "Invalid component ID");
            ensure!(
                !component.name.trim().is_empty() && component.name.chars().count() <= 200,
                "Invalid component name"
            );
            component.page.validate()?;
            ensure!(
                component.page.hierarchy.components.is_empty(),
                "Nested component definitions are not supported"
            );
            ensure!(
                crate::components::ids(&component.page).contains(&component.root)
                    && crate::components::subtree(&component.page, component.root)
                        == crate::components::ids(&component.page),
                "Invalid component root"
            );
        }
        let mut masters = BTreeSet::new();
        for page in &self.pages {
            for (root, binding) in &page.hierarchy.components {
                let definition = self
                    .components
                    .get(&binding.component)
                    .ok_or_else(|| anyhow::anyhow!("Missing component definition"))?;
                ensure!(
                    !binding.master || masters.insert(&binding.component),
                    "Duplicate main component"
                );
                ensure!(
                    binding.nodes.get(&definition.root) == Some(root),
                    "Invalid component root mapping"
                );
                let mut parent = page.parent(*root);
                while let Some(id) = parent {
                    ensure!(
                        !page.hierarchy.components.contains_key(&id),
                        "Nested components are not supported"
                    );
                    parent = page.parent(id);
                }
            }
        }
        Ok(())
    }
    pub fn first_page(&self) -> &Page<A> {
        self.pages.first().expect("validated nonempty document")
    }
    pub fn asset_hashes(&self) -> impl Iterator<Item = &str> {
        self.pages
            .iter()
            .chain(self.components.values().map(|c| &c.page))
            .flat_map(|page| {
                page.assets
                    .iter()
                    .map(|asset| asset.hash.as_str())
                    .chain(page.extra_fills().filter_map(|f| f.image_hash.as_deref()))
                    .chain(page.hierarchy.interactions.values().flat_map(|i| {
                        [i.click.as_ref(), i.hover.as_ref()]
                            .into_iter()
                            .flatten()
                            .flat_map(|action| action.steps())
                            .filter_map(|action| {
                                if let crate::presentation::Action::SetProperty {
                                    property, ..
                                } = action
                                {
                                    property.paint()?.image_hash.as_deref()
                                } else {
                                    None
                                }
                            })
                    }))
            })
    }
}
