use super::*;
use rovar_core::{
    auto_layout::resolve_page, components, paint::styles, presentation::property::Property,
};

impl<H: Inspect> Session<H> {
    /// Resolve reads and repeat requests without acquiring a write handle.
    pub fn query(
        &self,
        request: &Request,
        active_tab: bool,
        busy: bool,
    ) -> Result<Option<p::Reply<H::Backend>>> {
        if request.session_id.as_deref() != Some(self.0.state().id()) {
            return Err(Error::new(
                "SESSION_CLOSED",
                "Session changed; call session.describe",
            ));
        }
        if let Some(receipt) = self.0.state().receipts.get(&request.request_id) {
            if receipt.fingerprint != fingerprint(request)? {
                return Err(Error::new(
                    "REQUEST_ID_REUSED",
                    "Use a new request_id for a different request",
                ));
            }
            let data = receipt.result.clone();
            return Ok(Some(p::Reply::Read(Box::new(move || {
                serde_json::from_slice(&data).map_err(|e| Error::new("INTERNAL", e.to_string()))
            }))));
        }
        if busy {
            return Err(Error::new(
                "BUSY",
                "Finish the current editor interaction before requesting a snapshot or edit",
            ));
        }
        if !active_tab
            && matches!(
                request.method.as_str(),
                "pages.activate"
                    | "selection.set"
                    | "canvas.focus"
                    | "canvas.fit"
                    | "document.undo"
                    | "document.redo"
            )
        {
            return Err(Error::new(
                "TAB_NOT_ACTIVE",
                "Call tabs.activate before changing the view",
            ));
        }
        match request.method.as_str() {
            "components.list" => {
                let _: p::Empty = p::parse(request.params.clone())?;
                let mut result = variants::describe(self.0.editor());
                result["revision"] = json!(self.document_revision().to_string());
                Ok(p::Reply::Ready(result))
            }
            "colors.list" => {
                let _: p::Empty = p::parse(request.params.clone())?;
                Ok(p::Reply::Ready(
                    json!({"revision":self.document_revision().to_string(),"styles":colors::describe(&self.pages.colors)}),
                ))
            }
            "pages.list" => {
                let _: p::Empty = p::parse(request.params.clone())?;
                Ok(p::Reply::Ready(self.agent_page_list()))
            }
            "nodes.get" | "nodes.find" => {
                let params: p::Read = p::parse(request.params.clone())?;
                self.agent_guard(&params.page_id, &params.revision)?;
                if params.limit == 0
                    || params.limit > p::MAX_NODES
                    || params.ids.len() > p::MAX_NODES
                {
                    return Err(Error::invalid(
                        "Read limit and ID count must not exceed 200",
                    ));
                }
                if request.method == "nodes.get"
                    && (params.name.is_some() || params.node_type.is_some())
                {
                    return Err(Error::invalid("Use nodes.find for name/type filters"));
                }
                let page = self.agent_page(&params.page_id);
                let sets = self.pages.component_sets.clone();
                Ok(p::Reply::Read(Box::new(move || read_nodes(page, params, &sets))))
            }
            "canvas.capture" => self.agent_capture(p::parse(request.params.clone())?),
            _ => return Ok(None),
        }
        .map(Some)
    }

    pub(super) fn agent_guard(&self, page: &str, revision: &str) -> Result<()> {
        if !self.pages.entries.iter().any(|entry| entry.page.id == page) {
            return Err(Error::new(
                "PAGE_NOT_FOUND",
                "Page no longer exists; call pages.list",
            ));
        }
        if revision != self.document_revision().to_string() {
            return Err(Error::new(
                "REVISION_CONFLICT",
                format!(
                    "Current revision is {}; reread before editing",
                    self.document_revision()
                ),
            ));
        }
        Ok(())
    }
}

