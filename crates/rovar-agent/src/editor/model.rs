use super::{Asset, Media, Page};
use crate::protocol::{self as p, Error, Result};
use rovar_core::{
    auto_layout, components,
    document::Text,
    geometry::Rect,
    layer::{LayerGroup, LayerState},
    paint::FillMode,
    presentation,
    shape::{Artboard, Shape, ShapeKind},
    text::StyledText,
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};

#[cfg(test)]
mod tests;

pub(super) struct NodeIndex {
    parents: HashMap<usize, Option<usize>>,
    children: HashMap<Option<usize>, Vec<usize>>,
    positions: HashMap<usize, usize>,
    headers: HashMap<usize, (String, String)>,
}

impl NodeIndex {
    pub fn new<A>(page: &Page<A>) -> Self {
        let mut index = Self {
            parents: HashMap::new(),
            children: HashMap::new(),
            positions: HashMap::new(),
            headers: HashMap::new(),
        };
        let objects = page
            .boards
            .iter()
            .map(|b| (b.id, None, "frame".to_owned(), b.name.clone()))
            .chain(page.shapes.iter().map(|s| {
                (
                    s.id,
                    s.board,
                    format!("{:?}", s.kind).to_lowercase(),
                    s.name.clone(),
                )
            }))
            .chain(page.texts.iter().map(|t| {
                (
                    t.id,
                    t.board,
                    "text".to_owned(),
                    t.content.chars().take(60).collect(),
                )
            }))
            .chain(
                page.hierarchy
                    .groups
                    .iter()
                    .map(|(id, g)| (*id, g.board, "group".to_owned(), g.name.clone())),
            );
        for (id, board, kind, name) in objects {
            let parent = page.hierarchy.parents.get(&id).copied().or(board);
            index.parents.insert(id, parent);
            index.children.entry(parent).or_default().push(id);
            index.headers.insert(
                id,
                (kind, page.hierarchy.names.get(&id).cloned().unwrap_or(name)),
            );
        }
        rovar_core::scene_index::sort_children(&mut index.children, &page.hierarchy.order);
        for children in index.children.values_mut() {
            index
                .positions
                .extend(children.iter().enumerate().map(|(i, id)| (*id, i)));
        }
        index
    }

    pub fn matches(&self, id: usize, name: Option<&str>, kind: Option<&str>) -> bool {
        let (node_kind, node_name) = &self.headers[&id];
        kind.is_none_or(|kind| kind == node_kind)
            && name.is_none_or(|name| node_name.to_lowercase().contains(name))
    }
}

pub fn lookup<A>(
    page: &Page<A>,
    reference: &str,
    refs: &BTreeMap<String, String>,
) -> Result<usize> {
    let value = refs.get(reference).map_or(reference, String::as_str);
    resolve(value, |uid| {
        page.identities()
            .find_map(|(id, value)| (uid == value).then_some(id))
    })
}

fn resolve(value: &str, find: impl FnOnce(uuid::Uuid) -> Option<usize>) -> Result<usize> {
    let uid = uuid::Uuid::parse_str(value)
        .map_err(|_| Error::invalid(format!("Invalid node ID or unknown reference: {value}")))?;
    find(uid).ok_or_else(|| {
        Error::new(
            "NODE_NOT_FOUND",
            format!("Node {value} does not exist on this page"),
        )
    })
}

pub(super) fn lookup_many(
    ids: &[String],
    mut identities: impl Iterator<Item = (usize, uuid::Uuid)>,
) -> Result<Vec<usize>> {
    match ids {
        [] => Ok(Vec::new()),
        [one] => Ok(vec![resolve(one, |uid| {
            identities.find_map(|(id, value)| (uid == value).then_some(id))
        })?]),
        _ => {
            let index: HashMap<_, _> = identities.map(|(id, uid)| (uid, id)).collect();
            ids.iter()
                .map(|id| resolve(id, |uid| index.get(&uid).copied()))
                .collect()
        }
    }
}

pub(super) fn editable<A: Clone>(page: &Page<A>, id: usize) -> Result<()> {
    super::interaction::editable(page, id)
}

