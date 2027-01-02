use super::{App, Documents, Request, Studio};
use crate::{canvas, document::Tab, servers::Workspace, storage::Library, ui};
use anyhow::Result;
use rovar_api::Kind;
use rovar_core::session::Recent;
use rovar_i18n::t;
use solor::{AsyncContext, Context, Div, Styled, div, px, text};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

pub(super) fn status(app: App, cx: &mut Context<'_>) -> Div {
    let c = app.colors;
    let notice = cx
        .derived(move |r| {
            r.read(app.server_rows.epoch)?;
            let s = r.read(app.state)?;
            if s.comparison.is_some() || r.read(app.player)?.is_some() {
                return Ok(None);
            }
            let remote = s.library.servers.read();
            let Some(tab) = s.tab() else {
                return Ok(s
                    .source
                    .as_ref()
                    .and(remote.error.as_ref())
                    .map(|e| (e.clone(), None)));
            };
            let Some(link) = remote.link(&tab.file.path) else {
                return Ok(None);
            };
            if link.conflict {
                let path = remote
                    .connection(&link.connection)
                    .filter(|a| a.authenticated && tab.editor().is_some())
                    .map(|_| tab.file.path.clone());
                Ok(Some((t("server-conflict").to_owned(), path)))
            } else {
                Ok(link
                    .error
                    .as_ref()
                    .map(|e| (format!("{} · {e}", t("server-local-copy")), None)))
            }
        })
        .expect("workspace sync notice");
    ui::row()
        .display(notice.map(|v| ui::show(v.is_some())))
        .px(px(24.))
        .py(px(6.))
        .gap(px(12.))
        .flex_shrink(0.)
        .text_size(px(12.))
        .text_color(c.muted)
        .child(div().flex_1().min_w(px(0.)).child(text(notice.map(|v| {
            solor::SharedString::from(
                v.as_ref()
                    .map_or_else(String::new, |(message, _)| message.clone()),
            )
        }))))
        .child_match(notice, move |v| {
            let path = v.as_ref()?.1.clone()?;
            Some(
                div()
                    .cursor_pointer()
                    .text_color(c.accent)
                    .child(text(t("compare-versions")))
                    .on_click(move |cx| app.compare(cx, &path)),
            )
        })
}

pub(super) fn deleted_view(app: App, cx: &mut Context<'_>) -> Div {
    let c = app.colors;
    div()
        .flex_1()
        .min_h(px(0.))
        .overflow_hidden()
        .child(canvas::review(app, cx))
        .child(
            div()
                .absolute()
                .top(px(16.))
                .left(px(16.))
                .right(px(16.))
                .items_center()
                .child(
                    ui::row()
                        .max_w(solor::percent(100.))
                        .gap(px(12.))
                        .p(px(10.))
                        .rounded(px(12.))
                        .border(px(1.))
                        .border_color(c.border)
                        .bg(c.panel)
                        .child(ui::icon(ui::icons::CIRCLE_ALERT, 16.).text_color(c.warning))
                        .child(text(t("server-document-deleted")).line_height(px(18.)))
                        .child(
                            ui::dialog_button("export-document")
                                .bg(c.selected)
                                .text_color(c.accent)
                                .on_click(move |cx| app.export(cx)),
                        ),
                ),
        )
}

impl Studio {
    pub(super) fn apply_reload(&mut self, index: usize) {
        if !self.tabs[index].pending_reload() || self.protected(index) {
            return;
        }
        self.tabs[index].apply_reload();
        self.window.publish(&self.tabs);
        if self.active == Some(index) {
            self.reset_canvas();
            self.reflow(false);
        }
    }

    pub(super) fn editing(&self, index: usize) -> bool {
        let tab = &self.tabs[index];
        tab.closing
            || tab.reloading
            || tab
                .editor()
                .is_some_and(|e| e.history.borrow().is_previewing())
            || self.active == Some(index)
                && (self.comparison.is_some()
                    || self.scrub.is_some()
                    || self.gesture.drag.is_some()
                    || self.gesture.text.is_some()
                    || self.gesture.inline.is_some()
                    || self.gesture.crop.is_some()
                    || self.gesture.pen.is_some())
    }

