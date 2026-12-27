use super::{Definition, ids, instance::extract_layers};
use crate::{document::Page, editor::Editor, geometry::union, layer::LayerGroup, paint::styles};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Serialize, Deserialize)]
pub struct LibraryMetadata {
    pub name: String,
    pub size: [f32; 2],
}

impl LibraryMetadata {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            !self.name.trim().is_empty() && self.name.chars().count() <= 200,
            "Component name must contain 1–200 characters"
        );
        ensure!(
            self.size.iter().all(|v| v.is_finite() && *v >= 0.),
            "Invalid component size"
        );
        Ok(())
    }
}

pub struct LibrarySelection<A> {
    pub page: Page<A>,
    pub size: [f32; 2],
}

fn wrap_roots<A>(page: &mut Page<A>, roots: Vec<usize>, name: String) -> Result<usize> {
    ensure!(!roots.is_empty(), "Empty library component");
    if let [root] = roots.as_slice() {
        return Ok(*root);
    }
    let id = page.next_id;
    page.next_id = id.checked_add(1).context("Node limit reached")?;
    page.hierarchy.groups.insert(
        id,
        LayerGroup {
            boolean: None,
            mask: None,
            uid: Uuid::new_v4(),
            name,
            board: None,
            layer: Default::default(),
        },
    );
    for root in roots {
        page.hierarchy.parents.insert(root, id);
    }
    page.hierarchy.order.push(id);
    Ok(id)
}

impl<A: Clone + PartialEq> Definition<Page<A>> {
    pub fn from_library(source: String, name: String, mut page: Page<A>) -> Result<Self> {
        page.hierarchy.components.clear();
        styles::visit(&mut page, |reference, _, _, _| *reference = None);
        let roots = ids(&page)
            .into_iter()
            .filter(|&id| page.parent(id).is_none())
            .collect();
        let root = wrap_roots(&mut page, roots, name.clone())?;
        Ok(Self {
            name,
            source: Some(source),
            root,
            page,
        })
    }

    pub fn library_selection(&self) -> Result<LibrarySelection<A>> {
        let rect = super::bounds(&self.page, self.root).context("Missing component root")?;
        let mut page = self.page.clone();
        styles::visit(&mut page, |reference, _, _, _| *reference = None);
        Ok(LibrarySelection {
            page,
            size: [rect.width, rect.height],
        })
    }
}

impl<A: Clone + PartialEq, T> Editor<A, T> {
    pub fn library_selection(&self, live: &Page<A>, name: String) -> Result<LibrarySelection<A>> {
        let roots = self.selection_ids();
        let included = self.descendants(&roots);
        let bounds = roots
            .iter()
            .filter_map(|&id| self.world_bounds(id))
            .reduce(union)
            .context("Select a component first")?;
        let mut page = extract_layers(live, &included, bounds);
        page.id = Uuid::new_v4().to_string();
        for id in &roots {
            if let Some(sizing) = page.hierarchy.sizing.get_mut(id) {
                sizing.constraints = None;
            }
        }
        wrap_roots(&mut page, roots.into_iter().collect(), name)?;
        styles::visit(&mut page, |reference, _, _, _| *reference = None);
        page.validate()?;
        Ok(LibrarySelection {
            page,
            size: [bounds.width, bounds.height],
        })
    }
}