pub(super) fn local_rect<A>(page: &Page<A>, board: Option<usize>, mut rect: Rect) -> Rect {
    if let Some(b) = board.and_then(|id| page.boards.iter().find(|b| b.id == id)) {
        rect.x -= b.rect.x;
        rect.y -= b.rect.y;
    }
    rect
}

/// Avoid serializing every existing subtree twice when appending new layers.
/// A moved frame, reparented group, or changed ancestor lock can affect its
/// descendants even when their local properties are identical.
pub(super) fn unchanged_nodes<A: Asset>(
    before: &Page<A>,
    after: &Page<A>,
    old: &NodeIndex,
    new: &NodeIndex,
    before_ids: &BTreeMap<usize, uuid::Uuid>,
    after_ids: &BTreeMap<usize, uuid::Uuid>,
) -> HashSet<usize> {
    let a = &before.hierarchy;
    let b = &after.hierarchy;
    // Interaction targets and child lists are exported as UUIDs.
    if !after.boards.starts_with(&before.boards)
        || before_ids
            .iter()
            .any(|(id, uid)| after_ids.get(id) != Some(uid))
        || a.groups.iter().any(|(id, group)| {
            b.groups.get(id) != Some(group) || old.parents[id] != new.parents[id]
        })
    {
        return HashSet::new();
    }
    let shapes = before
        .shapes
        .iter()
        .zip(&after.shapes)
        .filter_map(|(x, y)| (x == y).then_some(x.id));
    let texts = before
        .texts
        .iter()
        .zip(&after.texts)
        .filter_map(|(x, y)| (x == y).then_some(x.id));
    let mut same: HashSet<_> = shapes
        .chain(texts)
        .chain(a.groups.keys().copied())
        .chain(before.boards.iter().map(|b| b.id))
        .filter(|id| {
            old.positions[id] == new.positions[id]
                && old.parents[id] == new.parents[id]
                && old.children.get(&Some(*id)) == new.children.get(&Some(*id))
                && a.names.get(id) == b.names.get(id)
                && a.effects.get(id) == b.effects.get(id)
                && a.components.get(id) == b.components.get(id)
                && a.layouts.get(id) == b.layouts.get(id)
                && a.sizing.get(id) == b.sizing.get(id)
                && a.interactions.get(id) == b.interactions.get(id)
        })
        .collect();
    // Group bounds include the geometry of all descendants, even hidden ones.
    for (&id, &parent) in &old.parents {
        if !same.contains(&id) {
            let mut ancestor = parent;
            while let Some(group) = ancestor {
                if !same.remove(&group) {
                    break;
                }
                ancestor = old.parents[&group];
            }
        }
    }
    same
}

