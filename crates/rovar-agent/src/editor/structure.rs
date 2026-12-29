use super::{Asset, Page, model};
use crate::protocol::{self as p, Error, Result};
use rovar_core::{bezier, boolean, components, shape::ShapeKind};
use std::collections::BTreeSet;

pub(super) fn validate<A: Asset>(page: &Page<A>) -> Result<()> {
    for (id, group) in &page.hierarchy.groups {
        if let Some(source) = group.mask
            && !(boolean::is_boolean(&page.hierarchy, source)
                || page
                    .shapes
                    .iter()
                    .any(|s| s.id == source && boolean::supported(s)))
        {
            return Err(Error::invalid("Mask source must remain a closed vector"));
        }
        if group.boolean.is_some()
            && (group.mask.is_some()
                || page.hierarchy.layouts.contains_key(id)
                || components::ids(page).iter().any(|child| {
                    page.parent(*child) == Some(*id)
                        && !(boolean::is_boolean(&page.hierarchy, *child)
                            || page
                                .shapes
                                .iter()
                                .any(|s| s.id == *child && boolean::supported(s)))
                }))
        {
            return Err(Error::invalid(
                "Boolean operands must remain closed vectors",
            ));
        }
    }
    Ok(())
}

fn point(value: p::Point) -> Result<rovar_core::geometry::Point> {
    if [value.x, value.y]
        .iter()
        .any(|v| !v.is_finite() || v.abs() > 1_000_000.)
    {
        return Err(Error::invalid(
            "Coordinates must be finite and within +/-1000000",
        ));
    }
    Ok(rovar_core::geometry::point(value.x, value.y))
}