fn read_nodes<A: Asset>(
    page: Page<A>,
    params: p::Read,
    sets: &rovar_core::document::Sets,
) -> Result<Value> {
    let identities = page.node_ids();
    let mut ids = if params.ids.is_empty() {
        identities.keys().copied().collect::<Vec<_>>()
    } else {
        model::lookup_many(&params.ids, page.identities())?
    };
    let ranks: BTreeMap<_, _> = page
        .hierarchy
        .order
        .iter()
        .enumerate()
        .map(|(i, id)| (*id, i))
        .collect();
    ids.sort_by_key(|id| ranks.get(id).map_or((1, *id), |i| (0, *i)));
    let index = model::NodeIndex::new(&page);
    let name = params.name.as_ref().map(|name| name.to_lowercase());
    ids.retain(|id| index.matches(*id, name.as_deref(), params.node_type.as_deref()));
    let total = ids.len();
    let nodes: Vec<_> = ids
        .into_iter()
        .skip(params.offset)
        .take(params.limit)
        .map(|id| {
            let mut node = model::node(&page, id, &identities, &index);
            node["available_variants"] = json!(
                interaction::variants(&page, id, sets)
                    .into_iter()
                    .map(|(id, name)| json!({"id":id,"name":name}))
                    .collect::<Vec<_>>()
            );
            node
        })
        .collect();
    let end = params.offset.saturating_add(params.limit).min(total);
    let mut result = json!({"revision":params.revision,"page_id":page.id,
        "total":total,"next_offset":(end<total).then_some(end)});
    result["nodes"] = Value::Array(nodes);
    Ok(result)
}

impl<H: Host> Session<H> {
    pub fn request(
        &mut self,
        request: &Request,
        imports: Option<&Prepared<H::Backend>>,
        active_tab: bool,
        busy: bool,
    ) -> Result<p::Reply<H::Backend>> {
        if let Some(reply) = self.query(request, active_tab, busy)? {
            return Ok(reply);
        }
        match request.method.as_str() {
            "pages.apply" => self.agent_apply_pages(request),
            "pages.activate" => self.agent_activate_page(request),
            "document.apply" => self.agent_apply(request, imports),
            "document.undo" | "document.redo" => self.agent_history(request),
            "selection.set" | "canvas.focus" | "canvas.fit" => self
                .agent_view_request(&request.method, p::parse(request.params.clone())?)
                .map(p::Reply::Ready),
            _ => Err(Error::new(
                "UNSUPPORTED",
                "Unknown method; call session.describe",
            )),
        }
    }