pub(super) fn node<A: Asset>(
    page: &Page<A>,
    id: usize,
    identities: &BTreeMap<usize, uuid::Uuid>,
    index: &NodeIndex,
) -> Value {
    let state = page.layer_state(id).unwrap();
    let (kind, name) = &index.headers[&id];
    let fill = if let Some(n) = page.boards.iter().find(|n| n.id == id) {
        n.fill_enabled.then_some((n.color, n.fill_mode))
    } else if let Some(n) = page.shapes.iter().find(|n| n.id == id) {
        (n.fill_enabled && n.can_fill()).then_some((n.color, n.fill_mode))
    } else {
        page.texts
            .iter()
            .find(|n| n.id == id)
            .map(|n| (n.styles.default.color, n.styles.default.fill_mode))
    };
    let text_info = page
        .texts
        .iter()
        .find(|n| n.id == id)
        .map(super::typography::describe);
    let mut properties = json!({
        "name":name,
        "rect":components::bounds(page,id), "opacity":state.opacity,
        "rotation":state.rotation, "hidden":state.hidden,
        "fill":fill.filter(|(_,mode)| matches!(mode,FillMode::Solid)).map(|(color,_)| format!("#{:08X}", u32::from(color))),
    });
    super::appearance::describe(page, id, &mut properties);
    if let Some(n) = page.texts.iter().find(|n| n.id == id) {
        properties["content"] = json!(n.content);
        properties["font_family"] = json!(n.styles.default.family);
        properties["font_size"] = json!(n.styles.default.size);
        properties["font_weight"] = json!(n.styles.default.weight);
        properties["italic"] = json!(n.styles.default.italic);
        properties["underline"] = json!(n.styles.default.underline);
        properties["strikethrough"] = json!(n.styles.default.strikethrough);
        let style = &text_info.as_ref().unwrap()["default_style"];
        for key in [
            "line_height",
            "letter_spacing",
            "text_align",
            "vertical_align",
        ] {
            properties[key] = style[key].clone();
        }
        properties["text_paint"] = style["paint"].clone();
    }
    if let Some(n) = page
        .shapes
        .iter()
        .find(|n| n.id == id && n.kind == ShapeKind::Bezier)
    {
        properties["path"] = json!({"closed": n.closed, "nodes": n.nodes.0.iter().map(|n| json!({
            "anchor":{"x":n.anchor.x,"y":n.anchor.y},
            "incoming":{"x":n.incoming.x,"y":n.incoming.y},
            "outgoing":{"x":n.outgoing.x,"y":n.outgoing.y},"smooth":n.smooth
        })).collect::<Vec<_>>()});
    }
    if let Some(n) = page
        .shapes
        .iter()
        .find(|n| n.id == id && n.kind == ShapeKind::Rectangle)
    {
        properties["radius"] = json!(n.radius);
    }
    if let Some(layout) = page.hierarchy.layouts.get(&id) {
        properties["layout"] = json!({"direction":format!("{:?}",layout.axis).to_lowercase(),
            "columns":layout.columns,"column_width":layout.column_width,"wrap":layout.wrap,"line_gap":layout.line_gap,
            "gap":layout.gap,"padding":layout.padding,
            "main_align":format!("{:?}",layout.main).to_lowercase(),
            "cross_align":format!("{:?}",layout.cross).to_lowercase()});
    }
    super::layout::describe(page, id, &mut properties);
    let asset = page
        .shapes
        .iter()
        .find(|node| node.id == id)
        .and_then(|node| node.asset.as_ref())
        .map(|asset| {
            let mut info = json!({"name":asset.name(),"hash":asset.hash,"width":asset.width,"height":asset.height});
            if let Some(editable) = asset.content().and_then(Media::svg_editability) {
                info["svg_editable"] = json!(editable.is_ok());
                info["svg_conversion_error"] = json!(editable.err());
            }
            info
        });
    let editable = editable(page, id).is_ok();
    json!({"id":identities[&id],"type":kind,"asset":asset,
        "text":text_info,
        "color_style_bindings":super::colors::bindings(page,id),
        "sibling_index":index.positions[&id],
        "children":index.children.get(&Some(id)).into_iter().flatten().map(|id|identities[id]).collect::<Vec<_>>(),
        "mask_source_id":page.hierarchy.groups.get(&id).and_then(|g|g.mask).and_then(|id|identities.get(&id)),
        "boolean_operation":page.hierarchy.groups.get(&id).and_then(|g|g.boolean),
        "component":page.hierarchy.components.get(&id).map(|binding|json!({"id":binding.component,"master":binding.master})),
        "parent_id":index.parents[&id].and_then(|id| identities.get(&id)),
        "locked":state.locked,"editable":editable,"properties":properties,
        "interaction_editable":editable,
        "action_properties":presentation::property::defaults(page,id),
        "interactions":super::interaction::describe(page,id,identities)})
}

pub(super) fn object_name(kind: &'static str, id: usize) -> String {
    rovar_i18n::message(
        "object-name",
        &[("kind", rovar_i18n::t(kind).into()), ("id", id.to_string())],
    )
}

