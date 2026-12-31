//! Compare a read-only server snapshot with the live local editor.
mod view;
#[cfg(target_os = "android")]
pub(super) use view::back;
pub(super) use view::{key, review_key, view};

use super::{App, Documents, Request, SaveScope, Studio};
use crate::{
    canvas,
    document::{self, Canvas, Tab},
    storage,
};
use anyhow::{Context as _, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use rovar_client::catalog::Connection;
use rovar_core::{pages::PageViews, session::Recent, viewport::Viewport};
use rovar_i18n::t;
use solor::{AsyncContext, Context};
use std::path::{Path, PathBuf};
use uuid::Uuid;

struct Version {
    object: rovar_api::Object,
    tab: Tab,
    file: rovar_sync::SnapshotFile,
}

pub(super) struct Panel {
    id: Uuid,
    path: PathBuf,
    connection: String,
    generation: u64,
    base: i64,
    original: PageViews,
    pages: Vec<(String, String)>,
    page: usize,
    viewport: Viewport,
    server: bool,
    version: Option<Version>,
    failed: bool,
    resolving: bool,
    error: String,
}

#[derive(Clone, Copy)]
pub(super) enum Resolution {
    Both,
    Server,
    Local,
}

impl Version {
    async fn fetch(
        directory: PathBuf,
        connection: &Connection,
        object: String,
        id: Uuid,
        mut file: Recent,
    ) -> Result<Self> {
        let snapshot = rovar_sync::review(connection, &object).await?;
        let bytes = storage::work(move || STANDARD.decode(snapshot.content)).await??;
        storage::location(directory.clone())
            .create_dir("comparison-cache")
            .await?;
        let cache = rovar_sync::SnapshotFile(
            directory
                .join("comparison-cache")
                .join(format!("{id}.rovar")),
        );
        storage::replace(cache.0.clone(), &bytes).await?;
        drop(bytes);
        let document = document::load_component(cache.0.clone()).await?;
        file.path = cache.0.clone();
        let tab = Tab::from_document(file, document, None);
        Ok(Self {
            object: snapshot.object,
            tab,
            file: cache,
        })
    }
}

impl Panel {
    fn valid(&self, registry: &crate::servers::Registry) -> bool {
        let engine = registry.read();
        engine
            .connection(&self.connection)
            .is_some_and(|a| a.authenticated && a.generation == self.generation)
            && engine
                .link(&self.path)
                .is_some_and(|l| l.connection == self.connection && l.conflict)
    }

    fn page_id(&self) -> &str {
        &self.pages[self.page].0
    }

    fn server_editor(&self) -> Option<&Canvas> {
        self.version
            .as_ref()?
            .tab
            .editor()
            .filter(|e| self.server && e.pages.active == self.page_id())
    }
}

impl Studio {
    pub(crate) fn review_source(&self) -> Option<PathBuf> {
        if let Some(tab) = self.tab().filter(|tab| tab.deleted) {
            return Some(tab.file.path.clone());
        }
        let panel = self.comparison.as_ref()?;
        panel.server_editor()?;
        Some(panel.version.as_ref()?.file.0.clone())
    }

    pub(crate) fn review_editor(&self) -> Option<&Canvas> {
        if let Some(tab) = self.tab().filter(|tab| tab.deleted) {
            return tab.editor();
        }
        self.comparison.as_ref()?.server_editor()
    }

    pub(crate) fn review_editor_mut(&mut self) -> Option<&mut Canvas> {
        if let Some(tab) = self.tabs.get_mut(self.active?).filter(|tab| tab.deleted) {
            return tab.editor_mut();
        }
        let panel = self.comparison.as_mut()?;
        panel.server_editor()?;
        panel.version.as_mut()?.tab.editor_mut()
    }

    fn navigate_comparison(&mut self, server: bool, page: usize) -> Result<()> {
        self.cancel_gesture();
        self.gesture = Default::default();
        let local = self
            .tabs
            .get_mut(self.active.context("Document closed")?)
            .context("Document closed")?;
        let panel = self
            .comparison
            .as_deref_mut()
            .context("Comparison closed")?;
        if let Some(editor) = if panel.server {
            panel.server_editor()
        } else {
            local.editor()
        } && editor.pages.active == panel.page_id()
        {
            panel.viewport = editor.view;
        }
        panel.server = server;
        panel.page = page.min(panel.pages.len() - 1);
        let target = if server {
            let Some(version) = &mut panel.version else {
                return Ok(());
            };
            &mut version.tab
        } else {
            local
        };
        let editor = target.editor_mut().context("Document closed")?;
        let page = &panel.pages[panel.page].0;
        if editor.pages.index(page).is_some() {
            editor.switch_page(page, canvas::measure(&self.shaper))?;
            editor.view = panel.viewport;
            target.reflow(&self.shaper, false)?;
        }
        Ok(())
    }

    pub(super) fn end_comparison(&mut self) {
        let Some(panel) = self.comparison.take() else {
            return;
        };
        self.cancel_gesture();
        self.gesture = Default::default();
        if let Some(tab) = self
            .active
            .and_then(|i| self.tabs.get_mut(i))
            .filter(|t| t.file.path == panel.path)
            && let Some(e) = tab.editor_mut()
        {
            if let Err(error) = e.switch_page(&panel.original.active, canvas::measure(&self.shaper))
            {
                log::warn!("Could not restore page after comparison: {error:#}");
            }
            if let Some(view) = panel.original.pages.get(&e.pages.active) {
                e.view.restore(*view);
            }
            e.pages.restore_views(panel.original);
            self.reflow(false);
        }
        self.request(Request::Change);
    }
}

impl App {
    pub(crate) fn compare(self, cx: &mut Context<'_>, path: &Path) -> Result<()> {
        cx.set(self.menu, None)?;
        cx.focus(self.focus)?;
        let id = Uuid::new_v4();
        let Some((connection, directory, object, file)) = cx.update_in_place(self.state, |s| {
            s.end_comparison();
            s.cancel_gesture();
            s.playback.clear();
            s.gesture = Default::default();
            let tab = s.tab().filter(|t| t.file.path == path)?;
            let e = tab.editor()?;
            let engine = s.library.servers.read();
            let link = engine.link(path).filter(|l| l.conflict)?;
            let account = engine
                .connection(&link.connection)
                .filter(|c| c.authenticated)?
                .clone();
            let file = tab.file.clone();
            s.comparison = Some(Box::new(Panel {
                id,
                path: path.to_owned(),
                connection: account.id.clone(),
                generation: account.generation,
                base: link.object.revision,
                original: e.page_views(),
                pages: e
                    .pages
                    .entries
                    .iter()
                    .map(|p| (p.page.id.clone(), p.page.name.clone()))
                    .collect(),
                page: e.pages.index(&e.pages.active).unwrap_or(0),
                viewport: e.view,
                server: false,
                version: None,
                failed: false,
                resolving: false,
                error: String::new(),
            }));
            Some((
                account,
                s.library.directory.clone(),
                link.object.id.clone(),
                file,
            ))
        })?
        else {
            return Ok(());
        };
        cx.spawn(move |cx| async move {
            let result = Version::fetch(directory, &connection, object, id, file).await;
            cx.update_in_place(self.state, |s| -> Result<()> {
                let Some(panel) = s.comparison.as_mut().filter(|p| p.id == id) else {
                    return Ok(());
                };
                if !panel.valid(&s.library.servers) {
                    panel.failed = true;
                    panel.error = t("comparison-account-changed").into();
                    return Ok(());
                }
                match result {
                    Ok(version) => {
                        if let Some(editor) = version.tab.editor() {
                            for entry in &editor.pages.entries {
                                let page = &entry.page;
                                if !panel.pages.iter().any(|(id, _)| *id == page.id) {
                                    panel.pages.push((page.id.clone(), page.name.clone()));
                                }
                            }
                        }
                        panel.version = Some(version);
                        if panel.server {
                            let page = panel.page;
                            s.navigate_comparison(true, page)?;
                        }
                    }
                    Err(error) => {
                        log::warn!("Could not compare server version: {error:#}");
                        panel.failed = true;
                    }
                }
                Ok(())
            })?
        })
        .detach();
        Ok(())
    }
}

impl Documents {
    pub(super) async fn resolve_comparison(
        &self,
        cx: &AsyncContext,
        id: Uuid,
        resolution: Resolution,
    ) -> Result<()> {
        let result = self.resolve(cx, id, resolution).await;
        cx.update_in_place(self.state, |s| {
            if let Some(panel) = s.comparison.as_mut().filter(|p| p.id == id) {
                if let Err(error) = result {
                    panel.resolving = false;
                    panel.error = format!("{error:#}");
                } else {
                    s.end_comparison();
                }
            }
        })
    }

    async fn resolve(&self, cx: &AsyncContext, id: Uuid, resolution: Resolution) -> Result<()> {
        let path = cx
            .read(self.state, |s| {
                s.comparison
                    .as_ref()
                    .filter(|p| p.id == id)
                    .map(|p| p.path.clone())
            })?
            .context("Comparison closed")?;
        self.save(cx, SaveScope::Tab(&path)).await?;
        let task = cx.read(self.state, |s| -> Result<_> {
            let panel = s
                .comparison
                .as_ref()
                .filter(|p| p.id == id)
                .context("Comparison closed")?;
            let registry = &s.library.servers;
            ensure!(panel.valid(registry), "{}", t("comparison-account-changed"));
            ensure!(
                s.tab()
                    .is_some_and(|tab| tab.file.path == path && !tab.dirty()),
                "Document changed while saving"
            );
            if matches!(resolution, Resolution::Both) {
                ensure!(
                    registry.update(|r, cx| r.fork_conflict(&path, cx)),
                    "Could not keep a copy. Try again."
                );
                registry.refresh(panel.connection.clone());
                return Ok(None);
            }
            let version = panel
                .version
                .as_ref()
                .context("Server version unavailable")?;
            let server = matches!(resolution, Resolution::Server).then(|| version.file.0.clone());
            registry
                .update(|r, cx| r.resolve_conflict(&path, &version.object, server, cx))
                .map(Some)
        })??;
        if let Some(task) = task {
            task.await?;
        }
        Ok(())
    }
}