    fn agent_apply(
        &mut self,
        request: &Request,
        imports: Option<&Prepared<H::Backend>>,
    ) -> Result<p::Reply<H::Backend>> {
        let params: p::Apply<MediaAsset<H::Backend>> = p::parse(request.params.clone())?;
        self.agent_guard(&params.page_id, &params.base_revision)?;
        if params.operations.is_empty() || params.operations.len() > p::MAX_OPERATIONS {
            return Err(Error::invalid("operations must contain 1 to 128 entries"));
        }
        if self.0.state().receipts.len() >= p::MAX_RECEIPTS {
            return Err(Error::new(
                "LIMIT_REACHED",
                "Session receipt capacity reached; reopen the document for a new session",
            ));
        }
        if imports.is_none() {
            let sources: Vec<_> = params
                .operations
                .iter()
                .enumerate()
                .filter_map(|(index, operation)| {
                    if let p::Operation::Import { source, .. }
                    | p::Operation::ReplaceSource { source, .. } = operation
                    {
                        Some((index, source.clone()))
                    } else {
                        None
                    }
                })
                .collect();
            if !sources.is_empty() {
                return Ok(p::Reply::PrepareImports(sources));
            }
        }
        let before_pages = self.agent_pages();
        let page_index = before_pages
            .iter()
            .position(|p| p.id == params.page_id)
            .expect("validated page");
        let original = &before_pages[page_index];
        let mut page = original.clone();
        let mut refs = BTreeMap::new();
        let mut component_refs = BTreeMap::new();
        let mut set_refs = BTreeMap::new();
        let mut sets = self.pages.component_sets.clone();
        let mut color_refs = BTreeMap::new();
        let mut palette = self.pages.colors.clone();
        let mut definitions = self.pages.components.clone();
        for (index, mut op) in params.operations.into_iter().enumerate() {
            let references = match &op {
                p::Operation::Create { reference, .. }
                | p::Operation::Import { reference, .. }
                | p::Operation::Duplicate { reference, .. }
                | p::Operation::CreateComponent { reference, .. }
                | p::Operation::InstantiateComponent { reference, .. }
                | p::Operation::CreateVariantSet { reference, .. }
                | p::Operation::CreateColorStyle { reference, .. } => vec![reference],
                p::Operation::AddVariant {
                    reference,
                    component_ref,
                    ..
                } => vec![reference, component_ref],
                _ => vec![],
            };
            let mut seen = std::collections::BTreeSet::new();
            for reference in references {
                model::validate_reference(reference, &refs)
                    .and_then(|()| model::validate_reference(reference, &component_refs))
                    .and_then(|()| model::validate_reference(reference, &color_refs))
                    .and_then(|()| model::validate_reference(reference, &set_refs))
                    .and_then(|()| {
                        if seen.insert(reference) {
                            Ok(())
                        } else {
                            Err(Error::invalid("Batch references must be distinct"))
                        }
                    })
                    .map_err(|mut e| {
                        e.operation = Some(index);
                        e
                    })?;
            }
            let props = match &op {
                p::Operation::Create { properties, .. }
                | p::Operation::Update { properties, .. } => Some(properties),
                _ => None,
            };
            let families = match &op {
                p::Operation::EditText { style, .. } => style
                    .as_ref()
                    .and_then(|s| s.font_family.as_ref())
                    .into_iter()
                    .collect::<Vec<_>>(),
                p::Operation::SetInteraction { action, .. } => action
                    .steps()
                    .iter()
                    .filter_map(|a| match a {
                        p::interaction::Action::SetProperty {
                            property: Property::FontFamily(family),
                            ..
                        } => Some(family),
                        _ => None,
                    })
                    .collect(),
                _ => props
                    .and_then(|p| p.font_family.as_ref())
                    .into_iter()
                    .collect(),
            };
            for family in families {
                if !self.0.has_font(family) {
                    let mut error = Error::new(
                        "FONT_NOT_FOUND",
                        format!("Font family is unavailable: {family}"),
                    );
                    error.operation = Some(index);
                    return Err(error);
                }
            }
            let result = if matches!(
                op,
                p::Operation::CreateColorStyle { .. }
                    | p::Operation::UpdateColorStyle { .. }
                    | p::Operation::DeleteColorStyle { .. }
                    | p::Operation::BindColorStyle { .. }
            ) {
                colors::apply(&mut page, &mut palette, op, &refs, &mut color_refs).map(|()| {
                    for definition in definitions.values_mut() {
                        styles::resolve_with_baselines(&mut definition.page, &palette);
                    }
                })
            } else if matches!(
                op,
                p::Operation::CreateComponent { .. }
                    | p::Operation::InstantiateComponent { .. }
                    | p::Operation::ResetComponent { .. }
                    | p::Operation::CreateVariantSet { .. }
                    | p::Operation::AddVariant { .. }
                    | p::Operation::RenameVariantSet { .. }
                    | p::Operation::RenameVariant { .. }
                    | p::Operation::SwitchVariant { .. }
            ) {
                variants::Edit {
                    definitions: &mut definitions,
                    sets: &mut sets,
                    components: &mut component_refs,
                    set_refs: &mut set_refs,
                    pages: &before_pages,
                }
                .apply(&mut page, op, &mut refs)
            } else if matches!(
                op,
                p::Operation::Import { .. } | p::Operation::ReplaceSource { .. }
            ) {
                let imported = imports
                    .and_then(|assets| assets.get(&index))
                    .ok_or_else(|| Error::new("INTERNAL", "Missing prepared asset"))?;
                if let p::Operation::ReplaceSource { id, source } = op {
                    import::replace(&mut page, &id, source, imported.asset.clone(), &refs)
                } else {
                    import::insert(&mut page, op, imported, &mut refs)
                }
            } else {
                variants::resolve_action_refs(&mut op, &component_refs);
                interaction::apply(&mut page, op, &mut refs, &sets)
            };
            result.map_err(|mut e| {
                e.operation = Some(index);
                e
            })?;
        }
        page.validate().map_err(|e| Error::invalid(e.to_string()))?;
        structure::validate(&page)?;
        layout::validate(&page)?;
        resolve_page(&mut page, |text, width| self.0.measure(text, width))
            .map_err(|e| Error::invalid(e.to_string()))?;
        page.validate().map_err(|e| Error::invalid(e.to_string()))?;
        model::protect(original, &page)?;
        // Validate the edited page in its complete component/document context as well.
        let mut document = Document {
            id: request
                .document_id
                .clone()
                .ok_or_else(|| Error::invalid("document_id is required"))?,
            colors: palette,
            components: definitions,
            component_sets: sets,
            pages: {
                let mut pages = Vec::with_capacity(before_pages.len());
                pages.extend_from_slice(&before_pages[..page_index]);
                pages.push(page);
                pages.extend_from_slice(&before_pages[page_index + 1..]);
                pages
            },
        };
        if document.colors != self.pages.colors {
            for page in &mut document.pages {
                styles::resolve_with_baselines(page, &document.colors);
            }
        }
        components::synchronize(&mut document.pages, &mut document.components)
            .map_err(|e| Error::invalid(e.to_string()))?;
        for (before, after) in before_pages.iter().zip(&mut document.pages) {
            if before == after {
                continue;
            }
            resolve_page(after, |text, width| self.0.measure(text, width))
                .map_err(|e| Error::invalid(e.to_string()))?;
            model::protect(before, after)?;
            structure::validate(after)?;
        }
        document
            .validate()
            .map_err(|e| Error::invalid(e.to_string()))?;
        let changed_pages = document
            .pages
            .iter()
            .zip(&before_pages)
            .filter(|(after, before)| after != before)
            .map(|(after, _)| after.id.clone())
            .collect::<Vec<_>>();
        let page = &document.pages[page_index];
        let changed = !changed_pages.is_empty()
            || document.components != self.pages.components
            || document.component_sets != self.pages.component_sets
            || document.colors != self.pages.colors;
        color_refs.retain(|_, id| document.colors.contains_key(id));
        let before_ids = original.node_ids();
        let after_ids = page.node_ids();
        let before_index = model::NodeIndex::new(original);
        let after_index = model::NodeIndex::new(page);
        let unchanged = model::unchanged_nodes(
            original,
            page,
            &before_index,
            &after_index,
            &before_ids,
            &after_ids,
        );
        refs.retain(|_, uid| {
            uuid::Uuid::parse_str(uid).is_ok_and(|id| after_ids.values().any(|value| *value == id))
        });
        let updated = after_ids
            .keys()
            .filter(|id| !unchanged.contains(id))
            .filter_map(|id| {
                let value = model::node(page, *id, &after_ids, &after_index);
                (!before_ids.contains_key(id)
                    || value != model::node(original, *id, &before_ids, &before_index))
                .then_some(value)
            })
            .collect::<Vec<_>>();
        let revision = self
            .document_revision()
            .checked_add(u64::from(changed))
            .ok_or_else(|| Error::new("LIMIT_REACHED", "Document revision exhausted"))?;
        let mut result = json!({"revision":revision.to_string(),"page_id":page.id,
            "changed":changed,"created":refs,"created_components":component_refs,"created_variant_sets":set_refs,"created_color_styles":color_refs,"changed_pages":changed_pages,
            "start_frame_id":page.hierarchy.start.and_then(|id| after_ids.get(&id)),
            "deleted":before_ids.iter().filter_map(|(id,uid)|(!after_ids.contains_key(id)).then_some(uid)).collect::<Vec<_>>()});
        result["nodes"] = Value::Array(updated);
        let receipt = self.reserve(request, &result)?;
        if changed {
            // All fallible work precedes this point. Reuse the ordinary page undo entry.
            self.0.commit(document, &changed_pages);
        }
        Ok(self.acknowledge(request, result, receipt))
    }
}