pub(super) fn apply<A: Asset>(
    page: &mut Page<A>,
    op: p::Operation<A>,
    refs: &mut BTreeMap<String, String>,
) -> Result<()> {
    match op {
        p::Operation::EditText {
            id,
            start,
            end,
            content,
            style,
        } => {
            let id = lookup(page, &id, refs)?;
            super::typography::edit(page, id, start, end, content, style)?;
        }
        p::Operation::Reparent { id, parent, before } => {
            let id = lookup(page, &id, refs)?;
            let parent = parent
                .as_deref()
                .map(|id| lookup(page, id, refs))
                .transpose()?;
            let before = before
                .as_deref()
                .map(|id| lookup(page, id, refs))
                .transpose()?;
            super::structure::reparent(page, id, parent, before)?;
        }
        p::Operation::Duplicate {
            id,
            reference,
            offset,
        } => {
            validate_reference(&reference, refs)?;
            let id = lookup(page, &id, refs)?;
            let root = super::structure::duplicate(page, id, offset)?;
            refs.insert(reference, page.node_ids()[&root].to_string());
        }
        p::Operation::SetMask { id, source } => {
            let id = lookup(page, &id, refs)?;
            let source = source
                .as_deref()
                .map(|id| lookup(page, id, refs))
                .transpose()?;
            super::structure::set_mask(page, id, source)?;
        }
        p::Operation::SetBoolean { id, operation } => {
            let id = lookup(page, &id, refs)?;
            super::structure::set_boolean(page, id, operation)?;
        }
        p::Operation::DetachComponent { id } => {
            let id = lookup(page, &id, refs)?;
            editable(page, id)?;
            if page.hierarchy.components.remove(&id).is_none() {
                return Err(Error::invalid("Detach requires a component root"));
            }
        }
        p::Operation::CreateComponent { .. }
        | p::Operation::InstantiateComponent { .. }
        | p::Operation::ResetComponent { .. }
        | p::Operation::CreateColorStyle { .. }
        | p::Operation::UpdateColorStyle { .. }
        | p::Operation::DeleteColorStyle { .. }
        | p::Operation::BindColorStyle { .. }
        | p::Operation::CreateVariantSet { .. }
        | p::Operation::AddVariant { .. }
        | p::Operation::RenameVariantSet { .. }
        | p::Operation::RenameVariant { .. }
        | p::Operation::SwitchVariant { .. } => {
            return Err(Error::invalid(
                "Component operation requires document context",
            ));
        }
        p::Operation::SetInteraction { .. }
        | p::Operation::SetPrototype { .. }
        | p::Operation::SetStartFrame { .. }
        | p::Operation::Import { .. }
        | p::Operation::ReplaceSource { .. } => {
            return Err(Error::invalid(
                "Interaction operation requires document context",
            ));
        }
        p::Operation::Create {
            reference,
            kind,
            parent,
            properties,
        } => {
            validate_reference(&reference, refs)?;
            let parent = parent
                .as_deref()
                .map(|id| lookup(page, id, refs))
                .transpose()?;
            if let Some(parent) = parent {
                editable(page, parent)?;
                if !page.boards.iter().any(|n| n.id == parent)
                    && !page.hierarchy.groups.contains_key(&parent)
                {
                    return Err(Error::invalid("Parent must be a frame or group"));
                }
            }
            if matches!(kind, p::NodeType::Frame) && parent.is_some() {
                return Err(Error::new(
                    "UNSUPPORTED",
                    "New frames must be at the page root",
                ));
            }
            let world: Rect = properties
                .rect
                .ok_or_else(|| Error::invalid("Create requires rect"))?
                .into();
            validate_rect(world)?;
            let board = parent.and_then(|p| {
                if page.boards.iter().any(|n| n.id == p) {
                    Some(p)
                } else {
                    page.board(p)
                }
            });
            let rect = local_rect(page, board, world);
            let id = page.next_id;
            page.next_id = id
                .checked_add(1)
                .ok_or_else(|| Error::invalid("Node limit reached"))?;
            let uid = uuid::Uuid::new_v4();
            match kind {
                p::NodeType::Frame => page.boards.push(Artboard {
                    fill_enabled: true,
                    fill_opacity: 1.,
                    fill_hidden: false,
                    fill_layers: Vec::new(),
                    uid,
                    id,
                    rect,
                    layer: Default::default(),
                    name: "Frame".into(),
                    color: rovar_core::paint::rgb(0xffffff),
                    color_style: None,
                    fill_mode: FillMode::Solid,
                    gradient: Default::default(),
                    image_fill: Default::default(),
                }),
                p::NodeType::Rectangle | p::NodeType::Ellipse | p::NodeType::Bezier => {
                    let (shape_kind, label) = match kind {
                        p::NodeType::Rectangle => (ShapeKind::Rectangle, "shape-rectangle"),
                        p::NodeType::Ellipse => (ShapeKind::Ellipse, "shape-ellipse"),
                        _ => {
                            if properties.path.is_none() {
                                return Err(Error::invalid("Bezier creation requires path"));
                            }
                            (ShapeKind::Bezier, "tool-pen")
                        }
                    };
                    page.shapes.push(Shape::named(
                        uid,
                        object_name(label, id),
                        id,
                        board,
                        shape_kind,
                        rect,
                    ));
                }
                p::NodeType::Text => page.texts.push(Text {
                    uid,
                    id,
                    board,
                    rect,
                    layer: Default::default(),
                    content: String::new(),
                    styles: StyledText::default(),
                }),
                p::NodeType::Group => {
                    page.hierarchy.groups.insert(
                        id,
                        LayerGroup {
                            uid,
                            board,
                            name: "Group".into(),
                            layer: Default::default(),
                            mask: None,
                            boolean: None,
                        },
                    );
                }
            }
            if let Some(parent) = parent.filter(|id| page.hierarchy.groups.contains_key(id)) {
                page.hierarchy.parents.insert(id, parent);
            }
            page.hierarchy.order.push(id);
            update(page, id, properties, true)?;
            refs.insert(reference, uid.to_string());
        }
        p::Operation::Update { id, properties } => {
            let id = lookup(page, &id, refs)?;
            editable(page, id)?;
            update(page, id, properties, false)?;
        }
        p::Operation::Delete { id } => {
            let id = lookup(page, &id, refs)?;
            let removed = components::subtree(page, id);
            for id in &removed {
                editable(page, *id)?;
            }
            page.remove_layers(&removed);
        }
    }
    Ok(())
}

