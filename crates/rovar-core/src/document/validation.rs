use super::Page;
use anyhow::{Result, ensure};
use std::collections::{BTreeMap, BTreeSet};

impl<A: Clone> Page<A> {
    pub fn decode(json: &[u8]) -> Result<Self> {
        let mut document: Self = serde_json::from_slice(json)?;
        document.upgrade_node_ids();
        document.validate()?;
        Ok(document)
    }

    pub fn validate(&self) -> Result<()> {
        ensure!(
            uuid::Uuid::parse_str(&self.id).is_ok(),
            "Invalid document ID"
        );
        let mut identities = BTreeSet::new();
        for uid in self.node_ids().into_values() {
            ensure!(
                !uid.is_nil() && identities.insert(uid),
                "Duplicate or missing node identity"
            );
        }
        ensure!(
            !self.name.trim().is_empty() && self.name.chars().count() <= 200,
            "Invalid page name"
        );
        let mut ids = BTreeSet::new();
        for id in self
            .boards
            .iter()
            .map(|b| b.id)
            .chain(self.shapes.iter().map(|s| s.id))
            .chain(self.texts.iter().map(|t| t.id))
            .chain(self.hierarchy.groups.keys().copied())
        {
            ensure!(id > 0 && ids.insert(id), "Duplicate or invalid object ID");
        }
        ensure!(
            ids.last().is_none_or(|id| self.next_id > *id),
            "Invalid next object ID"
        );
        ensure!(
            self.hierarchy
                .names
                .keys()
                .chain(self.hierarchy.order.iter())
                .all(|id| ids.contains(id)),
            "Invalid layer reference"
        );
        validate_layout(self, &ids)?;
        for layer in self
            .boards
            .iter()
            .map(|b| b.layer)
            .chain(self.shapes.iter().map(|s| s.layer))
            .chain(self.texts.iter().map(|t| t.layer))
            .chain(self.hierarchy.groups.values().map(|g| g.layer))
        {
            ensure!(
                layer.opacity.is_finite() && (0. ..=1.).contains(&layer.opacity),
                "Invalid layer opacity"
            );
        }
        for (id, effects) in &self.hierarchy.effects {
            ensure!(
                ids.contains(id) && !self.hierarchy.groups.contains_key(id),
                "Invalid effect object"
            );
            ensure!(
                effects.len() <= crate::effects::MAX_EFFECTS,
                "Too many effects"
            );
            for effect in effects {
                effect.validate()?;
                ensure!(
                    !matches!(effect, crate::effects::Effect::BackgroundBlur { .. })
                        || self.boards.iter().any(|b| b.id == *id)
                        || self
                            .shapes
                            .iter()
                            .any(|s| s.id == *id && crate::effects::supports_backdrop(s)),
                    "Background blur requires a frame, rectangle, ellipse, or image"
                );
                ensure!(
                    !matches!(effect, crate::effects::Effect::LayerBlur { .. })
                        || self
                            .shapes
                            .iter()
                            .any(|s| s.id == *id && !s.kind.is_playable())
                        || self.texts.iter().any(|t| t.id == *id),
                    "Layer blur requires a shape, image, or text"
                );
            }
        }
        for (id, presets) in &self.hierarchy.exports {
            ensure!(ids.contains(id), "Invalid export object");
            for preset in presets {
                ensure!((1..=4).contains(&preset.scale), "Invalid export scale");
                ensure!(
                    preset.suffix.chars().count() <= 100
                        && !preset
                            .suffix
                            .chars()
                            .any(|c| c.is_control() || "/\\:*?\"<>|".contains(c)),
                    "Invalid export suffix"
                );
            }
        }
        let boards: BTreeSet<_> = self.boards.iter().map(|b| b.id).collect();
        ensure!(
            self.hierarchy.start.is_none_or(|id| boards.contains(&id)),
            "Invalid starting frame"
        );
        for (id, interaction) in &self.hierarchy.interactions {
            ensure!(ids.contains(id), "Invalid interaction source");
            ensure!(
                interaction.scroll.is_none()
                    || boards.contains(id)
                    || self.hierarchy.layouts.contains_key(id),
                "Scrolling requires a frame or auto-layout container"
            );
            ensure!(
                interaction.click_transition.valid() && interaction.hover_transition.valid(),
                "Invalid transition duration"
            );
            if let crate::presentation::HoverExit::ChangeVariant { target } = interaction.hover_exit
            {
                ensure!(!target.is_nil(), "Invalid hover exit target");
            }
            for action in [&interaction.click, &interaction.hover]
                .into_iter()
                .flatten()
            {
                ensure!(
                    !action.steps().is_empty()
                        && action.steps().iter().all(|step| !matches!(
                            step,
                            crate::presentation::Action::Multiple { .. }
                        )),
                    "Action lists must be nonempty and flat"
                );
                for action in action.steps() {
                    ensure!(
                        action
                            .remap(|target| {
                                let valid = match action {
                                    crate::presentation::Action::SetProperty {
                                        property, ..
                                    } => property.valid_target(self, target),
                                    crate::presentation::Action::Media { command, .. } => {
                                        self.shapes.iter().any(|shape| {
                                            shape.id == target && command.supports(shape.kind)
                                        })
                                    }
                                    crate::presentation::Action::ScrollTo { .. } => {
                                        ids.contains(&target)
                                    }
                                    _ => boards.contains(&target),
                                };
                                valid.then_some(target)
                            })
                            .is_some(),
                        "Invalid interaction target"
                    );
                }
            }
        }
        for board in self
            .shapes
            .iter()
            .map(|s| s.board)
            .chain(self.texts.iter().map(|t| t.board))
            .chain(self.hierarchy.groups.values().map(|g| g.board))
            .flatten()
        {
            ensure!(boards.contains(&board), "Missing frame");
        }
        for (child, parent) in &self.hierarchy.parents {
            ensure!(
                ids.contains(child) && self.hierarchy.groups.contains_key(parent),
                "Invalid group membership"
            );
            let mut visited = BTreeSet::from([*child]);
            let mut next = Some(parent);
            while let Some(parent) = next {
                ensure!(visited.insert(*parent), "Cyclic group membership");
                next = self.hierarchy.parents.get(parent);
            }
        }
        let mut parents: BTreeMap<_, _> = self
            .shapes
            .iter()
            .map(|s| (s.id, s.board))
            .chain(self.texts.iter().map(|t| (t.id, t.board)))
            .chain(self.hierarchy.groups.iter().map(|(id, g)| (*id, g.board)))
            .collect();
        parents.extend(
            self.hierarchy
                .parents
                .iter()
                .map(|(id, parent)| (*id, Some(*parent))),
        );
        for id in &ids {
            let mut seen = BTreeSet::new();
            let mut next = Some(*id);
            while let Some(id) = next {
                ensure!(seen.insert(id), "Cyclic document hierarchy");
                next = parents.get(&id).copied().flatten();
            }
        }
        validate_masks(&self.hierarchy, &self.shapes)?;
        for rect in self
            .boards
            .iter()
            .map(|b| b.rect)
            .chain(self.shapes.iter().map(|s| s.rect))
            .chain(self.texts.iter().map(|t| t.rect))
        {
            ensure!(
                [rect.x, rect.y, rect.width, rect.height]
                    .iter()
                    .all(|v| v.is_finite())
                    && rect.width >= 0.
                    && rect.height >= 0.,
                "Invalid object geometry"
            );
        }
        for text in &self.texts {
            let mut end = 0;
            for run in &text.styles.runs {
                ensure!(
                    run.range.start == end
                        && run.range.end >= end
                        && text.content.is_char_boundary(run.range.start)
                        && text.content.is_char_boundary(run.range.end),
                    "Invalid text style range"
                );
                end = run.range.end;
            }
            ensure!(end == text.content.len(), "Incomplete text styles");
        }
        for gradient in self
            .boards
            .iter()
            .map(|b| &b.gradient)
            .chain(
                self.shapes
                    .iter()
                    .flat_map(|s| [&s.gradient, &s.stroke.gradient]),
            )
            .chain(self.texts.iter().flat_map(|t| {
                std::iter::once(&t.styles.default.gradient)
                    .chain(t.styles.runs.iter().map(|r| &r.style.gradient))
            }))
        {
            gradient.validate()?;
        }
        for fill in self.extra_fills() {
            fill.validate()?;
        }
        for opacity in self
            .boards
            .iter()
            .map(|b| b.fill_opacity)
            .chain(
                self.shapes
                    .iter()
                    .flat_map(|s| [s.fill_opacity, s.stroke.opacity]),
            )
            .chain(
                self.shapes
                    .iter()
                    .flat_map(|s| s.stroke_layers.iter().map(|s| s.opacity)),
            )
        {
            ensure!((0. ..=1.).contains(&opacity), "Invalid paint opacity");
        }
        for stroke in self.shapes.iter().flat_map(|s| &s.stroke_layers) {
            stroke.gradient.validate()?;
            ensure!(
                stroke.width.is_finite() && (0. ..=100_000.).contains(&stroke.width),
                "Invalid stroke layer width"
            );
            ensure!(
                matches!(
                    stroke.fill_mode,
                    crate::paint::FillMode::Solid | crate::paint::FillMode::Linear
                ),
                "Unsupported stroke paint"
            );
            ensure!(
                [
                    stroke.color.r,
                    stroke.color.g,
                    stroke.color.b,
                    stroke.color.a
                ]
                .into_iter()
                .all(|v| v.is_finite() && (0. ..=1.).contains(&v)),
                "Invalid stroke color"
            );
        }
        for mode in self
            .boards
            .iter()
            .map(|b| b.fill_mode)
            .chain(self.shapes.iter().map(|s| s.fill_mode))
        {
            if let crate::paint::FillMode::Points(g) = mode {
                g.validate()?;
            }
        }
        for mode in
            self.shapes
                .iter()
                .map(|s| s.stroke.fill_mode)
                .chain(self.texts.iter().flat_map(|t| {
                    std::iter::once(t.styles.default.fill_mode)
                        .chain(t.styles.runs.iter().map(|r| r.style.fill_mode))
                }))
        {
            ensure!(
                !matches!(mode, crate::paint::FillMode::Points(_)),
                "Point gradients require a shape or frame fill"
            );
        }
        let mut slots = BTreeSet::new();
        for placement in self.boards.iter().map(|b| &b.image_fill.placement).chain(
            self.shapes
                .iter()
                .flat_map(|s| [&s.image_fill.placement, &s.media_placement]),
        ) {
            placement.validate()?;
        }
        for asset in &self.assets {
            let shape = self.shapes.iter().find(|s| s.id == asset.object);
            ensure!(
                slots.insert((asset.object, asset.fill))
                    && (if asset.fill {
                        boards.contains(&asset.object) || shape.is_some()
                    } else {
                        shape.is_some_and(|s| s.kind.is_asset())
                    })
                    && asset.hash.len() == 64
                    && asset.hash.bytes().all(|b| b.is_ascii_hexdigit()),
                "Invalid asset reference"
            );
        }
        for shape in &self.shapes {
            ensure!(
                !shape.kind.is_asset() || slots.contains(&(shape.id, false)),
                "Missing source asset"
            );
            ensure!(
                [
                    shape.layer.rotation,
                    shape.radius,
                    shape.inner_radius,
                    shape.stroke.width,
                    shape.image_fill.opacity
                ]
                .iter()
                .all(|v| v.is_finite()),
                "Invalid shape properties"
            );
            ensure!(
                shape
                    .points
                    .0
                    .iter()
                    .all(|p| p.x.is_finite() && p.y.is_finite())
                    && shape
                        .nodes
                        .0
                        .iter()
                        .all(|n| [n.anchor, n.incoming, n.outgoing]
                            .iter()
                            .all(|p| p.x.is_finite() && p.y.is_finite())),
                "Invalid path coordinates"
            );
        }
        for (root, binding) in &self.hierarchy.components {
            ensure!(ids.contains(root), "Missing component instance");
            ensure!(
                uuid::Uuid::parse_str(&binding.component).is_ok(),
                "Invalid component reference"
            );
            let baseline: Self = serde_json::from_value(binding.baseline.clone())?;
            ensure!(
                baseline.hierarchy.components.is_empty(),
                "Recursive component baseline"
            );
            baseline.validate()?;
            ensure!(
                crate::components::ids(&baseline)
                    .iter()
                    .all(|id| binding.nodes.contains_key(id)),
                "Incomplete component mapping"
            );
            let mapped: BTreeSet<_> = binding.nodes.values().copied().collect();
            ensure!(
                mapped.len() == binding.nodes.len()
                    && mapped.iter().all(|id| *id > 0 && *id < self.next_id),
                "Invalid component mapping"
            );
        }
        Ok(())
    }
}

