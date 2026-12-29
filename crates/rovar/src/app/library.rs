use super::{Documents, Request, Studio};
use crate::{
    assets::{Catalog, Origin, Task},
    storage::Library,
};
use anyhow::{Result, ensure};
use rovar_core::paint::ColorStyle;
use rovar_i18n::t;
use rovar_sync::library::{Change, Changes};
use solor::AsyncContext;

impl Studio {
    /// The selected tab owns the library, independently of the Home workspace.
    pub(super) fn select_library(&mut self) -> bool {
        let origin = Origin::active(self);
        if self.catalog.origin == origin {
            return false;
        }
        let reload = self.catalog.ready || self.catalog.busy;
        self.catalog = Catalog {
            origin: origin.clone(),
            ..Default::default()
        };
        if let Some(origin) = origin {
            self.request(Request::RefreshColors(origin));
            if reload {
                self.update_assets(Task::Refresh);
            }
        }
        true
    }

    pub fn save_library_color(&mut self, id: String, style: Option<ColorStyle>) {
        let Some(origin) = self.catalog.origin.clone() else {
            return;
        };
        if let Some(colors) = &mut self.catalog.colors {
            let previous = if let Some(color) = &style {
                colors.insert(id.clone(), color.clone())
            } else {
                colors.remove(&id)
            };
            self.catalog.palette_revision += 1;
            self.request(Request::LibraryColor {
                origin,
                id,
                style,
                previous,
            });
        }
    }

    pub fn update_assets(&mut self, task: Task) {
        if !self.catalog.busy
            && let Some(origin) = self.catalog.origin.clone()
        {
            self.catalog.busy = true;
            self.catalog.error.clear();
            self.request(Request::Assets(origin, task));
        }
    }
}

impl Documents {
    pub(super) async fn update_components(
        &self,
        cx: &AsyncContext,
        origin: Origin,
        task: Task,
    ) -> Result<()> {
        let changed = !matches!(task, Task::Refresh);
        let registry = cx.read(self.state, |s| s.library.servers.clone())?;
        if !origin.available(&registry)
            || (!changed && cx.read(self.state, |s| s.catalog.origin.as_ref() != Some(&origin))?)
        {
            return Ok(());
        }
        let _writer = self.window.desktop.metadata_writer.lock().await;
        let mut result = task.run(&origin).await;
        if let Some(session) = &origin.session {
            // A downloaded item may have changed after enumeration. Never repeat the edit.
            let accepted = |entries: &[rovar_sync::library::Entry]| {
                !origin.available(&registry)
                    || registry.update(|r, q| r.library_changed(session, entries, q))
            };
            if let Ok(entries) = &result
                && !accepted(entries)
            {
                result = Task::Refresh.run(&origin).await;
                if let Ok(entries) = &result
                    && !accepted(entries)
                {
                    result = Err(anyhow::anyhow!("Component library changed during refresh"));
                }
            }
        }
        if changed && result.is_ok() {
            self.window
                .broadcast(|| Request::RefreshAssets(origin.clone()));
        }
        cx.update_in_place(self.state, |s| {
            if s.catalog.origin.as_ref() != Some(&origin) {
                return;
            }
            s.catalog.busy = false;
            match result {
                Ok(entries) => {
                    s.catalog.entries = entries;
                    s.catalog.ready = true;
                    s.catalog.error.clear();
                }
                Err(error) => {
                    log::warn!("Could not update components: {error:#}");
                    s.catalog.error = format!("{error:#}");
                }
            }
        })
    }

    pub(super) async fn load_colors(&self, cx: &AsyncContext, origin: Origin) -> Result<()> {
        let _writer = self.window.desktop.metadata_writer.lock().await;
        let Some((registry, rev)) = cx.read(self.state, |s| {
            (s.catalog.origin.as_ref() == Some(&origin))
                .then(|| (s.library.servers.clone(), s.catalog.palette_revision))
        })?
        else {
            return Ok(());
        };
        if !origin.available(&registry) {
            return Ok(());
        }
        let result = if origin.session.is_some() {
            registry
                .update(|r, q| r.update_colors(origin.root.join("components"), Changes::new(), q))
                .await
        } else {
            Library::read_colors(&origin.root).await
        };
        cx.update_in_place(self.state, |s| {
            if s.catalog.origin.as_ref() == Some(&origin) && s.catalog.palette_revision == rev {
                match result {
                    Ok(palette) => s.catalog.colors = Some(palette),
                    Err(error) => {
                        log::warn!("Could not open color library: {error:#}");
                        s.catalog.error = format!("{error:#}");
                    }
                }
            }
        })
    }

    pub(super) async fn store_color(
        &self,
        cx: &AsyncContext,
        origin: Origin,
        id: String,
        style: Option<ColorStyle>,
        previous: Option<ColorStyle>,
    ) -> Result<()> {
        let _writer = self.window.desktop.metadata_writer.lock().await;
        let registry = cx.read(self.state, |s| s.library.servers.clone())?;
        ensure!(
            origin.available(&registry),
            "{}",
            t("server-account-mismatch")
        );
        let result = if origin.session.is_some() {
            let name = style
                .as_ref()
                .or(previous.as_ref())
                .map(|color| color.name.clone());
            let changes = Changes::from([(
                id.clone(),
                Change {
                    value: style.clone(),
                    name,
                },
            )]);
            registry
                .update(|r, q| r.update_colors(origin.root.join("components"), changes, q))
                .await
                .map(|_| ())
        } else {
            Library::save_color(&origin.root, &id, style.as_ref()).await
        };
        if let Err(error) = result {
            cx.update_in_place(self.state, |s| {
                if s.catalog.origin.as_ref() == Some(&origin)
                    && let Some(colors) = &mut s.catalog.colors
                    && colors.get(&id) == style.as_ref()
                {
                    if let Some(old) = previous {
                        colors.insert(id, old);
                    } else {
                        colors.remove(&id);
                    }
                }
            })?;
            return Err(error);
        }
        self.window
            .broadcast(|| Request::RefreshColors(origin.clone()));
        Ok(())
    }
}