pub(super) fn set_path<A: Asset>(page: &mut Page<A>, id: usize, path: &p::Path) -> Result<()> {
    if !(2..=4096).contains(&path.nodes.len()) {
        return Err(Error::invalid("A path requires 2 to 4096 nodes"));
    }
    let nodes = path
        .nodes
        .iter()
        .map(|n| {
            Ok(bezier::Node {
                anchor: point(n.anchor)?,
                incoming: point(n.incoming.unwrap_or(n.anchor))?,
                outgoing: point(n.outgoing.unwrap_or(n.anchor))?,
                smooth: n.smooth,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let shape = page
        .shapes
        .iter_mut()
        .find(|s| s.id == id && s.kind == ShapeKind::Bezier)
        .ok_or_else(|| Error::invalid("path requires a bezier node"))?;
    shape.nodes = rovar_core::bezier::Nodes(std::sync::Arc::new(nodes));
    shape.closed = path.closed;
    Ok(())
}

fn subtree_editable<A: Asset>(page: &Page<A>, id: usize) -> Result<BTreeSet<usize>> {
    let ids = components::subtree(page, id);
    for id in &ids {
        model::editable(page, *id)?;
    }
    Ok(ids)
}

fn reparent_error(error: rovar_core::layer::reparent::ReparentError) -> Error {
    use rovar_core::layer::reparent::ReparentError::*;
    match error {
        MissingLayer => Error::invalid("Node does not exist"),
        Locked => Error::new("LOCKED", "Node or ancestor is locked"),
        Cycle => Error::invalid("A subtree cannot be parented to itself or a descendant"),
        InstanceBoundary => Error::new(
            "COMPONENT_BOUNDARY",
            "Detach the instance before moving its members outside the instance",
        ),
        NestedComponent => Error::invalid("Nested components are not supported"),
        InvalidParent => Error::invalid("Parent must be a frame or group"),
        NestedBoard => Error::invalid("Frames cannot be nested inside frames"),
        InvalidSibling => Error::invalid("before must be a different sibling at the destination"),
    }
}

pub(super) fn reparent<A: Clone>(
    page: &mut Page<A>,
    id: usize,
    parent: Option<usize>,
    before: Option<usize>,
) -> Result<()> {
    page.reparent(id, parent, before).map_err(reparent_error)
}

pub(super) fn duplicate<A: Asset>(
    page: &mut Page<A>,
    id: usize,
    offset: p::Point,
) -> Result<usize> {
    let offset = point(offset)?;
    subtree_editable(page, id)?;
    let parent = page.parent(id);
    let (fragment, root) = page
        .duplicate_fragment(id, offset)
        .map_err(|e| Error::invalid(e.to_string()))?;
    page.append_fragment(fragment);
    reparent(page, root, parent, None)?;
    Ok(root)
}

pub(super) fn set_mask<A: Asset>(
    page: &mut Page<A>,
    id: usize,
    source: Option<usize>,
) -> Result<()> {
    model::editable(page, id)?;
    let group = page
        .hierarchy
        .groups
        .get(&id)
        .ok_or_else(|| Error::invalid("Mask requires a group"))?;
    if let Some(source) = source {
        model::editable(page, source)?;
        if group.boolean.is_some()
            || page.hierarchy.layouts.contains_key(&id)
            || page.hierarchy.parents.get(&source) != Some(&id)
            || !(boolean::is_boolean(&page.hierarchy, source)
                || page
                    .shapes
                    .iter()
                    .any(|s| s.id == source && boolean::supported(s)))
        {
            return Err(Error::invalid(
                "Mask source must be a closed vector direct child; remove boolean/auto layout first",
            ));
        }
    }
    page.hierarchy.groups.get_mut(&id).unwrap().mask = source;
    Ok(())
}

pub(super) fn set_boolean<A: Asset>(
    page: &mut Page<A>,
    id: usize,
    operation: Option<boolean::Operation>,
) -> Result<()> {
    model::editable(page, id)?;
    let group = page
        .hierarchy
        .groups
        .get(&id)
        .ok_or_else(|| Error::invalid("Boolean requires a group"))?;
    if operation.is_some() {
        let children: Vec<_> = components::ids(page)
            .into_iter()
            .filter(|child| page.parent(*child) == Some(id))
            .collect();
        if group.mask.is_some()
            || page.hierarchy.layouts.contains_key(&id)
            || children.len() < 2
            || children.iter().any(|id| {
                !(boolean::is_boolean(&page.hierarchy, *id)
                    || page
                        .shapes
                        .iter()
                        .any(|s| s.id == *id && boolean::supported(s)))
            })
        {
            return Err(Error::invalid(
                "Boolean groups require at least two closed vector operands and no mask or auto layout",
            ));
        }
        for child in children {
            model::editable(page, child)?;
        }
    }
    page.hierarchy.groups.get_mut(&id).unwrap().boolean = operation;
    Ok(())
}

pub(super) fn create_component<A: Asset>(
    page: &mut Page<A>,
    definitions: &mut components::Definitions<A>,
    id: usize,
    name: String,
) -> Result<String> {
    let ids = subtree_editable(page, id)?;
    let mut ancestor = page.parent(id);
    while let Some(id) = ancestor {
        if page.hierarchy.components.contains_key(&id) {
            return Err(Error::invalid("Nested components are not supported"));
        }
        ancestor = page.parent(id);
    }
    if name.trim().is_empty()
        || name.chars().count() > 200
        || ids
            .iter()
            .any(|id| page.hierarchy.components.contains_key(id))
    {
        return Err(Error::invalid(
            "Component requires a name and an unbound subtree",
        ));
    }
    let template = components::extract(page, id).map_err(|e| Error::invalid(e.to_string()))?;
    let component = uuid::Uuid::new_v4().to_string();
    let definition = components::Definition {
        name,
        source: None,
        root: id,
        page: template,
    };
    let binding = definition
        .master_binding(component.clone())
        .map_err(|e| Error::invalid(e.to_string()))?;
    page.hierarchy.components.insert(id, binding);
    definitions.insert(component.clone(), definition);
    Ok(component)
}

pub fn instantiate<A: Clone + PartialEq + rovar_core::presentation::paint::ImageAsset>(
    page: &mut Page<A>,
    definition: &components::Definition<Page<A>>,
    component: String,
    parent: Option<usize>,
    position: p::Point,
) -> Result<usize> {
    let position = point(position)?;
    if let Some(parent) = parent {
        model::editable(page, parent)?;
    }
    page.hierarchy
        .container_board(&page.boards, parent)
        .map_err(reparent_error)?;
    let binding = definition
        .placement_binding(component, false, page.next_id)
        .map_err(|e| Error::invalid(e.to_string()))?;
    page.next_id += binding.nodes.len();
    let mut fragment = components::place(
        &definition.page,
        &binding.nodes,
        [position.x, position.y],
        None,
    );
    fragment.renew_node_ids();
    let root = binding.nodes[&definition.root];
    fragment.hierarchy.components.insert(root, binding);
    page.append_fragment(fragment);
    reparent(page, root, parent, None)?;
    Ok(root)
}
