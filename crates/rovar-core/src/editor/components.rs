use super::*;
use crate::{
    components::{self as model, Binding, Definition},
    document::ComponentSet,
    geometry::Point,
    history::{PageEdit, TextHistory},
};
use anyhow::{Context, Result, ensure};
use std::collections::BTreeMap;
use uuid::Uuid;

pub enum Placement<'a, A> {
    Instance(&'a str),
    Main(&'a str),
    Variant(&'a str),
    Library(&'a Definition<Page<A>>),
}

fn variant_name(base: &str, set: &ComponentSet) -> String {
    let mut name: String = base.chars().take(200).collect();
    let mut suffix = 2;
    while set.variants.values().any(|v| v == &name) {
        let tail = format!(" {suffix}");
        name = base.chars().take(200 - tail.len()).collect::<String>() + &tail;
        suffix += 1;
    }
    name
}

impl<A: Clone> Pages<A> {
    pub fn variant_set(&self, component: &str) -> Option<(&String, &ComponentSet)> {
        self.component_sets
            .iter()
            .find(|(_, set)| set.variants.contains_key(component))
    }

    pub fn component_name(&self, component: &str) -> Option<String> {
        if let Some((_, set)) = self.variant_set(component) {
            Some(format!("{} · {}", set.name, set.variants[component]))
        } else {
            Some(self.components.get(component)?.name.clone())
        }
    }

    pub fn library_component(&self, source: &str) -> Option<&str> {
        self.components
            .iter()
            .find_map(|(id, d)| (d.source.as_deref() == Some(source)).then_some(id.as_str()))
    }

    fn add_variant(&mut self, component: &str, new: String) {
        let set = self
            .variant_set(component)
            .map(|(id, _)| id.clone())
            .unwrap_or_else(|| Uuid::new_v4().to_string());
        let set = self
            .component_sets
            .entry(set)
            .or_insert_with(|| ComponentSet {
                name: self.components[component].name.clone(),
                variants: BTreeMap::from([(component.to_owned(), "Default".into())]),
            });
        set.variants
            .insert(new, variant_name(&set.variants[component], set));
    }
}

impl<A: Clone + PartialEq, T> Editor<A, T> {
    pub fn can_create_component(&self) -> bool {
        let roots = self.selection_ids();
        !roots.is_empty()
            && self.common_parent(&roots).is_some()
            && roots.iter().all(|&id| self.layer_editable(id))
            && self.hierarchy.components.keys().all(|&id| {
                !roots.contains(&id) && !self.ancestors(id).iter().any(|p| roots.contains(p))
            })
            && roots.iter().all(|&id| {
                !self
                    .ancestors(id)
                    .iter()
                    .any(|p| self.hierarchy.components.contains_key(p))
            })
    }

    pub fn selected_component(&self) -> Option<(usize, &Binding)> {
        let ids = self.selection_ids();
        if ids.len() != 1 {
            return None;
        }
        let root = *ids.first()?;
        Some((root, self.hierarchy.components.get(&root)?))
    }

    pub fn component_master(&self, component: &str) -> Option<(String, usize)> {
        self.pages.entries.iter().find_map(|entry| {
            let hierarchy = if entry.page.id == self.pages.active {
                &self.hierarchy
            } else {
                &entry.page.hierarchy
            };
            hierarchy.components.iter().find_map(|(&root, binding)| {
                (binding.master && binding.component == component)
                    .then(|| (entry.page.id.clone(), root))
            })
        })
    }

    pub(super) fn live_checkpoint(&self, live: Page<A>) -> PageEdit<A> {
        self.pages
            .checkpoint(std::slice::from_ref(&self.pages.active), || {
                self.page_state(live)
            })
    }

    pub fn create_component(&mut self, mut live: Page<A>, name: String) -> Result<()> {
        ensure!(self.can_create_component(), "Invalid component selection");
        ensure!(
            !name.trim().is_empty() && name.chars().count() <= 200,
            "Invalid component name"
        );
        let before = self.live_checkpoint(live.clone());
        let roots = self.selection_ids();
        let root = if roots.len() > 1 {
            let _pause = self.history.borrow().pause_recording();
            let group = self
                .group_selection(name.clone(), GroupKind::Group)
                .context("Cannot group component layers")?;
            live.hierarchy = self.hierarchy.clone();
            live.next_id = self.next_id;
            group
        } else {
            *roots.first().unwrap()
        };
        let id = Uuid::new_v4().to_string();
        let definition = Definition {
            name,
            source: None,
            root,
            page: model::extract(&live, root)?,
        };
        self.hierarchy
            .components
            .insert(root, definition.master_binding(id.clone())?);
        self.pages.components.insert(id, definition);
        self.record_page_edit(before);
        Ok(())
    }

    /// Place content and register its definition as a single undoable edit.
    pub fn place_component(
        &mut self,
        placement: Placement<'_, A>,
        offset: Point,
        live: Page<A>,
        host: &mut impl TextHistory<T>,
    ) -> Result<usize> {
        let (id, definition) = match placement {
            Placement::Library(definition) => (Uuid::new_v4().to_string(), definition),
            Placement::Instance(id) | Placement::Main(id) | Placement::Variant(id) => {
                let definition = self.pages.components.get(id).context("Unknown component")?;
                let id = if matches!(placement, Placement::Variant(_)) {
                    Uuid::new_v4().to_string()
                } else {
                    id.to_owned()
                };
                (id, definition)
            }
        };
        let master = matches!(placement, Placement::Main(_) | Placement::Variant(_));
        ensure!(
            !master || self.component_master(&id).is_none(),
            "Duplicate main component"
        );
        let binding = definition.placement_binding(id.clone(), master, self.next_id)?;
        let root = binding.nodes[&definition.root];
        let fragment = LayerFragment::component(definition.page.clone(), definition.name.clone());
        let before = self.live_checkpoint(live);
        let paste = Paste {
            offset,
            in_place: false,
            same_document: true,
            copy_name: None,
        };
        {
            let _pause = self.history.borrow().pause_recording();
            self.insert_fragment(fragment, paste, None, host)
                .context("Cannot place component")?;
        }
        match placement {
            Placement::Library(definition) => {
                self.pages.components.insert(id, definition.clone());
            }
            Placement::Variant(original) => {
                let mut variant = self.pages.components[original].clone();
                variant.source = None;
                self.pages.add_variant(original, id.clone());
                self.pages.components.insert(id, variant);
            }
            _ => {}
        }
        self.hierarchy.components.insert(root, binding);
        self.avoid_component_nesting(root);
        self.record_page_edit(before);
        Ok(root)
    }

    pub fn detach_component(&mut self, root: usize) -> bool {
        if !self.layer_editable(root) || !self.hierarchy.components.contains_key(&root) {
            return false;
        }
        let before = self.snapshot_hierarchy();
        self.hierarchy.components.remove(&root);
        self.history.borrow_mut().record(vec![before], None);
        true
    }

    pub fn delete_component(&mut self, id: &str, live: Page<A>) -> bool {
        if !self.pages.components.contains_key(id) {
            return false;
        }
        let pages = self
            .pages
            .entries
            .iter()
            .filter(|entry| {
                entry.page.id == self.pages.active
                    || entry
                        .page
                        .hierarchy
                        .components
                        .values()
                        .any(|b| b.component == id)
            })
            .map(|entry| entry.page.id.clone())
            .collect::<Vec<_>>();
        let before = self.pages.checkpoint(&pages, || self.page_state(live));
        self.pages.components.remove(id);
        self.pages.component_sets.retain(|_, set| {
            set.variants.remove(id);
            !set.variants.is_empty()
        });
        self.hierarchy.components.retain(|_, b| b.component != id);
        for entry in &mut self.pages.entries {
            entry
                .page
                .hierarchy
                .components
                .retain(|_, b| b.component != id);
        }
        self.record_page_edit(before);
        true
    }

    pub fn rename_component(&mut self, id: &str, name: &str) -> bool {
        let name = name.trim();
        if name.is_empty()
            || name.chars().count() > 200
            || self.pages.components.get(id).is_none_or(|d| d.name == name)
        {
            return false;
        }
        let before = self.pages.checkpoint(&[], || self.pages.current().clone());
        self.pages.components.get_mut(id).unwrap().name = name.to_owned();
        self.record_page_edit(before);
        true
    }

    pub fn selected_masters(&self) -> Option<Vec<String>> {
        if self.multi_selection.len() < 2 {
            return None;
        }
        let mut ids = Vec::new();
        let mut kind = None;
        for &root in &self.multi_selection {
            let binding = self.hierarchy.components.get(&root)?;
            if !binding.master
                || !self.layer_editable(root)
                || self.pages.variant_set(&binding.component).is_some()
            {
                return None;
            }
            let definition = self.pages.components.get(&binding.component)?;
            let next = model::node_kind(&definition.page, definition.root);
            if kind.is_some_and(|kind| kind != next) {
                return None;
            }
            kind = Some(next);
            ids.push(binding.component.clone());
        }
        Some(ids)
    }

    pub fn combine_variants(&mut self) -> bool {
        let Some(components) = self.selected_masters() else {
            return false;
        };
        let before = self.pages.checkpoint(&[], || self.pages.current().clone());
        let mut set = ComponentSet {
            name: self.pages.components[&components[0]].name.clone(),
            variants: BTreeMap::new(),
        };
        for id in components {
            let name = variant_name(&self.pages.components[&id].name, &set);
            set.variants.insert(id, name);
        }
        self.pages
            .component_sets
            .insert(Uuid::new_v4().to_string(), set);
        self.record_page_edit(before);
        true
    }

    pub fn rename_variant(&mut self, component: &str, set_name: bool, name: &str) -> bool {
        let name = name.trim();
        let Some((id, set)) = self.pages.variant_set(component) else {
            return false;
        };
        if name.is_empty()
            || name.chars().count() > 200
            || (!set_name
                && set
                    .variants
                    .iter()
                    .any(|(id, value)| id != component && value == name))
        {
            return false;
        }
        if (if set_name {
            &set.name
        } else {
            &set.variants[component]
        }) == name
        {
            return true;
        }
        let id = id.clone();
        let before = self.pages.checkpoint(&[], || self.pages.current().clone());
        let set = self.pages.component_sets.get_mut(&id).unwrap();
        if set_name {
            set.name = name.to_owned();
        } else {
            set.variants.insert(component.to_owned(), name.to_owned());
        }
        self.record_page_edit(before);
        true
    }
}