pub(super) fn validate_reference(reference: &str, refs: &BTreeMap<String, String>) -> Result<()> {
    if !reference.starts_with('$')
        || reference.len() < 2
        || reference.len() > 80
        || refs.contains_key(reference)
    {
        return Err(Error::invalid("ref must be a unique $name (2 to 80 bytes)"));
    }
    Ok(())
}

pub(super) fn validate_rect(r: Rect) -> Result<()> {
    if ![r.x, r.y, r.width, r.height]
        .iter()
        .all(|v| v.is_finite() && v.abs() <= 1_000_000.)
        || !(1. ..=100_000.).contains(&r.width)
        || !(1. ..=100_000.).contains(&r.height)
    {
        return Err(Error::invalid(
            "rect requires finite coordinates and sizes in [1, 100000]",
        ));
    }
    Ok(())
}

fn update<A: Asset>(
    page: &mut Page<A>,
    id: usize,
    props: p::Properties,
    creating: bool,
) -> Result<()> {
    let is_group = page.hierarchy.groups.contains_key(&id);
    let is_text = page.texts.iter().any(|n| n.id == id);
    let is_frame = page.boards.iter().any(|n| n.id == id);
    if let Some(path) = &props.path {
        super::structure::set_path(page, id, path)?;
    }
    super::appearance::apply(page, id, &props)?;
    if !is_text
        && (props.content.is_some()
            || props.font_size.is_some()
            || props.font_family.is_some()
            || props.font_weight.is_some()
            || props.italic.is_some()
            || props.underline.is_some()
            || props.strikethrough.is_some()
            || props.line_height.is_some()
            || props.letter_spacing.is_some()
            || props.text_align.is_some()
            || props.vertical_align.is_some()
            || props.text_paint.is_some())
    {
        return Err(Error::invalid("Text properties require a text node"));
    }
    if props.radius.is_some()
        && !page
            .shapes
            .iter()
            .any(|n| n.id == id && n.kind == ShapeKind::Rectangle)
    {
        return Err(Error::invalid("radius requires a rectangle"));
    }
    if is_group && props.fill.is_some() {
        return Err(Error::invalid("Groups have no fill"));
    }
    if props.fill.is_some()
        && page
            .shapes
            .iter()
            .any(|shape| shape.id == id && !shape.can_fill())
    {
        return Err(Error::invalid("This shape does not support a solid fill"));
    }
    if props.layout.is_some() && props.remove_layout {
        return Err(Error::invalid("layout conflicts with remove_layout"));
    }
    if (props.layout.is_some() || props.remove_layout) && !(is_group || is_frame) {
        return Err(Error::invalid("Layout requires a frame or group"));
    }
    if let Some(name) = &props.name
        && (name.trim().is_empty() || name.chars().count() > 200)
    {
        return Err(Error::invalid("name must contain 1 to 200 characters"));
    }
    for (value, min, max, name) in [
        (props.opacity, 0., 1., "opacity"),
        (props.rotation, -36000., 36000., "rotation"),
        (props.radius, 0., 100000., "radius"),
        (props.font_size, 1., 1000., "font_size"),
        (props.font_weight, 100., 900., "font_weight"),
    ] {
        if value.is_some_and(|v| !v.is_finite() || !(min..=max).contains(&v)) {
            return Err(Error::invalid(format!("Invalid {name}")));
        }
    }
    let color = props
        .fill
        .as_ref()
        .map(|value| {
            if value.len() != 9 || !value.starts_with('#') {
                return Err(Error::invalid("fill must be #RRGGBBAA"));
            }
            u32::from_str_radix(&value[1..], 16)
                .map(rovar_core::paint::rgba)
                .map_err(|_| Error::invalid("Invalid fill color"))
        })
        .transpose()?;
    if props.remove_layout {
        page.hierarchy.layouts.remove(&id);
        if page.hierarchy.groups.contains_key(&id)
            && let Some(interaction) = page.hierarchy.interactions.get_mut(&id)
        {
            interaction.scroll = presentation::ScrollAxis::None;
            if interaction.is_empty() {
                page.hierarchy.interactions.remove(&id);
            }
        }
    }
    super::layout::sizing(page, id, &props)?;
    if let Some(rect) = props.rect {
        let rect: Rect = rect.into();
        validate_rect(rect)?;
        if !creating
            && page
                .parent(id)
                .is_some_and(|p| page.hierarchy.layouts.contains_key(&p))
            && !page.hierarchy.sizing.get(&id).is_some_and(|s| s.absolute)
        {
            return Err(Error::new(
                "LAYOUT_CONTROLLED",
                "Node geometry is controlled by parent auto layout",
            ));
        }
        if !creating
            && is_group
            && !page.hierarchy.layouts.contains_key(&id)
            && props.layout.is_none()
        {
            super::geometry::transform_group(page, id, rect)?;
        }
        let rect = local_rect(page, page.board(id), rect);
        if let Some(n) = page.boards.iter_mut().find(|n| n.id == id) {
            n.rect = rect;
        }
        if let Some(n) = page.shapes.iter_mut().find(|n| n.id == id) {
            n.rect = rect;
        }
        if let Some(n) = page.texts.iter_mut().find(|n| n.id == id) {
            n.rect = rect;
        }
        if let Some(n) = page.hierarchy.layouts.get_mut(&id) {
            n.frame = rect;
        }
    }
    if let Some(layout) = &props.layout {
        let frame = match (props.rect, page.hierarchy.layouts.get(&id)) {
            (Some(rect), _) => local_rect(page, page.board(id), rect.into()),
            (None, Some(layout)) => layout.frame,
            (None, None) => {
                let bounds = components::bounds(page, id)
                    .ok_or_else(|| Error::invalid("Layout requires rect"))?;
                local_rect(page, page.board(id), bounds)
            }
        };
        validate_rect(frame)?;
        let align = |v| match v {
            p::Align::Start => auto_layout::Align::Start,
            p::Align::Center => auto_layout::Align::Center,
            p::Align::End => auto_layout::Align::End,
        };
        let mut container = auto_layout::Container::new(frame);
        container.axis = match layout.direction {
            p::Axis::Horizontal => auto_layout::Axis::Horizontal,
            p::Axis::Vertical => auto_layout::Axis::Vertical,
            p::Axis::Grid => auto_layout::Axis::Grid,
        };
        container.columns = layout.columns;
        container.column_width = layout.column_width;
        container.wrap = layout.wrap;
        container.line_gap = layout.line_gap;
        container.gap = layout.gap;
        container.padding = layout.padding;
        container.main = align(layout.main_align);
        container.cross = align(layout.cross_align);
        page.hierarchy.layouts.insert(id, container);
    }
    super::layout::constraints(page, id, &props)?;
    if let Some(name) = &props.name {
        page.hierarchy.names.insert(id, name.clone());
        if let Some(n) = page.boards.iter_mut().find(|n| n.id == id) {
            n.name = name.clone();
        }
        if let Some(n) = page.shapes.iter_mut().find(|n| n.id == id) {
            n.name = name.clone();
        }
        if let Some(n) = page.hierarchy.groups.get_mut(&id) {
            n.name = name.clone();
        }
    }
    if let Some(n) = page.boards.iter_mut().find(|n| n.id == id) {
        if let Some(color) = color {
            n.fill_enabled = true;
            n.color = color;
            n.color_style = None;
            n.fill_mode = FillMode::Solid;
        }
        patch_layer(&mut n.layer, &props);
    }
    if let Some(n) = page.shapes.iter_mut().find(|n| n.id == id) {
        if let Some(color) = color {
            n.color = color;
            n.color_style = None;
            n.fill_mode = FillMode::Solid;
            n.fill_enabled = true;
        }
        if let Some(radius) = props.radius {
            n.radius = radius;
            n.independent_corners = false;
            n.corners = None;
        }
        patch_layer(&mut n.layer, &props);
    }
    if let Some(n) = page.hierarchy.groups.get_mut(&id) {
        patch_layer(&mut n.layer, &props);
    }
    if let Some(n) = page.texts.iter_mut().find(|n| n.id == id) {
        patch_layer(&mut n.layer, &props);
        super::typography::whole(page, id, &props)?;
    }
    Ok(())
}

