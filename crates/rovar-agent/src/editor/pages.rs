use super::*;

fn lookup<A>(pages: &[Page<A>], id: &str, refs: &BTreeMap<String, String>) -> Result<usize> {
    let id = refs.get(id).map_or(id, String::as_str);
    pages
        .iter()
        .position(|page| page.id == id)
        .ok_or_else(|| Error::new("PAGE_NOT_FOUND", format!("Unknown page: {id}")))
}

fn insert<A>(
    pages: &mut Vec<Page<A>>,
    page: Page<A>,
    before: Option<&str>,
    refs: &BTreeMap<String, String>,
) -> Result<()> {
    let index = before
        .map(|id| lookup(pages, id, refs))
        .transpose()?
        .unwrap_or(pages.len());
    pages.insert(index, page);
    Ok(())
}

impl<H: Inspect> Session<H> {
    pub(super) fn agent_page(&self, id: &str) -> Sheet<H::Backend> {
        if id == self.pages.active {
            self.0.snapshot()
        } else {
            self.pages
                .entries
                .iter()
                .find(|state| state.page.id == id)
                .expect("validated page")
                .page
                .clone()
        }
    }

    pub(super) fn agent_pages(&self) -> Vec<Sheet<H::Backend>> {
        self.pages.with_live_page(self.0.snapshot())
    }

    pub(super) fn agent_page_list(&self) -> Value {
        let pages = self
            .pages
            .entries
            .iter()
            .map(|entry| {
                let page = &entry.page;
                let (nodes, frames) = if page.id == self.pages.active {
                    (self.identities().count(), self.boards.len())
                } else {
                    (page.identities().count(), page.boards.len())
                };
                json!({"id":page.id,"name":page.name,"node_count":nodes,"frame_count":frames})
            })
            .collect::<Vec<_>>();
        json!({"revision":self.document_revision().to_string(),"active_page_id":self.pages.active,"pages":pages})
    }
}

impl<H: Host> Session<H> {
    pub(super) fn agent_activate_page(
        &mut self,
        request: &Request,
    ) -> Result<p::Reply<H::Backend>> {
        let params: p::PageTarget = p::parse(request.params.clone())?;
        self.agent_guard(&params.page_id, &params.revision)?;
        let result = json!({"revision":params.revision,"active_page_id":params.page_id,
            "changed":params.page_id != self.pages.active});
        let receipt = self.reserve(request, &result)?;
        if params.page_id != self.pages.active {
            self.0.activate(&params.page_id)?;
        }
        Ok(self.acknowledge(request, result, receipt))
    }

    pub(super) fn agent_apply_pages(&mut self, request: &Request) -> Result<p::Reply<H::Backend>> {
        let params: p::ApplyPages = p::parse(request.params.clone())?;
        self.agent_guard(&self.pages.active, &params.base_revision)?;
        if params.operations.is_empty() || params.operations.len() > p::MAX_OPERATIONS {
            return Err(Error::invalid("operations must contain 1 to 128 entries"));
        }
        let original = self.agent_pages();
        let mut pages = original.clone();
        let mut refs = BTreeMap::new();
        for (index, operation) in params.operations.into_iter().enumerate() {
            let result = (|| {
                match &operation {
                    p::PageOperation::Create {
                        reference, name, ..
                    }
                    | p::PageOperation::Duplicate {
                        reference, name, ..
                    } => {
                        model::validate_reference(reference, &refs)?;
                        validate_name(name)?;
                    }
                    p::PageOperation::Rename { name, .. } => validate_name(name)?,
                    _ => {}
                }
                match operation {
                    p::PageOperation::Create {
                        reference,
                        name,
                        before,
                    } => {
                        let page = Page::empty(name);
                        refs.insert(reference, page.id.clone());
                        insert(&mut pages, page, before.as_deref(), &refs)?;
                    }
                    p::PageOperation::Duplicate {
                        id,
                        reference,
                        name,
                        before,
                    } => {
                        let page = pages[lookup(&pages, &id, &refs)?].duplicate(name);
                        refs.insert(reference, page.id.clone());
                        insert(&mut pages, page, before.as_deref(), &refs)?;
                    }
                    p::PageOperation::Rename { id, name } => {
                        let index = lookup(&pages, &id, &refs)?;
                        pages[index].name = name;
                    }
                    p::PageOperation::Delete { id } => {
                        let index = lookup(&pages, &id, &refs)?;
                        pages.remove(index);
                    }
                    p::PageOperation::Reorder { id, before } => {
                        let index = lookup(&pages, &id, &refs)?;
                        if before
                            .as_deref()
                            .map(|id| lookup(&pages, id, &refs))
                            .transpose()?
                            == Some(index)
                        {
                            return Ok(());
                        }
                        let page = pages.remove(index);
                        insert(&mut pages, page, before.as_deref(), &refs)?;
                    }
                }
                Ok(())
            })();
            result.map_err(|mut error: Error| {
                error.operation = Some(index);
                error
            })?;
        }
        if pages.is_empty() {
            return Err(Error::invalid("A document must retain at least one page"));
        }
        let document = self.pages.document(
            request
                .document_id
                .clone()
                .ok_or_else(|| Error::invalid("document_id is required"))?,
            pages,
        );
        document
            .validate()
            .map_err(|e| Error::invalid(e.to_string()))?;
        let pages = document.pages;
        let changed = pages != original;
        let active = self
            .pages
            .active_after(&pages)
            .expect("validated document has pages");
        refs.retain(|_, id| pages.iter().any(|page| page.id == *id));
        let revision = self
            .document_revision()
            .checked_add(u64::from(changed))
            .ok_or_else(|| Error::new("LIMIT_REACHED", "Document revision exhausted"))?;
        let result = json!({"revision":revision.to_string(),"active_page_id":active,"changed":changed,"created":refs,
            "pages":pages.iter().map(|page| json!({"id":page.id,"name":page.name})).collect::<Vec<_>>()});
        let receipt = self.reserve(request, &result)?;
        if changed {
            let ids = original
                .iter()
                .chain(&pages)
                .filter(|page| {
                    original.iter().find(|old| old.id == page.id)
                        != pages.iter().find(|new| new.id == page.id)
                })
                .map(|page| page.id.clone())
                .collect::<Vec<_>>();
            self.0.replace_pages(pages, active, &ids)?;
        }
        Ok(self.acknowledge(request, result, receipt))
    }
}

fn validate_name(name: &str) -> Result<()> {
    if name.trim().is_empty() || name.chars().count() > 200 {
        return Err(Error::invalid("Page name must contain 1 to 200 characters"));
    }
    Ok(())
}
