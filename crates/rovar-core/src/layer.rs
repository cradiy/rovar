use std::collections::{BTreeSet, HashMap};
pub mod order;
pub mod reparent;
pub mod transfer;

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct LayerState {
    #[serde(default, skip_serializing_if = "super::blend::Mode::is_normal")]
    pub blend: super::blend::Mode,
    #[serde(
        default = "super::blend::opaque",
        skip_serializing_if = "super::blend::is_opaque"
    )]
    pub opacity: f32,
    pub locked: bool,
    pub hidden: bool,
    pub aspect_locked: bool,
    /// Clockwise degrees about the object's center; never inherited by children.
    pub rotation: f32,
}

impl Default for LayerState {
    fn default() -> Self {
        Self {
            blend: Default::default(),
            opacity: 1.,
            locked: false,
            hidden: false,
            aspect_locked: false,
            rotation: 0.,
        }
    }
}

impl LayerState {
    pub fn composited(self) -> bool {
        !self.blend.is_normal() || self.opacity != 1.
    }
    pub fn editable(self) -> bool {
        !self.locked && !self.hidden
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(any(unix, windows), derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum Operation {
    Union,
    Subtract,
    Intersect,
    Exclude,
}

impl Operation {
    pub const ALL: [Self; 4] = [Self::Union, Self::Subtract, Self::Intersect, Self::Exclude];
    pub fn key(self) -> &'static str {
        match self {
            Self::Union => "boolean-union",
            Self::Subtract => "boolean-subtract",
            Self::Intersect => "boolean-intersect",
            Self::Exclude => "boolean-exclude",
        }
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct LayerGroup {
    /// Direct child whose closed contour clips the other children.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mask: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub boolean: Option<Operation>,
    #[serde(default, skip_serializing_if = "uuid::Uuid::is_nil")]
    pub uid: uuid::Uuid,
    pub name: String,
    pub board: Option<usize>,
    pub layer: LayerState,
}

/// Group membership is independent of the board coordinate system.
#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(bound(serialize = "", deserialize = ""))]
pub struct Hierarchy<A> {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<usize>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub interactions: std::collections::BTreeMap<usize, crate::presentation::Interaction<A>>,
    #[serde(
        default,
        alias = "shadows",
        deserialize_with = "deserialize_list",
        skip_serializing_if = "std::collections::BTreeMap::is_empty"
    )]
    pub effects: std::collections::BTreeMap<usize, Vec<crate::effects::Effect>>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub exports: std::collections::BTreeMap<usize, Vec<crate::export::Preset>>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub components: std::collections::BTreeMap<usize, crate::components::Binding>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub layouts: std::collections::BTreeMap<usize, crate::auto_layout::Container>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub sizing: std::collections::BTreeMap<usize, crate::auto_layout::Sizing>,
    pub groups: std::collections::BTreeMap<usize, LayerGroup>,
    pub parents: std::collections::BTreeMap<usize, usize>,
    pub names: std::collections::BTreeMap<usize, String>,
    /// Bottom to top; newly created objects not in this list sort above it.
    pub order: Vec<usize>,
}
impl<A> Default for Hierarchy<A> {
    fn default() -> Self {
        Self {
            start: Default::default(),
            interactions: Default::default(),
            effects: Default::default(),
            exports: Default::default(),
            components: Default::default(),
            layouts: Default::default(),
            sizing: Default::default(),
            groups: Default::default(),
            parents: Default::default(),
            names: Default::default(),
            order: Default::default(),
        }
    }
}

pub type Children = HashMap<Option<usize>, Vec<usize>>;

pub fn descendants(children: &Children, roots: impl IntoIterator<Item = usize>) -> BTreeSet<usize> {
    let mut pending: Vec<_> = roots.into_iter().collect();
    let mut visited = BTreeSet::new();
    while let Some(id) = pending.pop() {
        if visited.insert(id) {
            pending.extend(children.get(&Some(id)).into_iter().flatten().copied());
        }
    }

    visited
}

impl<A> Hierarchy<A> {
    pub fn common_parent(
        &self,
        ids: &BTreeSet<usize>,
        mut board: impl FnMut(usize) -> Option<usize>,
    ) -> Option<Option<usize>> {
        let mut parent = |id: &usize| {
            self.parents
                .get(id)
                .copied()
                .or_else(|| self.groups.get(id).and_then(|g| g.board))
                .or_else(|| board(*id))
        };
        let mut iter = ids.iter();
        let first = parent(iter.next()?);
        iter.all(|id| parent(id) == first).then_some(first)
    }

    /// Objects supply their board; explicit group membership takes precedence.
    pub fn children(&self, objects: impl IntoIterator<Item = (usize, Option<usize>)>) -> Children {
        let mut children = Children::new();
        for (id, board) in objects
            .into_iter()
            .chain(self.groups.iter().map(|(id, g)| (*id, g.board)))
        {
            let parent = self.parents.get(&id).copied().or(board);
            children.entry(parent).or_default().push(id);
        }
        children
    }

    /// Remove empty branches bottom-up. Layout frames can exist without children.
    pub fn prune_empty_groups(&mut self, mut children: Children) {
        let mut empty: Vec<_> = self
            .groups
            .keys()
            .copied()
            .filter(|id| !self.layouts.contains_key(id) && !children.contains_key(&Some(*id)))
            .collect();
        while let Some(id) = empty.pop() {
            self.groups.remove(&id);
            if let Some(parent) = self.parents.remove(&id)
                && let Some(siblings) = children.get_mut(&Some(parent))
            {
                // Only the count matters while pruning.
                siblings.pop();
                if siblings.is_empty()
                    && self.groups.contains_key(&parent)
                    && !self.layouts.contains_key(&parent)
                {
                    empty.push(parent);
                }
            }
        }
    }

    /// Replace the topmost selected sibling with the new group in bottom-to-top order.
    pub fn group(
        &mut self,
        id: usize,
        group: LayerGroup,
        parent: Option<usize>,
        selected: &BTreeSet<usize>,
        mut siblings: Vec<usize>,
    ) -> Vec<usize> {
        let top = siblings
            .iter()
            .rposition(|item| selected.contains(item))
            .expect("group requires selected siblings");
        siblings[top] = id;
        siblings.retain(|item| !selected.contains(item));
        if let Some(parent) = parent.filter(|p| self.groups.contains_key(p)) {
            self.parents.insert(id, parent);
        }
        self.groups.insert(id, group);
        self.parents
            .extend(selected.iter().map(|child| (*child, id)));
        siblings
    }

    pub fn ungroup(
        &mut self,
        id: usize,
        children: &[usize],
        mut siblings: Vec<usize>,
    ) -> Vec<usize> {
        let at = siblings
            .iter()
            .position(|item| *item == id)
            .expect("group must be a sibling");
        siblings.splice(at..=at, children.iter().copied());
        let parent = self.parents.remove(&id);
        for child in children {
            if let Some(parent) = parent {
                self.parents.insert(*child, parent);
            } else {
                self.parents.remove(child);
            }
        }
        self.groups.remove(&id);
        self.components.remove(&id);
        self.order.retain(|item| *item != id);
        self.layouts.remove(&id);
        self.sizing.remove(&id);
        self.exports.remove(&id);
        self.effects.remove(&id);
        self.interactions.remove(&id);
        siblings
    }
}

impl<A: Clone> Hierarchy<A> {
    pub fn retain_layers(&mut self, ids: &BTreeSet<usize>) {
        self.groups.retain(|id, _| ids.contains(id));
        self.parents
            .retain(|id, p| ids.contains(id) && ids.contains(p));
        self.names.retain(|id, _| ids.contains(id));
        self.order.retain(|id| ids.contains(id));
        self.layouts.retain(|id, _| ids.contains(id));
        self.sizing.retain(|id, _| ids.contains(id));
        self.exports.retain(|id, _| ids.contains(id));
        self.effects.retain(|id, _| ids.contains(id));
        self.retain_interactions(ids);
        self.components.retain(|id, _| ids.contains(id));
    }

    pub fn retain_interactions(&mut self, ids: &BTreeSet<usize>) {
        self.start = self.start.filter(|id| ids.contains(id));
        self.interactions.retain(|id, interaction| {
            if let Some(value) = interaction.remap(|target| ids.contains(&target).then_some(target))
            {
                *interaction = value;
                ids.contains(id)
            } else {
                false
            }
        });
    }
}

fn upgrade_published_shadow(value: &mut serde_json::Value) {
    if let Some(fields) = value.as_object_mut()
        && !fields.contains_key("type")
        && !fields.contains_key("kind")
    {
        fields.insert("type".into(), "shadow".into());
        fields.insert("kind".into(), "drop".into());
    }
}

fn deserialize_list<'de, Effect: serde::de::DeserializeOwned, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<std::collections::BTreeMap<usize, Vec<Effect>>, D::Error> {
    use serde::Deserialize;
    let mut map =
        std::collections::BTreeMap::<usize, Vec<serde_json::Value>>::deserialize(deserializer)?;
    for effects in map.values_mut() {
        for effect in effects {
            upgrade_published_shadow(effect);
        }
    }
    map.into_iter()
        .map(|(id, effects)| {
            effects
                .into_iter()
                .map(|v| serde_json::from_value(v).map_err(serde::de::Error::custom))
                .collect::<Result<Vec<_>, _>>()
                .map(|effects| (id, effects))
        })
        .collect()
}

/// Normalize published shadow lists in component and synchronization baselines.
pub fn upgrade_json_effects(value: &mut serde_json::Value) {
    if !["boards", "shapes", "texts"]
        .iter()
        .all(|key| value.get(*key).is_some())
    {
        return;
    }
    let Some(hierarchy) = value.get_mut("hierarchy").and_then(|h| h.as_object_mut()) else {
        return;
    };
    if hierarchy.contains_key("effects") {
        return;
    }
    if let Some(mut effects) = hierarchy.remove("shadows") {
        if let Some(map) = effects.as_object_mut() {
            for list in map.values_mut().filter_map(|list| list.as_array_mut()) {
                for effect in list {
                    upgrade_published_shadow(effect);
                }
            }
        }
        hierarchy.insert("effects".into(), effects);
    }
}