    pub(super) fn protected(&self, index: usize) -> bool {
        let tab = &self.tabs[index];
        tab.saving
            || tab.exporting
            || tab.dirty()
            || self.editing(index)
            || (self.active == Some(index) && tab.editor().is_none())
    }

    pub fn source_id(&self) -> Option<&str> {
        self.source.as_ref().map(|source| source.id.as_str())
    }

    pub fn source_label(&self) -> String {
        self.source
            .as_ref()
            .map_or_else(|| t("server-local").to_owned(), |s| s.label.clone())
    }

    pub fn select_source(&mut self, source: Option<Workspace>) {
        self.source = source;
        self.activate(None);
        self.request(Request::Source);
        if let Some(source) = &self.source {
            self.library.servers.refresh(source.id.clone());
        }
    }

    pub(super) fn track(&self, tab: &Tab) {
        if let Some(source) = &self.source {
            self.library.servers.update(|r, cx| {
                r.track(
                    tab.file.path.clone(),
                    source.id.clone(),
                    tab.file.title.clone(),
                    Kind::Document,
                    cx,
                )
            });
        }
    }
}

impl App {
    pub fn select_source(self, cx: &mut Context<'_>, source: Option<Workspace>) -> Result<()> {
        cx.set(self.menu, None)?;
        cx.set(self.server_dialog, false)?;
        cx.update_in_place(self.state, |s| s.select_source(source))?;
        cx.focus(self.focus)
    }
}

impl Library {
    fn update_records(&self, updates: &rovar_sync::Updates) -> bool {
        let r = self.servers.read();
        let mut session = self.session.borrow_mut();
        let mut changed = false;
        let mut known = BTreeSet::new();
        let mut removed = Vec::new();
        session.recent.retain_mut(|file| {
            let Some(link) = r.link(&file.path) else {
                return true;
            };
            let object = &link.object;
            if object.deleted {
                self.pending_tabs.borrow_mut().remove(&file.path);
                removed.push(file.path.clone());
                changed = true;
                return false;
            }
            known.insert(file.path.clone());
            if updates.documents.contains(&file.path) && !link.conflict {
                self.frame_index.borrow_mut().invalidate(&file.path);
                file.title.clone_from(&object.title);
                file.created = object.created.saturating_mul(1000);
                file.modified = object.modified;
                file.preview = None;
                changed = true;
            }
            true
        });
        for path in removed {
            session.folders.forget(&path);
            self.frame_index.borrow_mut().invalidate(&path);
        }
        for (path, link) in r.links() {
            let object = &link.object;
            if object.kind == Kind::Document
                && !object.deleted
                && object.revision != 0
                && !known.contains(path)
                && r.connection(&link.connection)
                    .is_some_and(|c| c.authenticated)
            {
                session.recent.push(Recent {
                    path: path.clone(),
                    title: object.title.clone(),
                    created: object.created.saturating_mul(1000),
                    modified: object.modified,
                    preview: None,
                    views: Default::default(),
                });
                changed = true;
            }
        }
        changed
    }
}

impl Documents {
    // Publication on disk can race an edit in the window. Keep both versions
    // without ever writing the old editor over a new snapshot or tombstone.
    pub(super) fn preserve_edits(&self, cx: &AsyncContext, path: &Path) -> Result<Option<PathBuf>> {
        if !cx.read(self.state, |s| {
            s.tabs.iter().any(|tab| {
                tab.file.path == path && (tab.pending_reload() || tab.deleted) && tab.dirty()
            })
        })? {
            return Ok(None);
        }
        let recovered = cx.update_in_place(self.state, |s| {
            let index = s.tabs.iter().position(|t| t.file.path == path)?;
            let tab = &mut s.tabs[index];
            if (s.active == Some(index) && s.gesture.drag.is_some())
                || tab.editor()?.history.borrow().is_previewing()
            {
                return None;
            }
            if !tab.has_local_edits(&self.shaper) {
                s.apply_reload(index);
                return None;
            }
            tab.recover_local(&s.library.directory);
            let header = tab.header();
            let local = tab.file.path.clone();
            s.library.session.borrow_mut().remember(tab.file.clone());
            s.window.publish(&s.tabs);
            s.select_library();
            Some((index, header, local))
        })?;
        let Some((index, header, local)) = recovered else {
            return Ok(None);
        };
        cx.splice(self.headers, index..index + 1, [header])?;
        Ok(Some(local))
    }

