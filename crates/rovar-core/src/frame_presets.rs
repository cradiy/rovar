use crate::{auto_layout::Mode, editor::Editor, history::PageEdit};
use serde::Deserialize;
use std::sync::LazyLock;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Group {
    pub label: String,
    pub presets: Vec<Preset>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Preset {
    pub name: String,
    width: f32,
    height: f32,
}

impl Preset {
    pub fn dimensions(&self) -> [f32; 2] {
        [self.width, self.height]
    }
}

pub static GROUPS: LazyLock<Vec<Group>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../assets/presets/frames.json"))
        .expect("Invalid bundled frame presets")
});

pub fn matching(size: [f32; 2]) -> Option<&'static Preset> {
    GROUPS
        .iter()
        .flat_map(|g| &g.presets)
        .find(|p| p.dimensions() == size)
}

impl<A: Clone + PartialEq, T> Editor<A, T> {
    pub fn apply_frame_preset(&mut self, id: usize, dimensions: [f32; 2], before: PageEdit<A>) {
        if self.layout_target() != Some(id) || !self.layer_editable(id) {
            return;
        }
        let sizing = self.sizing(id);
        let Some(board) = self.boards.iter_mut().find(|board| board.id == id) else {
            return;
        };
        if [board.rect.width, board.rect.height] == dimensions
            && sizing.width == Mode::Fixed
            && sizing.height == Mode::Fixed
        {
            return;
        }
        [board.rect.width, board.rect.height] = dimensions;
        let sizing = self.hierarchy.sizing.entry(id).or_default();
        sizing.width = Mode::Fixed;
        sizing.height = Mode::Fixed;
        self.refresh_constraints(id);
        self.record_page_edit(before);
    }
}

#[test]
fn bundled_presets_have_unique_names_and_valid_dimensions() {
    let mut names = std::collections::BTreeSet::new();
    assert!(!GROUPS.is_empty());
    for group in GROUPS.iter() {
        assert!(!group.label.trim().is_empty() && !group.presets.is_empty());
        for preset in &group.presets {
            assert!(!preset.name.trim().is_empty() && names.insert(&preset.name));
            assert!(
                preset.dimensions().iter().all(|value| {
                    value.is_finite() && (1. ..=crate::geometry::MAX_SIZE).contains(value)
                }),
                "Invalid dimensions for {}",
                preset.name
            );
        }
    }
}
