use super::{Server, Workspace};
use crate::{app::Desktop, document, storage};
use anyhow::{Context as _, Result};
use async_channel::{Receiver, Sender};
use futures_util::{
    FutureExt, StreamExt,
    future::{self, LocalBoxFuture, Shared},
};
use rovar_client::catalog::{Catalog, Connection};
use rovar_sync::{Job, Queue, Remote, Runtime};
use std::{
    cell::{OnceCell, Ref, RefCell},
    path::Path,
    rc::{Rc, Weak},
    time::Duration,
};

pub type Engine = Remote<Queue>;

pub struct Registry {
    engine: RefCell<Engine>,
    service: OnceCell<Service>,
}

struct Service {
    desktop: Weak<Desktop>,
    jobs: Sender<Job>,
    wake: Sender<()>,
    drive: Shared<LocalBoxFuture<'static, ()>>,
}

impl Registry {
    pub(super) fn signed_in(&self, id: &str) -> Option<Connection> {
        self.read()
            .connection(id)
            .filter(|c| c.authenticated)
            .cloned()
    }

    pub async fn load(root: &Path) -> Result<Self> {
        let catalog = match storage::optional(storage::file(root.join("servers.json"))).await? {
            Some(bytes) => serde_json::from_slice(&bytes).context("servers.json")?,
            None => Catalog::default(),
        };
        Ok(Self {
            engine: RefCell::new(Engine::new(root, catalog)),
            service: OnceCell::new(),
        })
    }

    // The last window owns the lifetime of the shared foreground service.
    pub(crate) fn start(self: &Rc<Self>, desktop: &Rc<Desktop>, cx: &mut solor::Context<'_>) {
        let service = self.service.get_or_init(|| {
            let (jobs, rx) = async_channel::unbounded();
            let (wake, event) = async_channel::bounded(1);
            let drive = drive(Rc::downgrade(self), rx, event).boxed_local().shared();
            Service {
                desktop: Rc::downgrade(desktop),
                jobs,
                wake,
                drive,
            }
        });
        let drive = service.drive.clone();
        cx.spawn(move |_| async move {
            drive.await;
            Ok(())
        });
    }

    pub fn read(&self) -> Ref<'_, Engine> {
        self.engine.borrow()
    }

    pub fn update<T>(&self, change: impl FnOnce(&mut Engine, &mut Queue) -> T) -> T {
        let service = self.service.get().expect("registered workspace");
        let desktop = service.desktop.upgrade();
        let protected = desktop
            .as_ref()
            .map(|d| d.protected_paths())
            .unwrap_or_default();
        let mut cx = Queue::new(protected, document::merge);
        let result = change(&mut self.engine.borrow_mut(), &mut cx);
        for job in cx.jobs {
            let _ = service.jobs.try_send(job);
        }
        if cx.changed {
            let _ = service.wake.try_send(());
            if let Some(desktop) = desktop {
                desktop.refresh_servers(self.engine.borrow_mut().take_updates());
            }
        }
        result
    }

    pub fn is_local(&self, path: &Path) -> bool {
        self.read().link(path).is_none()
    }

    pub fn accessible(&self, path: &Path) -> bool {
        let engine = self.read();
        engine.link(path).is_none_or(|link| {
            !link.object.deleted
                && engine
                    .connection(&link.connection)
                    .is_some_and(|c| c.authenticated)
        })
    }

    pub fn changed(&self, path: &Path, title: Option<String>, deleted: bool) {
        if !self.is_local(path) {
            self.update(|r, cx| r.changed(path, title, deleted, cx));
        }
    }

    pub fn entries(&self) -> Vec<Server> {
        self.read()
            .servers()
            .iter()
            .map(|(address, name)| Server {
                address: address.clone(),
                name: name.clone(),
            })
            .collect()
    }

    pub fn workspaces(&self) -> Vec<Workspace> {
        let engine = self.read();
        let mut rows: Vec<_> = engine
            .connections()
            .iter()
            .filter(|c| c.authenticated)
            .map(|c| Workspace::new(c, engine.server_name(&c.url)))
            .collect();
        rows.sort_by(|a, b| {
            a.server
                .cmp(&b.server)
                .then_with(|| a.user.cmp(&b.user))
                .then_with(|| a.team.cmp(&b.team))
                .then_with(|| a.label.cmp(&b.label))
                .then_with(|| a.id.cmp(&b.id))
        });
        rows
    }

    pub fn refresh(&self, id: String) {
        self.update(|r, cx| {
            r.retry(cx);
            r.refresh(id, Queue::protected_paths(cx), cx);
        });
    }

    fn initialize(&self) {
        self.update(|r, cx| {
            r.recover(cx);
            #[cfg(any(target_os = "linux", target_os = "macos", windows))]
            for server in r.servers().keys() {
                for account in r.accounts(server) {
                    let id = account.id;
                    let read = async move {
                        let result =
                            super::credentials::access(&id, super::credentials::Action::Read).await;
                        (id, result)
                    };
                    Queue::schedule(cx, read, |r, cx, (id, result)| {
                        if r.connection(&id)
                            .is_none_or(|c| c.generation != 0 || !r.servers().contains_key(&c.url))
                        {
                            return;
                        }
                        match result {
                            Ok(Some(token)) => r.restore_credentials(&id, token, cx),
                            Ok(None) => {}
                            Err(error) => log::warn!("Could not restore server session: {error:#}"),
                        }
                    });
                }
            }
        });
    }
}

async fn drive(owner: Weak<Registry>, jobs: Receiver<Job>, wake: Receiver<()>) {
    if let Some(registry) = owner.upgrade() {
        registry.initialize();
    }
    let publish = jobs.for_each_concurrent(None, |job| {
        let owner = owner.clone();
        async move {
            let completion = job.await;
            if let Some(registry) = owner.upgrade() {
                registry.update(completion);
            }
        }
    });
    let tick = async {
        while let Some(registry) = owner.upgrade() {
            let active = registry
                .read()
                .connections()
                .iter()
                .any(|c| c.authenticated || !c.token.is_empty());
            if active {
                registry.update(Engine::sync);
            }
            drop(registry);
            if active {
                if let Err(error) = solor_io::sleep(Duration::from_secs(1)).await {
                    log::error!("Could not schedule server sync: {error:#}");
                    break;
                }
            } else if wake.recv().await.is_err() {
                break;
            }
        }
    };
    future::join(publish, tick).await;
}
