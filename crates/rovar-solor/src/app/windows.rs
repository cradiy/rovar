use super::{Request, Studio, Tab, workspace};
use crate::{canvas::Clipboard, chrome, storage::Startup, ui};
use anyhow::Result;
use async_channel::Sender;
use solor::{Ui, px};
use solor_platform::{Renderer, WindowHandle, WindowOptions};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    path::{Path, PathBuf},
    rc::Rc,
};

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod drag;

struct OpenFile {
    path: PathBuf,
    imported_from: Option<PathBuf>,
    protected: bool,
    #[cfg(any(unix, windows))]
    session: String,
}

pub(super) struct Entry {
    handle: WindowHandle,
    tx: Sender<Request>,
    files: Vec<OpenFile>,
    #[cfg(any(unix, windows))]
    pub(super) agent: Sender<super::agent::Call>,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    strip: solor_widgets::TabStripHandle,
    #[cfg(target_os = "linux")]
    drag_token: Rc<Cell<Option<String>>>,
}

pub(crate) struct Desktop {
    pub(super) windows: RefCell<BTreeMap<u64, Entry>>,
    pub(super) quitting: Cell<bool>,
    clipboard: RefCell<Option<Rc<Clipboard>>>,
    pub(super) metadata_writer: futures_util::lock::Mutex<()>,
    #[cfg(any(unix, windows))]
    pub(super) agent: super::agent::Service,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    platform: solor_platform::Application,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    drag: RefCell<Option<drag::Drag>>,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    delivery: RefCell<Option<drag::Delivery>>,
    next: Cell<u64>,
}

#[derive(Clone)]
pub(crate) struct Window {
    pub(super) desktop: Rc<Desktop>,
    pub(super) id: u64,
}

pub fn run(startup: Startup, ui: Ui) -> Result<()> {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        solor_platform::current_platform()?
            .with_gpu_memory_policy(solor_platform::GpuMemoryPolicy::MemoryUsage)
            .run(move |platform| Desktop::new(platform).open(startup, ui).map(|_| ()))
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        Desktop::new().open(startup, ui).map(|_| ())
    }
}

impl Desktop {
    fn new(
        #[cfg(any(target_os = "linux", target_os = "macos"))] platform: solor_platform::Application,
    ) -> Rc<Self> {
        Rc::new_cyclic(|_desktop| Self {
            windows: Default::default(),
            quitting: Cell::new(false),
            clipboard: Default::default(),
            metadata_writer: futures_util::lock::Mutex::new(()),
            #[cfg(any(unix, windows))]
            agent: super::agent::service(_desktop.clone()),
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            platform,
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            drag: RefCell::new(None),
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            delivery: RefCell::new(None),
            next: Cell::new(1),
        })
    }

    fn open(self: &Rc<Self>, startup: Startup, ui: Ui) -> Result<u64> {
        let id = self.next.get();
        self.next.set(id + 1);
        let mode = chrome::Mode::from_config(&startup.library.config.borrow());
        let options = WindowOptions::new("Rovar")
            .app_id("rovar")
            .size(px(1280.), px(800.))
            .min_size(px(840.), px(520.))
            .decorations(mode == chrome::Mode::System)
            .renderer(Renderer::Gpu);
        let ui = ui.with_assets(ui::Icons);
        let key = Window {
            desktop: self.clone(),
            id,
        };
        let root = move |window| workspace(chrome::Frame { window, mode }, key, startup);
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        self.platform.open_window_with(options, ui, root)?;
        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
        solor_platform::run_window_with(options, ui, root)?;
        Ok(id)
    }

    pub(super) fn owner(&self, path: &Path) -> Option<u64> {
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        if let Some(moving) = self.delivery.borrow().as_ref()
            && moving.tab.matches_path(path)
        {
            return Some(moving.target);
        }
        self.windows.borrow().iter().find_map(|(&id, window)| {
            window
                .files
                .iter()
                .any(|file| file.path == path || file.imported_from.as_deref() == Some(path))
                .then_some(id)
        })
    }

    pub(crate) fn protected_paths(&self) -> std::collections::BTreeSet<PathBuf> {
        let windows = self.windows.borrow();
        let paths = windows.values().flat_map(|w| {
            w.files
                .iter()
                .filter(|f| f.protected)
                .map(|f| f.path.clone())
        });
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        let paths = paths.chain(
            self.delivery
                .borrow()
                .as_ref()
                .map(|d| d.tab.file.path.clone()),
        );
        paths.collect()
    }

    pub(crate) fn refresh_servers(&self, updates: rovar_sync::Updates) {
        let updates = std::sync::Arc::new(updates);
        for entry in self.windows.borrow().values() {
            let _ = entry.tx.try_send(Request::RefreshServers(updates.clone()));
        }
    }

    #[cfg(any(unix, windows))]
    pub(super) fn session_owner(&self, session: &str) -> Option<u64> {
        self.windows.borrow().iter().find_map(|(&id, window)| {
            window
                .files
                .iter()
                .any(|file| file.session == session)
                .then_some(id)
        })
    }
}

