#[cfg(any(unix, windows))]
mod agent;
#[cfg(target_os = "android")]
mod android;
#[cfg(target_os = "android")]
pub(crate) use android::Preview;
mod appearance;
mod comparison;
#[cfg(any(test, target_os = "android", target_family = "wasm"))]
pub(crate) mod insets;
mod library;
mod open_error;
pub mod records;
mod sync;
mod windows;
pub(crate) use windows::Desktop;
pub use windows::run;

use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    time::Duration,
};

use anyhow::{Context as _, Result};
use async_channel::Sender;
use rovar_core::{paint::ColorStyle, session::Recent};
use rovar_i18n::t;
use solor::{
    AsyncContext, Context, IntoElement, Render, Signal, SignalVec, Styled, component, div,
    keyboard::{FocusHandle, Key, KeyEvent, Shortcut},
    px,
};
use solor_platform::{FilePickerOptions, WindowHandle, pick_files};
use solor_widgets::TabItem;

use crate::{
    assets, canvas, chrome,
    document::{Canvas, Tab},
    home, inspector, layers, settings,
    storage::{self, Library},
    ui::{self, Palette},
};

pub struct Studio {
    pub(crate) window: windows::Window,
    theme: appearance::Theme,
    pub library: Library,
    pub source: Option<crate::servers::Workspace>,
    comparison: Option<Box<comparison::Panel>>,
    pub catalog: assets::Catalog,
    pub tabs: Vec<Tab>,
    pub active: Option<usize>,
    open_errors: VecDeque<open_error::OpenError>,
    next: usize,
    quitting: bool,
    tx: Sender<Request>,
    shaper: solor::TextShaper,
    pub gesture: canvas::Gesture,
    pub grid_guides: bool,
    pub playback: crate::media::Playback,
    pub scrub: Option<inspector::Scrub>,
}

#[derive(Clone, Copy)]
pub struct App {
    pub state: Signal<Studio>,
    pub page_count: Signal<usize>,
    pub composition: Signal<inspector::Composition>,
    pub resize: Signal<Option<canvas::ResizeFrame>>,
    pub nodes: Signal<Option<canvas::vector::Controls>>,
    pub batch: Signal<Option<inspector::Batch>>,
    pub headers: SignalVec<TabItem>,
    pub show_tab_bar: Signal<bool>,
    pub fonts: SignalVec<String>,
    pub images: Signal<crate::media::Images>,
    pub player: Signal<Option<crate::present::Player>>,
    pub focus: FocusHandle,
    pub panels: ui::panels::Controls,
    pub layers: layers::Tree,
    pub picker: canvas::LayerPicker,
    pub menu: Signal<Option<ui::Menu>>,
    pub paint: inspector::PaintEditor,
    pub prototype: inspector::Prototype,
    pub error: Signal<String>,
    open_failed: Signal<bool>,
    pub typing: Signal<bool>,
    pending_action: Signal<Option<FocusAction>>,
    pub colors: Palette,
    pub home: home::Files,
    pub server_dialog: Signal<bool>,
    pub spaces_dialog: Signal<bool>,
    pub server_destination: Signal<crate::servers::Destination>,
    pub server_status: Signal<Option<crate::servers::Status>>,
    pub server_rows: crate::servers::Rows,
    #[cfg(any(unix, windows))]
    pub updates: settings::Updates,
    pub records: records::Prompts,
    pub imports: canvas::import::Importer,
    pub assets: assets::Panel,
    pub settings_section: Signal<settings::Section>,
    pages: solor::NavigationStack<Page>,
    #[cfg(target_os = "android")]
    pub(crate) preview: Signal<Option<Preview>>,
}

#[derive(Clone, Copy)]
enum Page {
    Workspace(FocusHandle),
    Settings(settings::Section),
}