impl<H: Inspect> Session<H> {
    fn agent_capture(&self, params: p::Capture) -> Result<p::Reply<H::Backend>> {
        self.agent_guard(&params.page_id, &params.revision)?;
        if !(1..=4).contains(&params.scale) {
            return Err(Error::invalid("scale must be 1 through 4"));
        }
        let page = self.agent_page(&params.page_id);
        let id = model::lookup(&page, &params.node_id, &BTreeMap::new())?;
        let subtree = components::subtree(&page, id);
        if page
            .shapes
            .iter()
            .any(|n| subtree.contains(&n.id) && n.kind.is_playable())
        {
            return Err(Error::new(
                "UNSUPPORTED",
                "Media capture is not supported by the export renderer",
            ));
        }
        let job = self
            .0
            .capture(page, id)
            .map_err(|e| Error::new("CAPTURE_FAILED", e.to_string()))?;
        let width = (job.bounds.width * params.scale as f32).ceil();
        let height = (job.bounds.height * params.scale as f32).ceil();
        if width * height > 4_000_000. {
            return Err(Error::new(
                "LIMIT_REACHED",
                "Capture exceeds 4 million pixels; use a smaller node or scale",
            ));
        }
        let metadata = json!({"revision":params.revision,"page_id":params.page_id,"node_id":params.node_id,
            "canvas_rect":job.bounds,"width":width as u32,"height":height as u32,
            "renderer":"export","mime_type":"image/png"});
        Ok(p::Reply::Capture {
            job: Box::new(job),
            scale: params.scale,
            metadata,
        })
    }
}