    fn deleted_tab(&self, cx: &AsyncContext, path: &Path) -> Result<()> {
        if cx.read(self.state, |s| {
            s.tabs
                .iter()
                .any(|t| t.file.path == path && t.editor().is_none())
        })? {
            return self.remove_tab(cx, path, true);
        }
        cx.update_in_place(self.state, |s| {
            let index = s.tabs.iter().position(|t| t.file.path == path)?;
            if s.active == Some(index) {
                s.end_comparison();
                s.cancel_gesture();
                s.reset_canvas();
            }
            s.tabs[index].mark_deleted();
            Some(())
        })?;
        if self.preserve_edits(cx, path)?.is_some() {
            cx.read(self.state, |s| s.request(Request::Change))?;
        }
        Ok(())
    }

    async fn reload_tabs(
        &self,
        cx: &AsyncContext,
        library: &Library,
        updates: &rovar_sync::Updates,
    ) -> Result<()> {
        let paths = cx.read(self.state, |s| {
            s.tabs
                .iter()
                .filter(|tab| updates.documents.contains(&tab.file.path))
                .map(|tab| tab.file.path.clone())
                .collect::<Vec<_>>()
        })?;
        for path in paths {
            if library
                .servers
                .read()
                .link(&path)
                .is_some_and(|link| link.object.deleted)
            {
                self.deleted_tab(cx, &path)?;
                continue;
            }
            let pending = cx.update_in_place(self.state, |s| {
                let i = s.tabs.iter().position(|tab| tab.file.path == path)?;
                let remote = library.servers.read();
                let link = remote.link(&path)?;
                if link.conflict || !library.servers.accessible(&path) {
                    return None;
                }
                let file = library
                    .session
                    .borrow()
                    .recent
                    .iter()
                    .find(|r| r.path == path)?
                    .clone();
                let tab = &mut s.tabs[i];
                if tab.editor().is_none() {
                    tab.file = file;
                    return None;
                }
                tab.reloading = true;
                Some((tab.token, file, link.baseline.clone()))
            })?;
            if let Some((token, mut file, baseline)) = pending {
                let read = Tab::read(&mut file, &library.directory).await;
                cx.update_in_place(self.state, |s| {
                    let Some(i) = s.tabs.iter().position(|tab| tab.token == token) else {
                        return;
                    };
                    s.tabs[i].reloading = false;
                    if s.tabs[i].file.path != path
                        || !library.servers.accessible(&path)
                        || !library
                            .servers
                            .read()
                            .link(&path)
                            .is_some_and(|l| !l.conflict && l.baseline == baseline)
                    {
                        return;
                    }
                    match read {
                        Ok(read) => {
                            s.tabs[i].stage_reload(file, read);
                            s.apply_reload(i);
                        }
                        Err(error) => s.tabs[i].error = Some(format!("{error:#}")),
                    }
                })?;
            }
            self.renamed(cx, &path)?;
        }
        Ok(())
    }

    #[cfg(target_family = "wasm")]
    pub(super) async fn sign_out(&self, cx: &AsyncContext, id: String) -> Result<()> {
        let registry = cx
            .update_in_place(self.state, |s| {
                if s.source_id() != Some(&id) || s.tabs.iter().any(|tab| tab.exporting) {
                    return None;
                }
                s.cancel_gesture();
                s.quitting = true;
                Some(s.library.servers.clone())
            })?
            .ok_or_else(|| anyhow::anyhow!("{}", t("server-sign-out-save-error")))?;
        let result = async {
            self.save(cx, super::SaveScope::All).await?;
            anyhow::ensure!(
                !cx.read(self.state, |s| s.tabs.iter().any(Tab::dirty))?
                    && rovar_storage::browser::flush_for_navigation().await,
                "{}",
                t("server-sign-out-save-error")
            );
            registry.sign_out(&id).await?;
            self.clear_browser_tabs(cx, false).await
        }
        .await;
        cx.update_in_place(self.state, |s| s.quitting = false)?;
        result
    }