type FocusAction = Box<dyn FnOnce(&mut Context<'_>) -> Result<()>>;

enum Request {
    #[cfg(any(target_os = "linux", target_os = "macos", windows))]
    DetachTab(uuid::Uuid),
    #[cfg(any(target_os = "linux", target_os = "macos", windows))]
    Transfer {
        tab: uuid::Uuid,
        target: Option<u64>,
        index: Option<usize>,
    },
    #[cfg(any(target_os = "linux", target_os = "macos", windows))]
    Receive,
    #[cfg(any(target_os = "linux", target_os = "macos", windows))]
    Transferred,
    Activate(PathBuf),
    Renamed(PathBuf),
    Refresh,
    ClipboardChanged,
    RefreshServers(std::sync::Arc<rovar_sync::Updates>),
    ApplyReload(PathBuf),
    Resolve(uuid::Uuid, comparison::Resolution),
    Source,
    #[cfg(target_family = "wasm")]
    SignOut(String),
    Open(solor_io::FileHandle, Option<uuid::Uuid>),
    Folders,
    Change,
    #[cfg(target_os = "android")]
    Flush,
    Save(PathBuf),
    Close(PathBuf),
    Recent {
        path: PathBuf,
        visible: bool,
    },
    Delete(PathBuf),
    Export {
        source: PathBuf,
        destination: PathBuf,
    },
    Quit,
    Preferences(&'static str),
    Appearance,
    Assets(assets::Origin, assets::Task),
    RefreshAssets(assets::Origin),
    RefreshColors(assets::Origin),
    LibraryColor {
        origin: assets::Origin,
        id: String,
        style: Option<ColorStyle>,
        previous: Option<ColorStyle>,
    },
}

impl Tab {
    fn header(&self) -> TabItem {
        TabItem::new(
            self.file.path.to_string_lossy().into_owned(),
            self.file.title.clone(),
        )
    }
}

impl Studio {
    pub fn tab(&self) -> Option<&Tab> {
        self.tabs.get(self.active?)
    }

    pub fn editor(&self) -> Option<&Canvas> {
        self.tab().filter(|tab| !tab.deleted)?.editor()
    }

    pub fn editing_page(&self) -> Option<(PathBuf, String)> {
        let tab = self.tab()?;
        Some((tab.file.path.clone(), self.editor()?.pages.active.clone()))
    }

    pub fn editor_mut(&mut self) -> Option<&mut Canvas> {
        self.tabs
            .get_mut(self.active?)
            .filter(|tab| !tab.deleted)?
            .editor_mut()
    }

    pub(crate) fn tab_at_mut(&mut self, path: &Path) -> Option<&mut Tab> {
        self.tabs.iter_mut().find(|tab| tab.file.path == path)
    }

    pub(crate) fn finish_export(&mut self, path: &Path) {
        if let Some(tab) = self.tab_at_mut(path) {
            tab.exporting = false;
            if std::mem::take(&mut tab.close_after_export) {
                self.request(Request::Close(path.into()));
            }
        }
        if self.quitting && !self.tabs.iter().any(|tab| tab.exporting) {
            self.request(Request::Quit);
        }
    }

    fn request(&self, request: Request) {
        let _ = self.tx.try_send(request);
    }

    pub fn set_preference(&mut self, key: &str, value: &str) {
        self.library.config.borrow_mut()[key] = value.into();
        if matches!(key, "theme" | "ui_font" | "language" | "titlebar") {
            self.window.broadcast(|| Request::Appearance);
        }
        self.request(Request::Preferences(if key == "language" {
            "language-save-error"
        } else {
            "settings-save-error"
        }));
    }

    pub fn reflow(&mut self, preview: bool) {
        if let Some(tab) = self.active.and_then(|i| self.tabs.get_mut(i))
            && let Err(error) = tab.reflow(&self.shaper, preview)
        {
            log::error!("Could not resolve document layout: {error:#}");
        }
    }

    pub(crate) fn tab_changed(&mut self, index: usize) {
        if self.active == Some(index) {
            self.changed();
        } else {
            self.schedule_save();
        }
    }

    pub fn changed(&mut self) {
        if self.gesture.drag.is_none() {
            self.reflow(false);
        }
        if let Some(e) = self
            .active
            .and_then(|i| self.tabs.get(i))
            .and_then(Tab::editor)
        {
            self.playback.retain(e, |id| {
                e.layer_info(id)
                    .is_some_and(|(l, p)| !e.effective_layer(l, p).hidden)
            });
        }
        self.schedule_save();
    }

    pub(crate) fn schedule_save(&self) {
        self.request(Request::Change);
    }

    pub(crate) fn cancel_gesture(&mut self) {
        self.gesture.cancel_touch();
        self.finish_scrub(false);
        self.gesture.crop = None;
        self.gesture.inline = None;
        if let Some(editor) = self
            .active
            .and_then(|i| self.tabs.get_mut(i))
            .and_then(Tab::editor_mut)
        {
            if self.gesture.drag.is_some() {
                self.gesture.cancel_drag(editor);
            }
            if let Some(id) = self.gesture.text.take() {
                editor.seal_text_edits();
                if let Some(t) = editor.texts.iter_mut().find(|t| t.id == id) {
                    t.editor.editing = false;
                }
            }
            // Leaving the canvas cancels an active drag but keeps points already placed.
            if self.gesture.finish_pen(editor) {
                self.schedule_save();
            }
        }
        self.reflow(false);
    }

    pub fn activate(&mut self, index: Option<usize>) {
        if self.active == index {
            return;
        }
        self.end_comparison();
        self.cancel_gesture();
        self.reset_canvas();
        self.active = index;
        self.select_library();
        self.reflow(false);
    }

    fn reset_canvas(&mut self) {
        let size = self.gesture.size.get();
        self.gesture = canvas::Gesture::default();
        self.gesture.size.set(size);
        self.playback.clear();
    }

    fn cycle_tab(&mut self, backwards: bool) {
        let count = self.tabs.len();
        if count == 0 {
            return;
        }
        let index = match (self.active, backwards) {
            (Some(i), true) if i > 0 => i - 1,
            (_, true) => count - 1,
            (Some(i), false) => (i + 1) % count,
            (None, false) => 0,
        };
        self.activate(Some(index));
    }

    fn open_recent(&mut self, file: Recent) -> Option<TabItem> {
        if self
            .library
            .session
            .borrow()
            .removed_recent
            .contains(&file.path)
        {
            self.request(Request::Recent {
                path: file.path.clone(),
                visible: true,
            });
        }
        if let Some(index) = self.tabs.iter().position(|tab| tab.file.path == file.path) {
            self.activate(Some(index));
            return None;
        }
        Some(self.push(Tab::restored(file)))
    }

    fn local_file(&self, path: &Path) -> Option<Recent> {
        self.tabs
            .iter()
            .find(|tab| tab.matches_path(path))
            .map(|tab| tab.file.clone())
            .or_else(|| {
                self.library
                    .session
                    .borrow()
                    .recent
                    .iter()
                    .find(|file| file.path == path)
                    .cloned()
            })
    }

    pub(crate) fn folders_changed(&self) {
        self.window.refresh_others();
        self.request(Request::Folders);
    }

    fn place_new(&self, tab: &Tab, folder: Option<uuid::Uuid>) {
        self.track(tab);
        if let Some(id) = folder {
            // A folder can disappear in another window while the file picker is open.
            let mut session = self.library.session.borrow_mut();
            if session
                .folders
                .move_file(self.source_id(), &tab.file.path, Some(id))
                .is_err()
            {
                log::info!("Destination folder no longer exists, keeping document at the root");
            }
        }
    }

    fn create(&mut self, title: Option<String>, folder: Option<uuid::Uuid>) -> TabItem {
        let tab = Tab::new(&self.library.directory, self.next, title);
        self.place_new(&tab, folder);
        let item = self.push(tab);
        self.request(Request::Change);
        item
    }

    fn push(&mut self, tab: Tab) -> TabItem {
        let header = tab.header();
        self.next += 1;
        self.library.session.borrow_mut().remember(tab.file.clone());
        self.tabs.push(tab);
        self.window.publish(&self.tabs);
        self.activate(Some(self.tabs.len() - 1));
        header
    }

    pub fn reorder(&mut self, from: usize, to: usize) {
        let active = self.tab().map(|t| t.file.path.clone());
        let tab = self.tabs.remove(from);
        self.tabs.insert(to, tab);
        self.window.publish(&self.tabs);
        self.active = self
            .tabs
            .iter()
            .position(|tab| Some(&tab.file.path) == active.as_ref());
        self.changed();
    }

    fn remove(&mut self, index: usize) -> Tab {
        if self.active == Some(index) {
            self.activate(None);
        }
        let mut tab = self.tabs.remove(index);
        tab.sync_recent(&mut self.library.session.borrow_mut());
        self.window.publish(&self.tabs);
        if let Some(current) = &mut self.active
            && *current > index
        {
            *current -= 1;
        }
        tab
    }

    fn session(&mut self, closing: bool) -> Result<(PathBuf, Vec<u8>)> {
        if !self.window.desktop.quitting.get() {
            self.library.set_open_files(self.window.open_paths(closing));
        }
        let mut session = self.library.session.borrow_mut();
        for tab in &mut self.tabs {
            tab.sync_recent(&mut session);
        }
        Ok((
            self.library.directory.join("session.json"),
            serde_json::to_vec(&*session)?,
        ))
    }
}

impl App {
    fn page(self, page: solor::LazyPage) -> solor::LazyPage {
        #[cfg(target_family = "wasm")]
        let page = {
            let colors = self.colors;
            page.loading(move || component(move |cx| ui::loading(colors, cx)))
                .on_load_error(move |_, retry| {
                    ui::empty(colors, ui::icons::CIRCLE_ALERT, t("assets-load-failed"))
                        .bg(colors.workspace)
                        .when_some(retry, |el, retry| {
                            el.child(
                                ui::dialog_button("assets-retry")
                                    .bg(colors.selected)
                                    .text_color(colors.accent)
                                    .on_click(move |cx| retry.retry(cx)),
                            )
                        })
                })
        };
        page
    }

    #[cfg(any(unix, windows))]
    pub(crate) fn settings_open(self, r: &solor::ReadContext<'_>) -> Result<bool> {
        Ok(r.read_prop(&self.pages.can_pop())?)
    }

    #[cfg(any(unix, windows))]
    pub(crate) fn workspace_busy(self, r: &solor::ReadContext<'_>) -> Result<bool> {
        Ok(self.settings_open(r)? || self.busy(r)?)
    }

    #[cfg(any(unix, windows))]
    pub(crate) fn busy(self, r: &solor::ReadContext<'_>) -> Result<bool> {
        let s = r.read(self.state)?;
        Ok(s.quitting
            || *r.read(self.updates.open)?
            || s.comparison.is_some()
            || *r.read(self.open_failed)?
            || *r.read(self.server_dialog)?
            || *r.read(self.spaces_dialog)?
            || *r.read(self.records.rename)?
            || *r.read(self.records.delete)?
            || *r.read(self.home.prompts.open)?
            || r.read(self.home.launch)?.is_some()
            || *r.read(self.imports.open)?
            || *r.read(self.picker.open)?
            || r.read(self.menu)?.is_some()
            || r.read(self.player)?.is_some()
            || *r.read(self.panels.resizing)?
            || self.layers.busy(r)?
            || self.assets.busy(r)?)
    }

    pub fn edit(self, cx: &mut Context<'_>, f: impl FnOnce(&mut Canvas)) -> Result<()> {
        cx.update_in_place(self.state, |studio| {
            if let Some(editor) = studio.editor_mut() {
                f(editor);
                studio.changed();
            }
        })
    }

    /// Solor dispatches blur after the event callback. Let the field commit to
    /// its original selection before switching layers or documents.
    pub(crate) fn after_input(
        self,
        cx: &mut Context<'_>,
        action: impl FnOnce(&mut Context<'_>) -> Result<()> + 'static,
    ) -> Result<()> {
        cx.focus(self.focus)?;
        if *cx.read(self.typing)? {
            cx.update_in_place(self.pending_action, |slot| *slot = Some(Box::new(action)))
        } else {
            action(cx)
        }
    }

    pub fn new_tab(self, cx: &mut Context<'_>) -> Result<()> {
        if self.home.is_phone() {
            return Ok(());
        }
        self.after_input(cx, move |cx| {
            cx.set(self.menu, None)?;
            let folder = self.home.destination(self, cx)?;
            let header = cx.update_in_place(self.state, |s| s.create(None, folder))?;
            self.headers.push(header, cx)?;
            Ok(())
        })
    }

    pub(crate) fn select_tab(self, cx: &mut Context<'_>, index: Option<usize>) -> Result<()> {
        self.after_input(cx, move |cx| {
            cx.set(self.menu, None)?;
            cx.update_in_place(self.state, |s| s.activate(index))
        })
    }

    pub fn open_recent(self, file: Recent, cx: &mut Context<'_>) -> Result<()> {
        if cx.read(self.state)?.window.activate_owner(&file.path) {
            return Ok(());
        }
        cx.focus(self.focus)?;
        if let Some(header) = cx.update_in_place(self.state, |s| s.open_recent(file))? {
            self.headers.push(header, cx)?;
            cx.read(self.state)?.request(Request::Change);
        }
        Ok(())
    }

    fn load_tab(self, cx: &mut Context<'_>) -> solor::Div {
        let studio = cx.read(self.state).expect("workspace");
        let loading = studio.tab().expect("loading tab");
        let file = loading.file.clone();
        let token = loading.token;
        let directory = studio.library.directory.clone();
        let local = studio.library.servers.is_local(&file.path);
        cx.spawn(move |cx| async move {
            let result = Tab::open(file, &directory, local).await;
            let failed = cx.update_in_place(self.state, |studio| {
                let index = studio.active?;
                let tab = studio.tabs.get_mut(index)?;
                if tab.token != token {
                    return None;
                }
                match result {
                    Ok(mut loaded) => {
                        loaded.token = token;
                        loaded.file.title = std::mem::take(&mut tab.file.title);
                        if loaded.file.preview != tab.file.preview {
                            loaded.sync_recent(&mut studio.library.session.borrow_mut());
                        }
                        *tab = loaded;
                        studio.window.publish(&studio.tabs);
                        studio.reflow(false);
                        None
                    }
                    Err(error) => {
                        let title = tab.file.title.clone();
                        studio.remove(index);
                        studio.show_open_error(token, title, error);
                        studio.request(Request::Change);
                        Some(index)
                    }
                }
            })?;
            if let Some(index) = failed {
                cx.splice(self.headers, index..index + 1, [])?;
                cx.set(self.open_failed, true)?;
            }
            Ok(())
        });
        ui::loading(self.colors, cx)
    }

    pub fn choose_file(self, cx: &mut Context<'_>) -> Result<()> {
        let tx = cx.read(self.state)?.tx.clone();
        let folder = self.home.destination(self, cx)?;
        cx.set(self.menu, None)?;
        cx.spawn(move |cx| async move {
            let options = FilePickerOptions::default()
                .title(t("open-document"))
                .filter("Rovar", ["rovar"]);
            match pick_files(options).await {
                Ok(files) => {
                    for file in files {
                        tx.send(Request::Open(file, folder)).await?;
                    }
                }
                Err(error) => cx.set(self.error, ui::error("file-dialog-error", error))?,
            }
            Ok(())
        })
        .detach();
        Ok(())
    }

    pub fn close(self, cx: &mut Context<'_>, path: &Path) -> Result<()> {
        cx.focus(self.focus)?;
        cx.read(self.state)?.request(Request::Close(path.into()));
        Ok(())
    }

    pub(crate) fn close_current(self, cx: &mut Context<'_>, window: bool) -> Result<()> {
        if !window && let Some(path) = cx.read(self.state)?.tab().map(|tab| tab.file.path.clone()) {
            self.close(cx, &path)?;
        } else if window || cfg!(target_os = "macos") {
            cx.read(self.state)?.request(Request::Quit);
        }
        Ok(())
    }

    #[cfg(any(target_os = "linux", target_os = "macos", windows))]
    pub(crate) fn quit(self, cx: &Context<'_>) -> Result<()> {
        let studio = cx.read(self.state)?;
        if !studio.window.desktop.quitting.replace(true) {
            // Capture all tabs before individual windows finish saving and disappear.
            studio
                .library
                .set_open_files(studio.window.open_paths(false));
            studio.window.broadcast(|| Request::Quit);
            studio.request(Request::Quit);
        }
        Ok(())
    }

    pub fn preference(self, cx: &mut Context<'_>, name: &str, value: &str) -> Result<()> {
        cx.set(self.menu, None)?;
        if cx.read(self.state)?.library.config.borrow()[name].as_str() == Some(value) {
            return Ok(());
        }
        cx.update_in_place(self.state, |s| s.set_preference(name, value))?;
        #[cfg(target_family = "wasm")]
        if crate::WEB_SERVER && name == "language" && cx.read(self.state)?.source.is_none() {
            // The sign-in page translates its card without restarting authentication.
            return Ok(());
        }
        let theme = cx.read(self.state)?.theme;
        if name == "theme" {
            theme.select(cx, self.home.is_phone())
        } else {
            theme.remount(cx)
        }
    }

    pub fn save(self, cx: &mut Context<'_>) -> Result<()> {
        cx.set(self.menu, None)?;
        let studio = cx.read(self.state)?;
        if let Some(tab) = studio
            .tab()
            .filter(|tab| tab.editor().is_some() && !tab.deleted)
        {
            studio.request(Request::Save(tab.file.path.clone()));
        }
        Ok(())
    }

    pub fn export(self, cx: &mut Context<'_>) -> Result<()> {
        cx.set(self.menu, None)?;
        let Some((source, title, tx)) = cx.update_in_place(self.state, |studio| {
            let tab = studio.tabs.get_mut(studio.active?)?;
            if tab.exporting || tab.editor().is_none() {
                return None;
            }
            tab.exporting = true;
            let title = tab.file.title.replace(['/', '\\', ':'], "-");
            Some((
                tab.file.path.clone(),
                format!("{title}.rovar"),
                studio.tx.clone(),
            ))
        })?
        else {
            return Ok(());
        };
        cx.spawn(move |cx| async move {
            #[cfg(target_family = "wasm")]
            let picked = Ok::<_, anyhow::Error>(Some(PathBuf::from(title)));
            #[cfg(not(target_family = "wasm"))]
            let picked = solor_platform::pick_save_file(&title)
                .await
                .and_then(|file| {
                    file.map(|file| {
                        file.path()
                            .map(Path::to_owned)
                            .context("A local .rovar file is required")
                    })
                    .transpose()
                });
            match picked {
                Ok(Some(mut destination)) => {
                    if destination.extension().is_none() {
                        destination.set_extension("rovar");
                    }
                    tx.send(Request::Export {
                        source,
                        destination,
                    })
                    .await?;
                }
                other => {
                    cx.update_in_place(self.state, |studio| studio.finish_export(&source))?;
                    if let Err(error) = other {
                        cx.set(self.error, format!("{error:#}"))?;
                    }
                }
            }
            Ok(())
        })
        .detach();
        Ok(())
    }

    pub fn servers(self, cx: &mut Context<'_>) -> Result<()> {
        #[cfg(target_family = "wasm")]
        let destination = {
            let Some(id) = cx.read(self.state)?.source_id() else {
                return Ok(());
            };
            crate::servers::Destination::SignOut(id.to_owned())
        };
        #[cfg(not(target_family = "wasm"))]
        let destination = crate::servers::Destination::List;
        self.open_servers(cx, destination)
    }

    #[cfg(target_family = "wasm")]
    pub fn sign_out(self, cx: &mut Context<'_>, id: String) -> Result<()> {
        cx.set(self.server_dialog, false)?;
        cx.read(self.state)?.request(Request::SignOut(id));
        Ok(())
    }

    pub fn open_servers(
        self,
        cx: &mut Context<'_>,
        destination: crate::servers::Destination,
    ) -> Result<()> {
        cx.set(self.menu, None)?;
        cx.focus(self.focus)?;
        cx.set(self.server_destination, destination)?;
        cx.set(self.server_dialog, true)
    }

    pub fn settings(self, cx: &mut Context<'_>, section: settings::Section) -> Result<()> {
        cx.set(self.menu, None)?;
        #[cfg(any(target_os = "android", target_family = "wasm"))]
        if self.home.is_phone() {
            if section == settings::Section::About {
                return self.pages.push(Page::Settings(section), cx);
            }
            if cx.read(self.state)?.tab().is_none() {
                cx.focus(self.focus)?;
                return self.home.show_settings(cx);
            }
        }
        cx.set(self.settings_section, section)?;
        if matches!(self.pages.current(cx)?, Page::Settings(_)) {
            return Ok(());
        }
        cx.update_in_place(self.state, |studio| {
            studio.cancel_gesture();
            studio.playback.clear();
        })?;
        self.pages.push(Page::Settings(section), cx)
    }

    #[cfg(any(target_os = "android", target_family = "wasm"))]
    pub(crate) fn phone_settings_tab(self, wide: bool) -> solor::LazyPage {
        self.page(phone_settings_page(self, wide))
    }

    pub fn back(self, cx: &mut Context<'_>) -> Result<()> {
        self.pages.pop(cx)?;
        if let Page::Workspace(focus) = *self.pages.current(cx)? {
            cx.focus(focus)?;
        }
        Ok(())
    }

    pub fn sidebar_dragging(self, cx: &Context<'_>) -> Result<bool> {
        Ok(*cx.read(self.panels.resizing)?
            || self.layers.sorting(cx)?
            || self.assets.dragging(cx)?)
    }

    fn cancel_sidebar_drag(self, cx: &mut Context<'_>) -> Result<bool> {
        Ok(self.panels.cancel(cx)?
            || self.layers.cancel_sort(cx)?
            || self.assets.cancel_drag(cx)?)
    }

    pub fn history(self, cx: &mut Context<'_>, redo: bool) -> Result<()> {
        if self.cancel_sidebar_drag(cx)? {
            return Ok(());
        }
        if !cx.read(self.state)?.gesture.idle() {
            return cx.update_in_place(self.state, |studio| {
                if let Some(pen) = studio.gesture.pen.as_mut() {
                    studio.gesture.drag = None;
                    pen.replay(redo);
                } else {
                    studio.cancel_gesture();
                }
            });
        }
        if cx.read(self.state)?.scrub.is_some() {
            self.paint.cancel(self, cx)?;
            return self.paint.sync(self, cx);
        }
        if matches!(
            cx.read(self.menu)?,
            Some(
                ui::Menu::Prototype(..)
                    | ui::Menu::Picker(inspector::Field {
                        source: inspector::Source::Action(_),
                        ..
                    })
            )
        ) {
            cx.set(self.menu, None)?;
            cx.focus(self.focus)?;
        }
        if matches!(cx.read(self.menu)?, Some(ui::Menu::Styles(_))) {
            self.paint.dismiss(self, cx)?;
        }
        let shaper = cx.text_shaper();
        let result = cx.update_in_place(self.state, |studio| -> Result<()> {
            if let Some(editor) = studio.editor_mut()
                && editor.replay_history(redo, canvas::measure(&shaper))?
            {
                editor.duplicate = None;
                studio.changed();
            }
            Ok(())
        })?;
        if let Err(error) = result {
            cx.set(self.error, format!("{error:#}"))?;
        }
        self.paint.sync(self, cx)
    }
}

#[derive(Clone, Copy)]
enum SaveScope<'a> {
    All,
    Quit,
    Tab(&'a Path),
    Closing(&'a Path),
}

#[derive(Clone)]
struct Documents {
    window: windows::Window,
    shaper: solor::TextShaper,
    home: home::Files,
    state: Signal<Studio>,
    headers: SignalVec<TabItem>,
    server_rows: crate::servers::Rows,
    images: Signal<crate::media::Images>,
    open_failed: Signal<bool>,
}

impl Documents {
    async fn import_external(&self, cx: &AsyncContext, path: &Path) -> Result<Option<Tab>> {
        let directory = cx.read(self.state, |s| -> Result<_> {
            anyhow::ensure!(
                s.library.servers.accessible(path),
                "{}",
                t("server-account-mismatch")
            );
            Ok(s.local_file(path)
                .is_none()
                .then(|| s.library.directory.clone()))
        })??;
        match directory {
            Some(dir) => Tab::import(path.to_owned(), &dir).await.map(Some),
            None => Ok(None),
        }
    }

    fn open(
        &self,
        cx: &AsyncContext,
        path: &Path,
        imported: Option<Tab>,
        folder: Option<uuid::Uuid>,
    ) -> Result<usize> {
        let (header, index) = cx.update_in_place(self.state, |s| -> Result<_> {
            // Another open may have finished while the archive was being read.
            let header = if let Some(file) = s.local_file(path) {
                s.open_recent(file)
            } else {
                let tab = imported.context("Document is no longer available")?;
                s.place_new(&tab, folder);
                Some(s.push(tab))
            };
            Ok((header, s.active.expect("opened tab")))
        })??;
        cx.extend(self.headers, header)?;
        Ok(index)
    }

    async fn write_tab(&self, cx: &AsyncContext, path: &Path, directory: &Path) -> Result<bool> {
        let pending = cx.update_in_place(self.state, |s| {
            if s.gesture.drag.is_some() && s.tab().is_some_and(|tab| tab.file.path == path) {
                return None;
            }
            let tab = s.tab_at_mut(path)?;
            if tab.deleted || tab.editor()?.history.borrow().is_previewing() {
                return None;
            }
            if !tab.dirty() {
                tab.error = None;
                return None;
            }
            tab.saving = true;
            Some(tab.snapshot(&self.shaper))
        })?;
        let Some(pending) = pending else {
            return Ok(false);
        };
        let result = match pending {
            Ok(save) => save.write(directory).await,
            Err(error) => Err(error),
        };
        cx.update_in_place(self.state, |studio| {
            let Some(tab) = studio.tab_at_mut(path) else {
                return Ok(false);
            };
            tab.saving = false;
            tab.error = result.as_ref().err().map(|error| format!("{error:#}"));
            tab.saved(result.with_context(|| tab.file.title.clone())?);
            studio.library.frame_index.borrow_mut().invalidate(path);
            studio.library.servers.changed(path, None, false);
            Ok(true)
        })?
    }

    async fn save(&self, cx: &AsyncContext, scope: SaveScope<'_>) -> Result<()> {
        let (directory, paths) = cx.read(self.state, |studio| {
            let paths = match scope {
                SaveScope::All | SaveScope::Quit => studio
                    .tabs
                    .iter()
                    .filter(|tab| tab.dirty() || tab.error.is_some())
                    .map(|tab| tab.file.path.clone())
                    .collect(),
                SaveScope::Tab(path) | SaveScope::Closing(path) => vec![path.to_owned()],
            };
            (studio.library.directory.clone(), paths)
        })?;
        // Snapshot one document at a time. A failed writer must not block other tabs.
        let mut changed = false;
        let mut failures = Vec::new();
        let mut closing = None;
        for path in paths {
            let path = self.preserve_edits(cx, &path)?.unwrap_or(path);
            match self.write_tab(cx, &path, &directory).await {
                Ok(saved) => changed |= saved,
                Err(error) => failures.push(format!("{error:#}")),
            }
            if matches!(scope, SaveScope::Closing(_)) {
                closing = Some(path);
            }
        }
        if let Some(path) = closing {
            if failures.is_empty() {
                self.remove_tab(cx, &path, false)?;
            } else {
                cx.update_in_place(self.state, |s| {
                    if let Some(tab) = s.tab_at_mut(&path) {
                        tab.closing = false;
                    }
                })?;
            }
        }
        self.persist_session(cx, failures.is_empty() && matches!(scope, SaveScope::Quit))
            .await?;
        if changed {
            self.home.refresh_catalog(self.state, cx)?;
            self.window.refresh_others();
        }
        anyhow::ensure!(failures.is_empty(), "{}", failures.join("\n"));
        Ok(())
    }

    fn remove_tab(&self, cx: &AsyncContext, path: &Path, deleted: bool) -> Result<()> {
        let removed = cx.update_in_place(self.state, |studio| {
            let index = studio.tabs.iter().position(|t| t.file.path == path)?;
            if !deleted && studio.tabs[index].dirty() {
                studio.request(Request::Close(path.into()));
                return None;
            }
            studio.remove(index);
            Some(index)
        })?;
        if let Some(index) = removed {
            cx.splice(self.headers, index..index + 1, [])?;
            cx.update_in_place(self.images, crate::media::Images::prune)?;
        }
        Ok(())
    }

    async fn persist_session(&self, cx: &AsyncContext, closing: bool) -> Result<()> {
        let _writer = self.window.desktop.metadata_writer.lock().await;
        let (path, bytes) = cx.update_in_place(self.state, |s| s.session(closing))??;
        storage::replace(path, &bytes).await
    }

    async fn handle(
        &self,
        cx: &AsyncContext,
        request: Request,
        window: &WindowHandle,
    ) -> Result<()> {
        match request {
            #[cfg(any(target_os = "linux", target_os = "macos", windows))]
            Request::DetachTab(tab) => self.detach_tab(cx, tab),
            #[cfg(any(target_os = "linux", target_os = "macos", windows))]
            Request::Transfer { tab, target, index } => self.transfer(cx, tab, target, index),
            #[cfg(any(target_os = "linux", target_os = "macos", windows))]
            Request::Receive => self.receive(cx, window),
            #[cfg(any(target_os = "linux", target_os = "macos", windows))]
            Request::Transferred => {
                if cx.read(self.state, |s| s.quitting || s.tabs.is_empty())? {
                    cx.read(self.state, |s| s.request(Request::Quit))?;
                } else {
                    self.persist_session(cx, false).await?;
                }
                Ok(())
            }
            Request::Activate(path) => {
                cx.update_in_place(self.state, |s| {
                    if let Some(i) = s.tabs.iter().position(|tab| tab.matches_path(&path)) {
                        s.activate(Some(i));
                    }
                })?;
                Ok(())
            }
            Request::Renamed(path) => self.renamed(cx, &path),
            Request::Refresh => self.home.refresh_catalog(self.state, cx),
            // The layer fragment belongs to the desktop. Invalidate the other
            // windows' menu states without copying the fragment into each one.
            Request::ClipboardChanged => cx.update_in_place(self.state, |_| ()),
            Request::RefreshServers(updates) => self.refresh_servers(cx, &updates).await,
            Request::ApplyReload(path) => cx.update_in_place(self.state, |s| {
                if let Some(i) = s.tabs.iter().position(|tab| tab.file.path == path) {
                    s.apply_reload(i);
                }
            }),
            Request::Resolve(id, resolution) => self.resolve_comparison(cx, id, resolution).await,
            Request::Source => self.home.switch_workspace(self.state, cx),
            #[cfg(target_family = "wasm")]
            Request::SignOut(id) => self.sign_out(cx, id).await,
            Request::Recent { path, visible } => self.set_recent(cx, &path, visible).await,
            Request::Delete(path) => self.delete(cx, &path).await,
            Request::Folders => self.persist_session(cx, false).await,
            Request::Open(file, folder) => {
                let title = || {
                    Path::new(file.name())
                        .file_stem()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned()
                };
                #[cfg(not(any(target_family = "wasm", target_os = "android")))]
                let path = file
                    .path()
                    .context("A local .rovar file is required")?
                    .to_owned();
                #[cfg(any(target_family = "wasm", target_os = "android"))]
                let temporary = storage::stage_archive(
                    &file,
                    &cx.read(self.state, |s| s.library.directory.clone())?,
                )
                .await?;
                #[cfg(any(target_family = "wasm", target_os = "android"))]
                let path = temporary.to_path_buf();
                if self.window.activate_owner(&path) {
                    return Ok(());
                }
                let imported = self.import_external(cx, &path).await;
                #[cfg(any(target_family = "wasm", target_os = "android"))]
                let imported = imported.map(|tab| {
                    tab.map(|mut tab| {
                        tab.file.title = title();
                        tab.imported_from = None;
                        tab
                    })
                });
                if self.window.activate_owner(&path) {
                    return Ok(());
                }
                // The phone reader has no tab strip. Keep the previous document
                // until the next import succeeds, including multi-file picks.
                let previous = if self.home.is_phone() {
                    cx.read(self.state, |s| s.tab().map(|tab| tab.file.path.clone()))?
                } else {
                    None
                };
                let index = match imported.and_then(|tab| self.open(cx, &path, tab, folder)) {
                    Ok(index) => index,
                    Err(error) => {
                        let title = title();
                        cx.update_in_place(self.state, |studio| {
                            studio.show_open_error(uuid::Uuid::new_v4(), title, error);
                        })?;
                        return cx.set(self.open_failed, true);
                    }
                };
                let path = cx.read(self.state, |s| s.tabs[index].file.path.clone())?;
                if let Some(previous) = previous
                    && previous != path
                {
                    self.remove_tab(cx, &previous, false)?;
                }
                self.save(cx, SaveScope::Tab(&path)).await
            }
            Request::Close(path) => {
                if cx.update_in_place(self.state, |s| {
                    if let Some(tab) = s.tab_at_mut(&path) {
                        tab.closing = true;
                        if tab.exporting {
                            tab.close_after_export = true;
                            return true;
                        }
                    }
                    if s.tab().is_some_and(|t| t.file.path == path) {
                        s.cancel_gesture();
                    }
                    false
                })? {
                    return Ok(());
                }
                self.save(cx, SaveScope::Closing(&path)).await
            }
            Request::Export {
                source,
                destination,
            } => {
                let Some((snapshot, root)) = cx.update_in_place(self.state, |studio| {
                    if studio.tab().is_some_and(|tab| tab.file.path == source) {
                        studio.cancel_gesture();
                    }
                    let tab = studio.tab_at_mut(&source)?;
                    Some((tab.snapshot(&self.shaper), studio.library.directory.clone()))
                })?
                else {
                    return Ok(());
                };
                let result = match snapshot {
                    Ok(save) => save.export(root, destination).await,
                    Err(error) => Err(error),
                };
                cx.update_in_place(self.state, |studio| studio.finish_export(&source))?;
                result
            }
            Request::Quit => {
                #[cfg(any(target_os = "linux", target_os = "macos", windows))]
                self.window.cancel_drag();
                if cx.update_in_place(self.state, |studio| {
                    studio.cancel_gesture();
                    studio.quitting = true;
                    self.window.transferring() || studio.tabs.iter().any(|tab| tab.exporting)
                })? {
                    return Ok(());
                }
                if let Err(error) = self.save(cx, SaveScope::Quit).await {
                    self.window.desktop.quitting.set(false);
                    cx.update_in_place(self.state, |studio| studio.quitting = false)?;
                    return Err(error);
                }
                if cx.read(self.state, |studio| studio.tabs.iter().any(Tab::dirty))? {
                    cx.read(self.state, |studio| studio.request(Request::Quit))?;
                } else {
                    window.close();
                }
                Ok(())
            }
            Request::Preferences(_) => {
                let _writer = self.window.desktop.metadata_writer.lock().await;
                let (path, config) = cx.read(self.state, |studio| {
                    (
                        studio.library.settings.clone(),
                        studio.library.config.borrow().clone(),
                    )
                })?;
                Library::save_config(path, config).await
            }
            Request::Appearance => cx.read(self.state, |s| s.theme)?.sync(cx),
            Request::Assets(origin, task) => self.update_components(cx, origin, task).await,
            Request::RefreshAssets(origin) => cx.update_in_place(self.state, |s| {
                if s.catalog.origin.as_ref() == Some(&origin) && s.catalog.ready {
                    s.update_assets(assets::Task::Refresh);
                }
            }),
            Request::RefreshColors(origin) => self.load_colors(cx, origin).await,
            Request::LibraryColor {
                origin,
                id,
                style,
                previous,
            } => self.store_color(cx, origin, id, style, previous).await,
            Request::Change => self.save(cx, SaveScope::All).await,
            // Receiving this message already ended any pending Change delay.
            #[cfg(target_os = "android")]
            Request::Flush => Ok(()),
            Request::Save(path) => self.save(cx, SaveScope::Tab(&path)).await,
        }
    }
}

fn workspace(
    frame: chrome::Frame,
    windows: windows::Window,
    startup: storage::Startup,
) -> impl Render {
    component(move |cx| {
        let storage::Startup {
            library,
            unlisted,
            warning,
        } = startup;
        let window = frame.window.clone();
        #[cfg(any(target_os = "linux", target_os = "macos", windows))]
        let native_menu = ui::NativeMenu::new(cx, &window);
        #[cfg(target_os = "linux")]
        {
            // An occluded Wayland surface can block the entire event loop in
            // FIFO presentation while the compositor withholds frame callbacks.
            use solor_platform::FramePacing;
            let handle = window.clone();
            window
                .observe_state(move |state| {
                    handle.set_frame_pacing(if state.active {
                        FramePacing::Vsync
                    } else {
                        FramePacing::Limit(30)
                    });
                })
                .bind_to(cx);
        }
        let (tx, rx) = async_channel::unbounded();
        #[cfg(target_os = "android")]
        android::observe_lifecycle(cx, tx.clone());
        let preferences = library.config.clone();
        let refresh = tx.clone();
        let mut previous = window.color_scheme();
        window
            .observe_color_scheme(move |scheme| {
                let config = preferences.borrow();
                if settings::dark_theme(&config, previous) != settings::dark_theme(&config, scheme)
                {
                    let _ = refresh.try_send(Request::Appearance);
                }
                previous = scheme;
            })
            .bind_to(cx);
        let initial = windows.id == 1;
        let home = home::Files::new(cx);
        let tabs: Vec<_> = if initial && !crate::WEB_SERVER && !home.is_phone() {
            library
                .session
                .borrow()
                .open_files()
                .filter(|file| library.servers.is_local(&file.path))
                .cloned()
                .map(Tab::restored)
                .collect()
        } else {
            Vec::new()
        };
        let headers = cx.signal_vec(tabs.iter().map(Tab::header));
        let server_rows = crate::servers::Rows::new(cx, &library.servers);
        library.servers.start(&windows.desktop, cx);
        let errors = cx.signal(warning);
        let open_failed = cx.signal(false);
        let playback = crate::media::Playback::new(cx, window.clone(), errors);
        let transition = solor::SnapshotTransition::new(cx);
        let dark = settings::dark_theme(&library.config.borrow(), window.color_scheme());
        let theme = appearance::Theme::new(cx, dark, &transition);
        let appearance = theme.current;
        let state = cx.signal(Studio {
            theme,
            window: windows.clone(),
            library,
            source: None,
            comparison: None,
            playback,
            catalog: Default::default(),
            shaper: cx.text_shaper(),
            next: tabs.len() + 1,
            quitting: false,
            tabs,
            active: None,
            open_errors: VecDeque::new(),
            tx: tx.clone(),
            scrub: None,
            gesture: Default::default(),
            grid_guides: true,
        });
        let images = crate::media::Images::attach(cx);
        let documents = Documents {
            window: windows.clone(),
            home,
            open_failed,
            shaper: cx.text_shaper(),
            state,
            headers,
            server_rows,
            images,
        };
        let root = Page::Workspace(FocusHandle::new());
        #[cfg(target_os = "android")]
        let pages = {
            let window = window.clone();
            cx.navigation_stack_with_transition(root, move |action| android::slide(&window, action))
        };
        #[cfg(not(target_os = "android"))]
        let pages = cx.navigation_stack(root);
        let settings_section = cx.signal(settings::Section::General);
        #[cfg(any(unix, windows))]
        let (endpoint, agent) = agent::start(cx, documents.clone(), window.clone());
        windows.register(
            window.clone(),
            tx.clone(),
            #[cfg(any(unix, windows))]
            agent,
        );
        windows.publish(&cx.read(state).expect("workspace").tabs);
        windows.protect(cx.read(state).expect("workspace"));
        cx.subscribe(state, |s| s.window.protect(s))
            .expect("workspace activity");
        #[cfg(any(unix, windows))]
        let updates = settings::Updates::start(cx, state, initial);
        // Android also consults the close guard for system Back. At Home the
        // Activity must be free to return to the launcher without closing tabs.
        #[cfg(not(target_os = "android"))]
        window.set_close_guard(move || tx.try_send(Request::Quit).is_err());
        cx.spawn(move |cx| async move {
            if !unlisted.is_empty() {
                let recovered = storage::work(move || {
                    unlisted
                        .into_iter()
                        .filter_map(|path| {
                            crate::document::recover(path)
                                .inspect_err(|error| {
                                    log::warn!("Could not recover document: {error:#}");
                                })
                                .ok()
                        })
                        .collect::<Vec<_>>()
                })
                .await?;
                if !recovered.is_empty() {
                    cx.update_in_place(state, |studio| {
                        for file in recovered {
                            studio
                                .library
                                .session
                                .borrow_mut()
                                .recover(file, || t("recovered-document").into());
                        }
                        studio.request(Request::Change);
                    })?;
                    home.refresh_catalog(state, &cx)?;
                }
            }
            #[cfg(not(target_family = "wasm"))]
            for path in std::env::args_os().skip(1).filter(|_| initial) {
                if let Err(error) = documents
                    .handle(&cx, Request::Open(storage::file(path), None), &window)
                    .await
                {
                    log::error!("{error:#}");
                    cx.set(errors, format!("{error:#}"))?;
                }
            }
            let mut next = None;
            let mut save_error: Option<String> = None;
            let mut preference_error = None;
            loop {
                let request = match next.take() {
                    Some(request) => request,
                    None => match rx.recv().await {
                        Ok(request) => request,
                        Err(_) => break,
                    },
                };
                if matches!(request, Request::Change) {
                    // Coalesce edits, but wake on backgrounding, close or explicit save.
                    use futures_util::future::{Either, select};
                    let delay = solor_io::sleep(Duration::from_millis(250));
                    futures_util::pin_mut!(delay);
                    loop {
                        let recv = rx.recv();
                        futures_util::pin_mut!(recv);
                        match select(delay.as_mut(), recv).await {
                            Either::Left((result, _)) => {
                                result?;
                                break;
                            }
                            Either::Right((Ok(Request::Change), _)) => {}
                            Either::Right((msg, _)) => {
                                next = msg.ok();
                                break;
                            }
                        }
                    }
                }
                let preferences = matches!(request, Request::Preferences(_));
                let saving = match request {
                    Request::Change
                    | Request::Folders
                    | Request::Save(_)
                    | Request::Close(_)
                    | Request::Quit => Some(("save-failed", &mut save_error)),
                    Request::Preferences(key) => Some((key, &mut preference_error)),
                    _ => None,
                };
                if let Err(error) = documents.handle(&cx, request, &window).await {
                    log::error!("{error:#}");
                    let mut message = rovar_client::HttpError::user_message(&error);
                    if let Some((key, prior)) = saving {
                        message = rovar_i18n::message(key, &[("error", message)]);
                        *prior = Some(message.clone());
                    }
                    cx.set(errors, message)?;
                } else if let Some((_, prior)) = saving
                    && prior.is_some()
                    && (preferences
                        || cx.read(state, |s| s.tabs.iter().all(|t| t.error.is_none()))?)
                    && let Some(previous) = prior.take()
                    && cx.read(errors, |s| s == &previous)?
                {
                    cx.set(errors, String::new())?;
                }
            }
            Ok(())
        });
        let window = frame.window.clone();
        let routes = move |page: &Page| {
            let page = *page;
            let frame = frame.clone();
            component(move |cx| {
                let dark = cx.read(appearance).expect("appearance").dark;
                let (panels, viewport) = ui::panels::Controls::new(cx, state, home.mobile());
                let app = App {
                    panels,
                    colors: Palette::new(dark),
                    state,
                    page_count: state
                        .derived(cx, |s| s.editor().map_or(0, |e| e.pages.entries.len()))
                        .expect("page count"),
                    resize: state
                        .derived(cx, |s| s.editor().and_then(canvas::ResizeFrame::new))
                        .expect("selection handles"),
                    nodes: state
                        .derived(cx, canvas::vector::Controls::read)
                        .expect("vector controls"),
                    batch: state
                        .derived(cx, |s| s.editor().and_then(inspector::Batch::read))
                        .expect("selection properties"),
                    composition: state
                        .derived(cx, |s| {
                            s.editor()
                                .map(inspector::Composition::from)
                                .unwrap_or_default()
                        })
                        .expect("composition controls"),
                    headers,
                    show_tab_bar: cx
                        .derived(move |r| {
                            Ok(!home.mobile()
                                || (!home.is_phone() && !headers.read_items(r)?.is_empty()))
                        })
                        .expect("tab bar visibility"),
                    images,
                    home,
                    server_dialog: cx.signal(false),
                    spaces_dialog: cx.signal(false),
                    server_destination: cx.signal(crate::servers::Destination::List),
                    server_status: cx
                        .derived(move |r| {
                            r.read(server_rows.epoch)?;
                            Ok(crate::servers::Status::read(r.read(state)?))
                        })
                        .expect("document sync status"),
                    server_rows,
                    #[cfg(any(unix, windows))]
                    updates,
                    records: records::Prompts::new(cx),
                    imports: canvas::import::Importer::new(cx),
                    assets: assets::Panel::new(cx, state),
                    settings_section,
                    pages,
                    #[cfg(target_os = "android")]
                    preview: cx.signal(None),
                    error: errors,
                    open_failed,
                    player: cx.signal(None),
                    focus: match page {
                        Page::Workspace(focus) => focus,
                        Page::Settings(_) => FocusHandle::new(),
                    },
                    layers: layers::Tree::new(cx),
                    picker: canvas::LayerPicker::new(cx),
                    menu: cx.signal(None),
                    paint: inspector::PaintEditor::new(cx, state),
                    prototype: inspector::Prototype::new(cx, panels.view),
                    #[cfg(not(target_family = "wasm"))]
                    fonts: cx.signal_vec([]),
                    #[cfg(target_family = "wasm")]
                    fonts: cx.signal_vec(canvas::typography::browser_families()),
                    typing: cx.signal(false),
                    pending_action: cx.signal(None),
                };
                #[cfg(any(unix, windows))]
                if let Some(endpoint) = endpoint
                    && matches!(page, Page::Workspace(_))
                {
                    endpoint.bind(cx, app);
                }
                let widgets = solor_widgets::WidgetThemeRuntime::new(cx, app.colors);
                let document_view = || {
                    div()
                        .w_full()
                        .h_full()
                        .overflow_x_auto()
                        .track_scroll(&viewport)
                        .items_stretch()
                        .when(matches!(page, Page::Settings(_)), |view| theme.track(view))
                        .child(app.page(match page {
                            Page::Workspace(_) => workspace_page(app, frame.clone()),
                            Page::Settings(section) => settings_page(app, frame.clone(), section),
                        }))
                        .child(app.open_error_dialog())
                };
                #[cfg(target_family = "wasm")]
                let view =
                    if crate::WEB_SERVER && cx.read(state).expect("workspace").source.is_none() {
                        crate::servers::login_page(app, cx, &frame.window)
                    } else {
                        document_view()
                    };
                #[cfg(not(target_family = "wasm"))]
                let view = document_view();
                #[cfg(any(target_os = "linux", target_os = "macos", windows))]
                let view = native_menu.bind(
                    app,
                    cx,
                    &frame.window,
                    view,
                    matches!(page, Page::Settings(_)),
                );
                #[cfg(any(unix, windows))]
                let view = view.child(updates.dialog(app));
                let view = {
                    let config = &cx.read(state).expect("workspace").library.config.borrow();
                    let font = settings::font(config);
                    view.when(font != rovar_core::text::SYSTEM_FONT, |v| {
                        v.font_family(canvas::typography::font_family(font))
                    })
                };
                #[cfg(target_os = "android")]
                let view = android::safe_area(app, cx, &frame.window, theme, view);
                solor_widgets::provide_widget_theme(widgets, view)
            })
        };
        // Remount all page-local controls on a browser account boundary.
        #[cfg(target_family = "wasm")]
        let appearance = cx
            .derived(move |r| Ok((*r.read(appearance)?, r.read(state)?.source.is_some())))
            .expect("browser workspace");
        let content = div()
            .w_full()
            .h_full()
            .inert(state.map(|s| s.quitting))
            .child_match(appearance, move |_| {
                Some(pages.host(routes.clone()).w_full().h_full())
            });
        theme.host(transition, window, state, content)
    })
}

#[solor::lazy_page(settings)]
fn settings_page(app: App, frame: chrome::Frame, section: settings::Section) -> impl Render {
    component(move |cx| settings::view(app, cx, &frame, section))
}

#[cfg(any(target_os = "android", target_family = "wasm"))]
#[solor::lazy_page(phone_settings)]
fn phone_settings_page(app: App, wide: bool) -> impl Render {
    component(move |cx| settings::phone(app, cx, wide, None))
}

#[solor::lazy_page(workspace)]
fn workspace_page(app: App, frame: chrome::Frame) -> impl Render {
    component(move |cx| shell(app, cx, &frame))
}

/// Commands that remain available when a popup owns keyboard focus.
pub(crate) enum WorkspaceShortcut {
    New,
    CycleTab { reverse: bool },
    Open,
    Save,
    Export,
    Settings,
    Close { window: bool },
}

impl WorkspaceShortcut {
    pub fn from_key(event: &KeyEvent) -> Option<Self> {
        if !event.modifiers.secondary() {
            return None;
        }
        let shift = event.modifiers.shift;
        Some(match *Shortcut::from(event.key.clone()).key() {
            Key::N | Key::T => Self::New,
            Key::Tab => Self::CycleTab { reverse: shift },
            Key::O => Self::Open,
            Key::S => Self::Save,
            Key::E if shift => Self::Export,
            Key::Comma => Self::Settings,
            Key::W => Self::Close {
                window: shift && cfg!(any(target_os = "linux", target_os = "macos", windows)),
            },
            _ => return None,
        })
    }

    fn run(self, app: App, cx: &mut Context<'_>) -> Result<()> {
        match self {
            Self::New => app.new_tab(cx),
            Self::CycleTab { reverse } => app.after_input(cx, move |cx| {
                cx.set(app.menu, None)?;
                cx.update_in_place(app.state, |s| s.cycle_tab(reverse))
            }),
            Self::Open => app.choose_file(cx),
            Self::Save => app.save(cx),
            Self::Export => app.export(cx),
            Self::Settings => app.settings(cx, settings::Section::General),
            Self::Close { window } => app.close_current(cx, window),
        }
    }
}

fn shell(app: App, cx: &mut Context<'_>, frame: &chrome::Frame) -> solor::Div {
    #[derive(Clone, PartialEq)]
    enum View {
        Home,
        #[cfg(any(target_os = "android", target_family = "wasm"))]
        Reader(uuid::Uuid),
        Loading(PathBuf),
        Deleted,
        Editor,
        Comparison,
    }
    let state = app.state;
    let view = state
        .derived(cx, move |s| match s.tab() {
            None => View::Home,
            Some(_) if s.comparison.is_some() => View::Comparison,
            Some(tab) if tab.editor().is_none() => View::Loading(tab.file.path.clone()),
            Some(tab) if tab.deleted => View::Deleted,
            #[cfg(any(target_os = "android", target_family = "wasm"))]
            Some(tab) if app.home.is_phone() => View::Reader(tab.token),
            Some(_) => View::Editor,
        })
        .expect("workspace view");
    let motion = solor::SnapshotTransition::new(cx);
    let escape_motion = motion.clone();
    let root = div();
    #[cfg(target_os = "linux")]
    let root = root.on_hover(move |inside, cx| {
        if !inside {
            cx.read(state)?.window.pointer_left();
        }
        Ok(())
    });
    let root = root
        .w_full()
        .h_full()
        .items_stretch()
        .min_h(px(0.))
        .bg(app.colors.workspace)
        .text_color(app.colors.text)
        .text_size(px(12.))
        .track_focus(app.focus)
        .focusable()
        .auto_focus()
        .on_focus(move |cx| {
            if let Some(action) = cx.update_in_place(app.pending_action, Option::take)? {
                action(cx)?;
            }
            Ok(())
        })
        .on_focus_within(move |within, cx| {
            if !within {
                app.cancel_sidebar_drag(cx)?;
                cx.update_in_place(state, |s| s.gesture.release_modifiers())?;
            }
            Ok(())
        })
        .on_key_down(move |event, cx| {
            #[cfg(any(target_os = "linux", target_os = "macos", windows))]
            if event.key == Key::Escape && cx.read(state)?.window.cancel_drag() {
                cx.prevent_default();
                return Ok(());
            }
            #[cfg(any(unix, windows))]
            if *cx.read(app.updates.open)? {
                return Ok(());
            }
            if cx.read(app.home.launch)?.is_some() {
                if event.key == Key::Escape {
                    cx.set(app.home.launch, None)?;
                }
                cx.prevent_default();
                return Ok(());
            }
            if cx.read(app.player)?.is_some() {
                if event.key == Key::Escape {
                    crate::present::escape(app, cx, &escape_motion)?;
                }
                cx.prevent_default();
                return Ok(());
            }
            if cx.read(state)?.comparison.is_some() {
                if !cx.is_default_prevented() {
                    comparison::key(app, event, cx)?;
                }
                return Ok(());
            }
            if cx.is_default_prevented()
                || *cx.read(app.open_failed)?
                || *cx.read(app.server_dialog)?
                || *cx.read(app.spaces_dialog)?
                || app.records.active(cx)?
                || *cx.read(app.home.prompts.open)?
                || app.assets.prompt_active(cx)?
                || *cx.read(app.imports.open)?
            {
                return Ok(());
            }
            if *cx.read(app.picker.open)? {
                if !event.modifiers.secondary() {
                    cx.prevent_default();
                    return Ok(());
                }
                app.picker.finish(cx)?;
            }
            if event.key == Key::Escape && app.cancel_sidebar_drag(cx)? {
                cx.prevent_default();
                return Ok(());
            }
            let menu_open = cx.read(app.menu)?.is_some();
            if menu_open && event.key == Key::Escape {
                app.paint.cancel(app, cx)?;
                app.paint.dismiss(app, cx)?;
                cx.prevent_default();
                return Ok(());
            }
            let command = WorkspaceShortcut::from_key(event);
            if menu_open && command.is_none() {
                return Ok(());
            }
            if cx.read(state)?.tab().is_none()
                && (event.key == Key::Escape
                    || (event.key == Key::Backspace && !*cx.read(app.typing)?))
                && app.home.back(app, cx)?
            {
                cx.prevent_default();
                return Ok(());
            }
            if app.home.is_phone() {
                match command {
                    Some(WorkspaceShortcut::Open) => app.choose_file(cx)?,
                    Some(WorkspaceShortcut::Settings) => {
                        app.settings(cx, settings::Section::General)?
                    }
                    Some(WorkspaceShortcut::Close { window: false }) => {
                        app.close_current(cx, false)?
                    }
                    _ if event.key == Key::Escape => app.close_current(cx, false)?,
                    _ => return Ok(()),
                }
                cx.prevent_default();
                return Ok(());
            }
            if cx.read(state)?.gesture.crop.is_some() {
                if !*cx.read(app.typing)? {
                    if matches!(event.key, Key::Escape | Key::Enter) {
                        canvas::crop::finish(app, cx, event.key == Key::Enter)?;
                    }
                    cx.prevent_default();
                }
                return Ok(());
            }
            canvas::modifiers(app, event, cx)?;
            if let Some(command) = command {
                app.cancel_sidebar_drag(cx)?;
                command.run(app, cx)?;
                cx.prevent_default();
                return Ok(());
            }
            if event.modifiers.secondary() && !event.modifiers.alt && !*cx.read(app.typing)? {
                let key = Shortcut::from(event.key.clone());
                if matches!(*key.key(), Key::Z | Key::Y) {
                    app.history(cx, event.modifiers.shift || *key.key() == Key::Y)?;
                    cx.prevent_default();
                    return Ok(());
                }
            }
            if cx.read(state)?.tab().is_some_and(|t| t.deleted) {
                return comparison::review_key(app, event, cx);
            }
            canvas::key(app, event, cx)
        })
        .on_key_up(move |event, cx| {
            canvas::modifiers(app, event, cx)?;
            if event.key == Key::Space && cx.read(state)?.gesture.space {
                cx.update_in_place(state, |studio| studio.gesture.space = false)?;
            }
            Ok(())
        })
        .child_match(app.show_tab_bar, {
            let frame = frame.clone();
            move |&visible| {
                if !visible {
                    return None;
                }
                let frame = frame.clone();
                Some(component(move |cx| {
                    frame.bar(
                        app.colors,
                        chrome::titlebar(app, cx).inert(
                            cx.derived(move |r| {
                                #[cfg(target_os = "android")]
                                if r.read(app.preview)?.is_some() {
                                    return Ok(true);
                                }
                                Ok(r.read(app.player)?.is_some()
                                    || r.read(state)?.comparison.is_some())
                            })
                            .expect("titlebar activity"),
                        ),
                    )
                }))
            }
        })
        .child(sync::status(app, cx))
        .child(ui::error_banner(app));
    let render = move |view: &View| {
        Some(match view {
            #[cfg(target_os = "android")]
            View::Home => return None,
            #[cfg(not(target_os = "android"))]
            View::Home => component(move |cx| home::view(app, cx)).into_element(),
            #[cfg(any(target_os = "android", target_family = "wasm"))]
            View::Reader(_) => component(move |cx| home::phone::view(app, cx)).into_element(),
            View::Loading(_) => component(move |cx| app.load_tab(cx)).into_element(),
            View::Comparison => app.page(comparison_page(app)).into_element(),
            View::Deleted => component(move |cx| sync::deleted_view(app, cx)).into_element(),
            View::Editor => app.page(editor_page(app)).into_element(),
        })
    };
    #[cfg(not(target_os = "android"))]
    let content = root.child_match(view, render);
    #[cfg(target_os = "android")]
    let content = android::documents(app, cx, div().child_match(view, render));
    #[cfg(target_os = "android")]
    let player_motion = motion.clone();
    let content = content
        .child(app.imports.status(app))
        .child(app.records.rename_dialog(app))
        .child(app.home.prompts.dialog(app))
        .child(app.imports.dialog(app))
        .child(app.records.delete_dialog(app))
        .child(assets::dialog(app))
        .child(app.assets.styles.dialog(app))
        .child(crate::servers::dialog(app))
        .child(crate::servers::spaces::dialog(app))
        .child_match(app.home.launch, move |launch| {
            let job = launch.clone()?;
            Some(component(move |cx| job.load(app, cx)))
        })
        .child_when(app.player.map(Option::is_some), move || {
            let layer = div().absolute().inset(px(0.));
            #[cfg(not(target_os = "android"))]
            let layer = layer.top(
                app.show_tab_bar
                    .map(|visible| px(if *visible { chrome::HEIGHT } else { 0. })),
            );
            #[cfg(target_os = "android")]
            let layer = layer.display(
                app.preview
                    .map(|p| ui::show(!matches!(p, Some(Preview::Editor)))),
            );
            layer
                .items_stretch()
                .bg(app.colors.workspace)
                .on_pointer_down(|_, _| Ok(()))
                .child(app.page(presentation_page(app, motion.clone())))
        });
    #[cfg(target_os = "android")]
    let content = root.child(android::bind(
        app,
        cx,
        &frame.window,
        player_motion,
        content,
    ));
    content.child(ui::overlay(app))
}

#[solor::lazy_page(presentation)]
fn presentation_page(app: App, motion: solor::SnapshotTransition) -> impl Render {
    component(move |cx| crate::present::view(app, cx, motion))
}

#[solor::lazy_page(comparison)]
fn comparison_page(app: App) -> impl Render {
    component(move |cx| comparison::view(app, cx))
}

#[solor::lazy_page(editor)]
fn editor_page(app: App) -> impl Render {
    component(move |cx| {
        #[cfg(not(target_os = "android"))]
        let visible = app
            .player
            .derived(cx, Option::is_none)
            .expect("editor visibility");
        #[cfg(target_os = "android")]
        let visible = cx
            .derived(move |r| {
                Ok(r.read(app.player)?.is_none()
                    || matches!(r.read(app.preview)?, Some(Preview::Editor)))
            })
            .expect("editor visibility");
        let surface = canvas::view(app, cx);
        #[cfg(target_os = "android")]
        let surface = android::editor_surface(app, cx, surface);
        div()
            .visible_when(visible)
            .flex_1()
            .min_h(px(0.))
            .overflow_hidden()
            .child(surface)
            .child(layers::sidebar(app, cx))
            .child(inspector::sidebar(app, cx))
            .child(
                canvas::vector::toolbar(app, cx).display(app.nodes.map(|p| ui::show(p.is_some()))),
            )
            .child_match(
                app.state.map(|s| s.gesture.crop.is_some()),
                move |&cropping| {
                    Some(component(move |cx| {
                        if cropping {
                            canvas::crop::overlay(app, cx)
                        } else {
                            canvas::toolbar(app, cx)
                        }
                    }))
                },
            )
            .child(assets::drag_preview(app, cx))
    })
}