fn validate_layout<A>(
    page: &Page<A>,
    ids: &std::collections::BTreeSet<usize>,
) -> anyhow::Result<()> {
    for (id, layout) in &page.hierarchy.layouts {
        anyhow::ensure!(
            !crate::shape::is_boolean(&page.hierarchy, *id),
            "Boolean groups cannot be auto layout containers"
        );
        layout.validate()?;
        anyhow::ensure!(
            page.hierarchy.groups.contains_key(id) || page.boards.iter().any(|b| b.id == *id),
            "Layout requires a container"
        );
    }
    anyhow::ensure!(
        page.hierarchy.sizing.keys().all(|id| ids.contains(id)),
        "Missing layout item"
    );
    for sizing in page.hierarchy.sizing.values() {
        sizing.validate()?;
    }
    Ok(())
}

fn validate_masks<A>(
    h: &crate::layer::Hierarchy<A>,
    shapes: &[crate::shape::Shape<A>],
) -> anyhow::Result<()> {
    for (id, g) in &h.groups {
        if let Some(mask) = g.mask {
            anyhow::ensure!(
                g.boolean.is_none() && !h.layouts.contains_key(id),
                "Mask groups cannot be Boolean or auto layout containers"
            );
            anyhow::ensure!(
                h.parents.get(&mask) == Some(id),
                "Mask must be a direct child of its group"
            );
            anyhow::ensure!(
                crate::shape::is_boolean(h, mask)
                    || shapes.iter().any(|s| s.id == mask
                        && (crate::shape::supports_boolean(s)
                            || s.kind == crate::shape::ShapeKind::Bezier)),
                "Mask requires a closed vector shape"
            );
        }
    }
    Ok(())
}
