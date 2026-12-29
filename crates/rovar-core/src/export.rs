//! Persisted per-object export configuration, independent of the rendering backend.
use crate::{
    editor::Editor,
    history::{Change, Group},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Format {
    #[default]
    Png,
    Svg,
}
impl Format {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Svg => "svg",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Png => "PNG",
            Self::Svg => "SVG",
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Preset {
    pub format: Format,
    pub scale: u32,
    pub suffix: String,
}

impl Default for Preset {
    fn default() -> Self {
        Self {
            format: Format::Png,
            scale: 1,
            suffix: String::new(),
        }
    }
}

pub fn sanitize_name(value: &str) -> String {
    value
        .chars()
        .filter(|c| !c.is_control() && !"/\\:*?\"<>|".contains(*c))
        .take(100)
        .collect()
}

impl<A: Clone + PartialEq, T> Editor<A, T> {
    pub fn common_export_presets(&self) -> Option<&[Preset]> {
        let ids = self.selection_ids();
        let mut values = ids.iter().map(|id| {
            self.hierarchy
                .exports
                .get(id)
                .map(Vec::as_slice)
                .unwrap_or_default()
        });
        let first = values.next().unwrap_or_default();
        values.all(|value| value == first).then_some(first)
    }

    pub fn change_export_presets(
        &mut self,
        group: Option<Group>,
        edit: impl Fn(&mut Vec<Preset>),
    ) -> bool {
        let before = self.snapshot_hierarchy();
        for id in self.selection_ids() {
            if !self.layer_editable(id) {
                continue;
            }
            let presets = self.hierarchy.exports.entry(id).or_default();
            edit(presets);
            if presets.is_empty() {
                self.hierarchy.exports.remove(&id);
            }
        }
        if let Change::Hierarchy { value, .. } = &before
            && *value == self.hierarchy
        {
            return false;
        }
        let mut history = self.history.borrow_mut();
        if group.is_none() {
            history.break_group();
        }
        history.record(vec![before], group);
        true
    }
}