impl Window {
    pub(crate) fn clipboard(&self) -> Option<Rc<Clipboard>> {
        self.desktop.clipboard.borrow().clone()
    }

    pub(crate) fn set_clipboard(&self, value: Option<Clipboard>) {
        let available = value.is_some();
        if self.desktop.clipboard.replace(value.map(Rc::new)).is_some() != available {
            self.broadcast(|| Request::ClipboardChanged);
        }
    }

    pub(super) fn register(
        &self,
        handle: WindowHandle,
        tx: Sender<Request>,
        #[cfg(any(unix, windows))] agent: Sender<super::agent::Call>,
    ) {
        self.desktop.windows.borrow_mut().insert(
            self.id,
            Entry {
                handle,
                tx,
                files: Vec::new(),
                #[cfg(any(unix, windows))]
                agent,
                #[cfg(any(target_os = "linux", target_os = "macos"))]
                strip: solor_widgets::TabStripHandle::new(),
                #[cfg(target_os = "linux")]
                drag_token: Default::default(),
            },
        );
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        if self
            .desktop
            .delivery
            .borrow()
            .as_ref()
            .is_some_and(|d| d.target == self.id)
        {
            self.send(self.id, Request::Receive);
        }
    }

    pub(super) fn publish(&self, tabs: &[Tab]) {
        let mut windows = self.desktop.windows.borrow_mut();
        let entry = windows.get_mut(&self.id).expect("mounted window");
        entry.files = tabs
            .iter()
            .map(|tab| OpenFile {
                path: tab.file.path.clone(),
                imported_from: tab.imported_from.clone(),
                protected: true,
                #[cfg(any(unix, windows))]
                session: tab.agent.id().into(),
            })
            .collect();
    }

    pub(super) fn protect(&self, studio: &Studio) {
        #[cfg(target_family = "wasm")]
        rovar_storage::browser::set_unsaved(studio.tabs.iter().any(Tab::dirty));
        let mut windows = self.desktop.windows.borrow_mut();
        let Some(entry) = windows.get_mut(&self.id) else {
            return;
        };
        for (index, file) in entry.files.iter_mut().enumerate() {
            let was_protected = file.protected;
            file.protected = studio
                .tabs
                .get(index)
                .is_none_or(|tab| tab.file.path != file.path || studio.protected(index));
            if was_protected && !file.protected && studio.tabs[index].pending_reload() {
                studio.request(Request::ApplyReload(file.path.clone()));
            }
        }
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pub(super) fn send(&self, id: u64, request: Request) -> bool {
        self.desktop
            .windows
            .borrow()
            .get(&id)
            .is_some_and(|window| window.tx.try_send(request).is_ok())
    }

    pub(super) fn transferring(&self) -> bool {
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        {
            let desktop = &self.desktop;
            desktop
                .drag
                .borrow()
                .as_ref()
                .is_some_and(|d| d.source == self.id)
                || desktop
                    .delivery
                    .borrow()
                    .as_ref()
                    .is_some_and(|d| d.source == self.id || d.target == self.id)
        }
        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
        false
    }

    pub(super) fn other_owner(&self, path: &Path) -> Option<u64> {
        self.desktop.owner(path).filter(|&owner| owner != self.id)
    }

    pub(super) fn open_paths(&self, closing: bool) -> Vec<PathBuf> {
        let windows = self.desktop.windows.borrow();
        let exclude_self = closing
            && windows
                .iter()
                .any(|(&id, w)| id != self.id && w.handle.is_open());
        let open = windows
            .iter()
            .filter(|(id, w)| w.handle.is_open() && !(exclude_self && **id == self.id))
            .flat_map(|(_, w)| w.files.iter().map(|file| file.path.clone()));
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        let open = open.chain(
            self.desktop
                .delivery
                .borrow()
                .as_ref()
                .map(|d| d.tab.file.path.clone()),
        );
        open.collect()
    }

    pub(super) fn activate_owner(&self, path: &Path) -> bool {
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        if self
            .desktop
            .delivery
            .borrow()
            .as_ref()
            .is_some_and(|d| d.tab.matches_path(path))
        {
            return true;
        }
        let Some(id) = self.other_owner(path) else {
            return false;
        };
        if let Some(owner) = self.desktop.windows.borrow().get(&id) {
            // Request activation during the original click so Wayland can use its serial.
            owner.handle.activate();
            let _ = owner.tx.try_send(Request::Activate(path.to_owned()));
        }
        true
    }

    pub(super) fn broadcast(&self, request: impl Fn() -> Request) {
        for (&id, win) in self.desktop.windows.borrow().iter() {
            if id != self.id {
                let _ = win.tx.try_send(request());
            }
        }
    }

    pub(super) fn refresh_others(&self) {
        self.broadcast(|| Request::Refresh);
    }
}

impl Drop for Studio {
    fn drop(&mut self) {
        self.window
            .desktop
            .windows
            .borrow_mut()
            .remove(&self.window.id);
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        self.window.return_delivery(self.window.id);
    }
}