fn patch_layer(layer: &mut LayerState, props: &p::Properties) {
    if let Some(value) = props.blend {
        layer.blend = value;
    }
    if let Some(value) = props.opacity {
        layer.opacity = value;
    }
    if let Some(value) = props.rotation {
        layer.rotation = value;
    }
    if let Some(value) = props.hidden {
        layer.hidden = value;
    }
}

/// Layout and container changes must not indirectly mutate protected descendants.
pub(super) fn protect<A: Asset>(before: &Page<A>, after: &Page<A>) -> Result<()> {
    if !before.boards.iter().any(|n| n.layer.locked)
        && !before.shapes.iter().any(|n| n.layer.locked)
        && !before.texts.iter().any(|n| n.layer.locked)
        && !before.hierarchy.groups.values().any(|n| n.layer.locked)
    {
        return Ok(());
    }
    let previous = before.node_ids();
    let remaining = after.node_ids();
    let mut indices = None;
    for id in previous.keys().copied() {
        let Err(error) = editable(before, id) else {
            continue;
        };
        let unchanged = remaining.contains_key(&id) && {
            let (before_index, after_index) =
                indices.get_or_insert_with(|| (NodeIndex::new(before), NodeIndex::new(after)));
            let mut old = node(before, id, &previous, before_index);
            let mut new = node(after, id, &remaining, after_index);
            old.as_object_mut().unwrap().remove("sibling_index");
            new.as_object_mut().unwrap().remove("sibling_index");
            old == new
        };
        if !unchanged {
            return Err(error);
        }
    }
    Ok(())
}