    #[cfg(target_family = "wasm")]
    async fn clear_browser_tabs(&self, cx: &AsyncContext, restore: bool) -> Result<()> {
        let count = cx.update_in_place(self.state, |s| {
            s.activate(None);
            let count = s.tabs.len();
            while !s.tabs.is_empty() {
                let tab = s.remove(s.tabs.len() - 1);
                if restore {
                    s.library.pending_tabs.borrow_mut().insert(tab.file.path);
                }
            }
            s.window.set_clipboard(None);
            s.open_errors.clear();
            s.source = None;
            s.select_library();
            count
        })?;
        cx.splice(self.headers, 0..count, [])?;
        cx.set(self.open_failed, false)?;
        cx.update_in_place(self.images, crate::media::Images::prune)?;
        self.home.signed_out(cx)?;
        self.persist_session(cx, false).await
    }

    pub(super) async fn refresh_servers(
        &self,
        cx: &AsyncContext,
        updates: &rovar_sync::Updates,
    ) -> Result<()> {
        let library = cx.read(self.state, |s| s.library.clone())?;
        self.server_rows.refresh(cx, &library.servers)?;
        let changed = library.update_records(updates);
        if cx.read(self.state, |s| {
            s.catalog.origin != crate::assets::Origin::active(s)
                || s.catalog
                    .origin
                    .as_ref()
                    .and_then(|key| key.session.as_ref())
                    .is_some_and(|(id, _)| updates.libraries.contains(id))
        })? {
            cx.update_in_place(self.state, |s| {
                if !s.select_library()
                    && let Some(origin) = &s.catalog.origin
                {
                    s.request(Request::RefreshColors(origin.clone()));
                    s.request(Request::RefreshAssets(origin.clone()));
                }
            })?;
        }
        if !updates.documents.is_empty() {
            self.reload_tabs(cx, &library, updates).await?;
        }
        let source = cx.read(self.state, |s| s.source.clone())?;
        if let Some(previous) = source {
            let workspaces = library.servers.workspaces();
            let next = workspaces.iter().find(|w| w.id == previous.id).cloned();
            #[cfg(target_family = "wasm")]
            let next = match next.or_else(|| workspaces.into_iter().next()) {
                Some(workspace) => Some(workspace),
                None => {
                    // A revoked cookie must not expose this account's tabs to the next login.
                    self.save(cx, super::SaveScope::All).await?;
                    return self.clear_browser_tabs(cx, true).await;
                }
            };
            if next.as_ref() != Some(&previous) {
                cx.update_in_place(self.state, |s| s.source = next)?;
                self.home.switch_workspace(self.state, cx)?;
            }
        }
        let restored = if self.home.is_phone() {
            Vec::new()
        } else {
            let mut pending = library.pending_tabs.borrow_mut();
            let session = library.session.borrow();
            let mut restored = Vec::new();
            for (index, file) in session.open_files().enumerate() {
                if pending.contains(&file.path) && library.servers.accessible(&file.path) {
                    pending.remove(&file.path);
                    if self.window.desktop.owner(&file.path).is_none() {
                        restored.push((index, file.clone()));
                    }
                }
            }
            restored
        };
        for (index, file) in restored {
            let (index, header) = cx.update_in_place(self.state, |s| {
                let tab = Tab::restored(file);
                let header = tab.header();
                let index = index.min(s.tabs.len());
                s.tabs.insert(index, tab);
                if let Some(active) = &mut s.active
                    && *active >= index
                {
                    *active += 1;
                }
                s.next += 1;
                s.window.publish(&s.tabs);
                (index, header)
            })?;
            cx.splice(self.headers, index..index, [header])?;
        }
        if changed {
            self.home.refresh_catalog(self.state, cx)?;
            self.window.refresh_others();
            self.persist_session(cx, false).await?;
        }
        Ok(())
    }
}
