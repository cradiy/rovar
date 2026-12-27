mod instance;
mod library;
pub mod variants;
use crate::document::AssetUse;
pub use instance::{Definitions, bounds, extract, place, reset_instance, synchronize};
pub use library::{LibraryMetadata, LibrarySelection};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Definition<P> {
    pub name: String,
    pub source: Option<String>,
    pub root: usize,
    pub page: P,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Binding {
    pub component: String,
    pub master: bool,
    /// Definition object IDs mapped to this page's object IDs.
    pub nodes: BTreeMap<usize, usize>,
    pub baseline: serde_json::Value,
}

fn merge(
    old: &serde_json::Value,
    new: &serde_json::Value,
    current: &serde_json::Value,
) -> serde_json::Value {
    if old == current {
        return new.clone();
    }
    if let (Some(old), Some(new), Some(current)) =
        (old.as_object(), new.as_object(), current.as_object())
    {
        let mut result = current.clone();
        for key in old.keys().chain(new.keys()).collect::<BTreeSet<_>>() {
            let value = merge(
                old.get(key).unwrap_or(&serde_json::Value::Null),
                new.get(key).unwrap_or(&serde_json::Value::Null),
                current.get(key).unwrap_or(&serde_json::Value::Null),
            );
            if value.is_null() {
                result.remove(key);
            } else {
                result.insert(key.clone(), value);
            }
        }
        return result.into();
    }
    current.clone()
}

fn merge_objects<T: Serialize + serde::de::DeserializeOwned + Clone>(
    current: &mut Vec<T>,
    old: &[T],
    new: &[T],
    id: impl Fn(&T) -> usize,
) -> anyhow::Result<()> {
    let old: BTreeMap<_, _> = old.iter().map(|x| (id(x), x)).collect();
    let next: BTreeMap<_, _> = new.iter().map(|x| (id(x), x)).collect();
    current.retain(|x| !old.contains_key(&id(x)) || next.contains_key(&id(x)));
    for (key, new) in next {
        if let Some(item) = current.iter_mut().find(|x| id(x) == key) {
            if let Some(old) = old.get(&key) {
                let mut before = serde_json::to_value(old)?;
                let after = serde_json::to_value(new)?;
                let now = serde_json::to_value(&*item)?;
                // Text overrides own their style ranges as well as their bytes.
                if before.get("content") != now.get("content") {
                    before["styles"] = serde_json::Value::Null;
                }
                *item = serde_json::from_value(merge(&before, &after, &now))?;
            }
        } else if !old.contains_key(&key) {
            current.push(new.clone());
        }
    }
    Ok(())
}

fn merge_map<T: Serialize + serde::de::DeserializeOwned>(
    current: &mut BTreeMap<usize, T>,
    old: &BTreeMap<usize, T>,
    next: &BTreeMap<usize, T>,
) -> anyhow::Result<()> {
    for id in old
        .keys()
        .chain(next.keys())
        .copied()
        .collect::<BTreeSet<_>>()
    {
        let value = merge(
            &serde_json::to_value(old.get(&id))?,
            &serde_json::to_value(next.get(&id))?,
            &serde_json::to_value(current.get(&id))?,
        );
        if value.is_null() {
            current.remove(&id);
        } else {
            current.insert(id, serde_json::from_value(value)?);
        }
    }
    Ok(())
}

fn merge_assets(current: &mut Vec<AssetUse>, old: &[AssetUse], next: &[AssetUse]) {
    let old_assets: BTreeMap<_, _> = old.iter().map(|a| ((a.object, a.fill), &a.hash)).collect();
    current.retain(|a| {
        old_assets.get(&(a.object, a.fill)) != Some(&&a.hash)
            || next
                .iter()
                .any(|n| n.object == a.object && n.fill == a.fill)
    });
    for a in next {
        let index = current
            .iter()
            .position(|x| x.object == a.object && x.fill == a.fill);
        if let Some(i) = index {
            if old_assets.get(&(a.object, a.fill)) == Some(&&current[i].hash) {
                current[i] = a.clone();
            }
        } else if !old_assets.contains_key(&(a.object, a.fill)) {
            current.push(a.clone());
        }
    }
}

pub fn validate_sets<A>(
    sets: &crate::document::Sets,
    definitions: &BTreeMap<String, Definition<crate::document::Page<A>>>,
) -> anyhow::Result<()> {
    let mut members = BTreeSet::new();
    let valid_name = |name: &str| !name.trim().is_empty() && name.chars().count() <= 200;
    for (id, set) in sets {
        anyhow::ensure!(
            uuid::Uuid::parse_str(id).is_ok() && valid_name(&set.name),
            "Invalid component set"
        );
        anyhow::ensure!(!set.variants.is_empty(), "Empty component set");
        let mut names = BTreeSet::new();
        let mut root_kind = None;
        for (id, name) in &set.variants {
            let definition = definitions
                .get(id)
                .ok_or_else(|| anyhow::anyhow!("Missing variant definition"))?;
            anyhow::ensure!(members.insert(id), "Component belongs to multiple sets");
            let kind = node_kind(&definition.page, definition.root);
            anyhow::ensure!(
                root_kind.is_none_or(|previous| previous == kind),
                "Variant roots must have the same type"
            );
            root_kind = Some(kind);
            anyhow::ensure!(valid_name(name), "Invalid variant name");
            anyhow::ensure!(names.insert(name), "Duplicate variant name");
        }
    }
    Ok(())
}

pub fn ids<A>(page: &crate::document::Page<A>) -> BTreeSet<usize> {
    page.boards
        .iter()
        .map(|x| x.id)
        .chain(page.shapes.iter().map(|x| x.id))
        .chain(page.texts.iter().map(|x| x.id))
        .chain(page.hierarchy.groups.keys().copied())
        .collect()
}
pub fn subtree<A>(page: &crate::document::Page<A>, root: usize) -> BTreeSet<usize> {
    let children = page.hierarchy.children(
        page.boards
            .iter()
            .map(|b| (b.id, None))
            .chain(page.shapes.iter().map(|s| (s.id, s.board)))
            .chain(page.texts.iter().map(|t| (t.id, t.board))),
    );
    crate::layer::descendants(&children, [root])
}
pub fn node_kind<A>(page: &crate::document::Page<A>, id: usize) -> u8 {
    if page.boards.iter().any(|n| n.id == id) {
        0
    } else if page.shapes.iter().any(|n| n.id == id) {
        1
    } else if page.texts.iter().any(|n| n.id == id) {
        2
    } else {
        3
    }
}
