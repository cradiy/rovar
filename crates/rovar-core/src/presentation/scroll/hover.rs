use super::*;
use crate::mask::{self, Outline};

/// Keep the geometry from pointer entry, even if the action replaces its own layer.
pub struct HoverRegion {
    outline: Outline,
    offset: Point,
    clip: Option<Rect>,
    masks: Vec<(Rc<Outline>, Point)>,
}

impl HoverRegion {
    pub fn contains(&self, world: Point) -> bool {
        self.clip.is_none_or(|rect| rect.contains(world))
            && self.outline.contains(world + self.offset)
            && self
                .masks
                .iter()
                .all(|(mask, offset)| mask.contains(world + *offset))
    }
}

impl<A: Clone + PartialEq, T> Editor<A, T> {
    pub fn prototype_component(&self, source: usize) -> Option<usize> {
        std::iter::once(source)
            .chain(self.ancestors(source))
            .find(|id| self.hierarchy.components.contains_key(id))
    }

    pub fn prototype_variants(&self, source: usize) -> Vec<(uuid::Uuid, String)> {
        let Some(root) = self.prototype_component(source) else {
            return Vec::new();
        };
        let component = &self.hierarchy.components[&root].component;
        self.pages
            .component_sets
            .values()
            .find(|set| set.variants.contains_key(component))
            .into_iter()
            .flat_map(|set| &set.variants)
            .filter(|(id, _)| *id != component)
            .filter_map(|(id, name)| Some((uuid::Uuid::parse_str(id).ok()?, name.clone())))
            .collect()
    }

    pub fn hover_region(&self, scroll: &State, source: usize) -> Option<HoverRegion> {
        let rect = self.world_rect(source)?;
        let mut outline = mask::outline(
            &self.hierarchy,
            &self.shapes,
            &self.boards,
            &mut self.boolean_cache.borrow_mut(),
            source,
        );
        if outline.0.is_empty() {
            let angle = self.object_rotation(source);
            outline.0.push(
                [
                    rect.origin(),
                    point(rect.x + rect.width, rect.y),
                    point(rect.x + rect.width, rect.y + rect.height),
                    point(rect.x, rect.y + rect.height),
                ]
                .map(|p| geometry::around(p, geometry::center(rect), angle))
                .to_vec(),
            );
        }
        let included = self.layer_ids().into_iter().collect();
        let masks = mask::ancestors(&self.hierarchy, source, &included)
            .into_iter()
            .chain([source])
            .filter_map(|id| mask::source(&self.hierarchy, id))
            .map(|id| (self.mask_outline(id), scroll.offset(id)))
            .collect();
        Some(HoverRegion {
            outline,
            offset: scroll.offset(source),
            clip: scroll.nodes.get(&source).and_then(|node| node.clip),
            masks,
        })
    }
}
