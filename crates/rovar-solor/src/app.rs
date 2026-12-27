pub mod records;

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use anyhow::{Context as _, Result};
use async_channel::Sender;
use rovar_core::{paint::ColorStyle, session::Recent};
use rovar_i18n::t;
use solor::{
    AsyncContext, Context, Render, Signal, SignalVec, Styled, component, div,
    keyboard::{FocusHandle, Key, Shortcut},
    px,
};
use solor_platform::{ColorScheme, FilePickerOptions, WindowHandle, pick_files};
use solor_widgets::TabItem;

use crate::{
    assets, canvas, chrome,
    document::{Canvas, Tab},
    home, inspector, layers, settings,
    storage::{self, Library},
    ui::{self, Palette},
};

pub struct Studio {
    pub library: Library,
    pub catalog: assets::Catalog,
    pub tabs: Vec<Tab>,
    pub active: Option<usize>,
    next: usize,
    quit_after_export: bool,
    tx: Sender<Request>,
    shaper: solor::TextShaper,
    pub gesture: canvas::Gesture,
    pub grid_guides: bool,
    pub playback: crate::media::Playback,
    pub clipboard: Option<canvas::Clipboard>,
    pub scrub: Option<inspector::Scrub>,
}

#[derive(Clone, Copy)]
pub struct App {
    pub state: Signal<Studio>,
    pub page_count: Signal<usize>,
    pub composition: Signal<inspector::Composition>,
    pub resize: Signal<Option<canvas::ResizeFrame>>,
    pub nodes: Signal<Option<canvas::vector::Controls>>,
    pub headers: SignalVec<TabItem>,
    pub fonts: SignalVec<String>,
    pub images: Signal<crate::media::Images>,
    pub player: Signal<Option<crate::present::Player>>,
    pub focus: FocusHandle,
    pub layers: layers::Tree,
    pub picker: canvas::LayerPicker,
    pub menu: Signal<Option<ui::Menu>>,
    pub paint: inspector::PaintEditor,
    pub prototype: inspector::Prototype,
    pub error: Signal<String>,
    pub typing: Signal<bool>,
    pub colors: Palette,
    pub home: home::Files,
    pub server_dialog: Signal<bool>,
    #[cfg(any(unix, windows))]
    pub updates: settings::Updates,
    pub records: records::Prompts,
    pub svg: canvas::svg::Prompt,
    pub assets: assets::Panel,
    pages: solor::NavigationStack<Page>,
}

#[derive(Clone, Copy)]
enum Page {
    Workspace,
    Settings(settings::Section),
}

enum Request {
    Open(PathBuf),
    Change,
    Save,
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
    Preferences,
    Assets(assets::Task),
    LibraryColor {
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
        .dirty(self.dirty())
    }
}

impl Studio {
    pub fn tab(&self) -> Option<&Tab> {
        self.tabs.get(self.active?)
    }

    pub fn editor(&self) -> Option<&Canvas> {
        self.tab()?.editor()
    }

    pub fn editing_page(&self) -> Option<(PathBuf, String)> {
        let tab = self.tab()?;
        Some((tab.file.path.clone(), tab.editor()?.pages.active.clone()))
    }

    pub fn editor_mut(&mut self) -> Option<&mut Canvas> {
        self.tabs.get_mut(self.active?)?.editor_mut()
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
        if self.quit_after_export && !self.tabs.iter().any(|tab| tab.exporting) {
            self.quit_after_export = false;
            self.request(Request::Quit);
        }
    }

    fn request(&self, request: Request) {
        let _ = self.tx.try_send(request);
    }

    pub fn set_preference(&mut self, key: &str, value: &str) {
        self.library.config[key] = value.into();
        self.request(Request::Preferences);
    }

    pub fn reflow(&mut self, preview: bool) {
        if let Some(tab) = self.active.and_then(|i| self.tabs.get_mut(i))
            && let Err(error) = tab.reflow(&self.shaper, preview)
        {
            log::error!("Could not resolve document layout: {error:#}");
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
        self.request(Request::Change);
    }

    pub fn save_library_color(&mut self, id: String, style: Option<ColorStyle>) {
        if let Some(colors) = &mut self.library.colors {
            let previous = if let Some(color) = &style {
                colors.insert(id.clone(), color.clone())
            } else {
                colors.remove(&id)
            };
            self.request(Request::LibraryColor {
                id,
                style,
                previous,
            });
        }
    }

    pub fn update_assets(&mut self, task: assets::Task) {
        if !self.catalog.busy {
            self.catalog.busy = true;
            self.catalog.error.clear();
            self.request(Request::Assets(task));
        }
    }

    pub(crate) fn cancel_gesture(&mut self) {
        self.finish_scrub(false);
        self.gesture.crop = None;
        self.gesture.inline = None;
        if let Some(editor) = self
            .active
            .and_then(|i| self.tabs.get_mut(i))
            .and_then(Tab::editor_mut)
        {
            if self.gesture.drag.is_some() {
                self.gesture.cancel(editor);
            }
            if let Some(id) = self.gesture.text.take() {
                editor.seal_text_edits();
                if let Some(t) = editor.texts.iter_mut().find(|t| t.id == id) {
                    t.editor.editing = false;
                }
            }
        }
        self.reflow(false);
    }

    pub fn activate(&mut self, index: Option<usize>) {
        if self.active == index {
            return;
        }
        self.cancel_gesture();
        let size = self.gesture.size.get();
        self.gesture = canvas::Gesture::default();
        self.gesture.size.set(size);
        self.playback.clear();
        self.active = index;
        self.reflow(false);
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
        if self.library.session.removed_recent.contains(&file.path) {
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

    fn push(&mut self, tab: Tab) -> TabItem {
        let header = tab.header();
        self.next += 1;
        self.library.session.remember(tab.file.clone());
        self.tabs.push(tab);
        self.activate(Some(self.tabs.len() - 1));
        header
    }

    pub fn reorder(&mut self, from: usize, to: usize) {
        let active = self.tab().map(|t| t.file.path.clone());
        let tab = self.tabs.remove(from);
        self.tabs.insert(to, tab);
        self.active = self
            .tabs
            .iter()
            .position(|tab| Some(&tab.file.path) == active.as_ref());
        self.changed();
    }

    fn remove(&mut self, index: usize) {
        if self.active == Some(index) {
            self.activate(None);
        }
        self.tabs
            .remove(index)
            .sync_recent(&mut self.library.session);
        if let Some(current) = &mut self.active
            && *current > index
        {
            *current -= 1;
        }
    }

    fn session(&mut self) -> Result<(PathBuf, Vec<u8>)> {
        let session = &mut self.library.session;
        for tab in &mut self.tabs {
            tab.sync_recent(session);
        }
        session.set_window_paths(
            0,
            self.tabs.iter().map(|tab| tab.file.path.clone()).collect(),
        );
        Ok((
            self.library.directory.join("session.json"),
            serde_json::to_vec(session)?,
        ))
    }
}

impl App {
    pub fn edit(self, cx: &mut Context<'_>, f: impl FnOnce(&mut Canvas)) -> Result<()> {
        cx.update_in_place(self.state, |studio| {
            if let Some(editor) = studio.editor_mut() {
                f(editor);
                studio.changed();
            }
        })
    }

    pub fn new_tab(self, cx: &mut Context<'_>) -> Result<()> {
        cx.set(self.menu, None)?;
        cx.focus(self.focus)?;
        let header = cx.update_in_place(self.state, |studio| {
            let tab = Tab::new(&studio.library.directory, studio.next);
            studio.changed();
            studio.push(tab)
        })?;
        self.headers.push(header, cx)?;
        Ok(())
    }

    pub fn open_recent(self, file: Recent, cx: &mut Context<'_>) -> Result<()> {
        cx.focus(self.focus)?;
        if let Some(header) = cx.update_in_place(self.state, |s| s.open_recent(file))? {
            self.headers.push(header, cx)?;
            cx.read(self.state)?.request(Request::Change);
        }
        Ok(())
    }

    fn load_tab(self, cx: &mut Context<'_>) -> solor::Div {
        let studio = cx.read(self.state).expect("workspace");
        let file = studio.tab().expect("loading tab").file.clone();
        let directory = studio.library.directory.clone();
        let path = file.path.clone();
        cx.spawn(move |cx| async move {
            let result = Tab::open(file, &directory).await;
            let error = cx.update_in_place(self.state, |studio| {
                let tab = studio.tabs.get_mut(studio.active?)?;
                if tab.file.path != path {
                    return None;
                }
                match result {
                    Ok(mut loaded) => {
                        loaded.file.title = std::mem::take(&mut tab.file.title);
                        if loaded.file.preview != tab.file.preview {
                            loaded.sync_recent(&mut studio.library.session);
                        }
                        *tab = loaded;
                        studio.reflow(false);
                        None
                    }
                    Err(error) => {
                        studio.activate(None);
                        Some(error)
                    }
                }
            })?;
            if let Some(error) = error {
                log::error!("Could not open document: {error:#}");
                cx.set(self.error, format!("{error:#}"))?;
            }
            Ok(())
        });
        ui::loading(self.colors, cx)
    }

    pub fn choose_file(self, cx: &mut Context<'_>) -> Result<()> {
        let tx = cx.read(self.state)?.tx.clone();
        cx.set(self.menu, None)?;
        cx.spawn(move |cx| async move {
            let options = FilePickerOptions::default()
                .title(t("open-document"))
                .filter("Rovar", ["rovar"]);
            match pick_files(options).await {
                Ok(files) => {
                    for file in files {
                        let path = file.path().context("A local .rovar file is required")?;
                        tx.send(Request::Open(path.into())).await?;
                    }
                }
                Err(error) => cx.set(self.error, format!("{error:#}"))?,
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

    pub fn preference(self, cx: &mut Context<'_>, name: &str, value: &str) -> Result<()> {
        cx.set(self.menu, None)?;
        cx.update_in_place(self.state, |s| s.set_preference(name, value))?;
        self.pages.replace(*self.pages.current(cx)?, cx)
    }

    pub fn save(self, cx: &mut Context<'_>) -> Result<()> {
        cx.set(self.menu, None)?;
        if cx.read(self.state)?.editor().is_some() {
            cx.read(self.state)?.request(Request::Save);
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
        cx.set(self.menu, None)?;
        cx.focus(self.focus)?;
        cx.set(self.server_dialog, true)
    }

    pub fn settings(self, cx: &mut Context<'_>) -> Result<()> {
        cx.set(self.menu, None)?;
        cx.update_in_place(self.state, |studio| {
            studio.cancel_gesture();
            studio.playback.clear();
        })?;
        self.pages
            .push(Page::Settings(settings::Section::General), cx)
    }

    pub fn settings_section(self, cx: &mut Context<'_>, section: settings::Section) -> Result<()> {
        self.pages.replace(Page::Settings(section), cx)
    }

    pub fn back(self, cx: &mut Context<'_>) -> Result<()> {
        self.pages.pop(cx)?;
        self.pages.replace(Page::Workspace, cx)
    }

    pub fn history(self, cx: &mut Context<'_>, redo: bool) -> Result<()> {
        if cx.read(self.state)?.gesture.drag.is_some() {
            return Ok(());
        }
        if cx.read(self.state)?.gesture.pen.is_some() {
            return cx.update_in_place(self.state, |studio| {
                if let Some(pen) = studio.gesture.pen.as_mut() {
                    pen.replay(redo);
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

struct Documents {
    shaper: solor::TextShaper,
    home: home::Files,
    state: Signal<Studio>,
    headers: SignalVec<TabItem>,
    images: Signal<crate::media::Images>,
}

impl Documents {
    async fn open(&self, cx: &AsyncContext, path: PathBuf) -> Result<()> {
        let (directory, recent) = cx.read(self.state, |studio| {
            let recent = studio
                .library
                .session
                .recent
                .iter()
                .find(|file| file.path == path);
            (studio.library.directory.clone(), recent.cloned())
        })?;
        let header = if let Some(file) = recent {
            cx.update_in_place(self.state, |studio| studio.open_recent(file))?
        } else {
            let tab = Tab::import(path, &directory).await?;
            Some(cx.update_in_place(self.state, |studio| studio.push(tab))?)
        };
        cx.extend(self.headers, header)
    }

    fn update_dirty(&self, cx: &AsyncContext) -> Result<()> {
        let count = cx.items(self.headers, |items| items.len())?;
        for i in 0..count {
            let item = cx.items(self.headers, |items| items[i])?;
            let dirty = cx.read(self.state, |s| s.tabs[i].dirty())?;
            if cx.read(item, |header| header.dirty)? != dirty {
                cx.update_in_place(item, |header| header.dirty = dirty)?;
            }
        }
        Ok(())
    }

    async fn save(&self, cx: &AsyncContext, closing: Option<&Path>) -> Result<()> {
        let pending = cx.read(self.state, |studio| {
            studio
                .tabs
                .iter()
                .enumerate()
                .filter(|(i, tab)| {
                    tab.dirty()
                        && tab
                            .editor()
                            .is_some_and(|e| !e.history.borrow().is_previewing())
                        && (studio.active != Some(*i) || studio.gesture.drag.is_none())
                })
                .map(|(_, tab)| tab.snapshot(&self.shaper))
                .collect::<Result<Vec<_>>>()
        })??;
        let directory = cx.read(self.state, |s| s.library.directory.clone())?;
        for save in pending {
            let saved = save.write(&directory).await?;
            let changed = cx.update_in_place(self.state, |studio| {
                let home = studio.active.is_none();
                if let Some(tab) = studio.tab_at_mut(&saved.path) {
                    tab.saved(saved);
                    return home.then(|| tab.file.clone());
                }
                None
            })?;
            if let Some(file) = changed {
                self.home.refresh_saved(cx, file)?;
            }
        }
        if let Some(path) = closing {
            self.remove_tab(cx, path, false)?;
        }
        self.update_dirty(cx)?;
        self.persist_session(cx).await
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

    async fn persist_session(&self, cx: &AsyncContext) -> Result<()> {
        let (path, bytes) = cx.update_in_place(self.state, Studio::session)??;
        storage::replace(path, &bytes).await
    }

    async fn handle(
        &self,
        cx: &AsyncContext,
        request: Request,
        window: &WindowHandle,
    ) -> Result<()> {
        match request {
            Request::Recent { path, visible } => self.set_recent(cx, &path, visible).await,
            Request::Delete(path) => self.delete(cx, &path).await,
            Request::Open(path) => {
                self.open(cx, path).await?;
                self.save(cx, None).await
            }
            Request::Close(path) => {
                if cx.update_in_place(self.state, |s| {
                    if let Some(tab) = s.tab_at_mut(&path)
                        && tab.exporting
                    {
                        tab.close_after_export = true;
                        return true;
                    }
                    if s.tab().is_some_and(|t| t.file.path == path) {
                        s.cancel_gesture();
                    }
                    false
                })? {
                    return Ok(());
                }
                self.save(cx, Some(&path)).await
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
                if cx.update_in_place(self.state, |studio| {
                    studio.cancel_gesture();
                    studio.quit_after_export = studio.tabs.iter().any(|tab| tab.exporting);
                    studio.quit_after_export
                })? {
                    return Ok(());
                }
                self.save(cx, None).await?;
                if cx.read(self.state, |studio| studio.tabs.iter().any(Tab::dirty))? {
                    cx.read(self.state, |studio| studio.request(Request::Quit))?;
                } else {
                    window.close();
                }
                Ok(())
            }
            Request::Preferences => {
                let (path, config) = cx.read(self.state, |studio| {
                    (
                        studio.library.settings.clone(),
                        studio.library.config.clone(),
                    )
                })?;
                Library::save_config(path, config).await
            }
            Request::Assets(task) => task.execute(self.state, cx).await,
            Request::LibraryColor {
                id,
                style,
                previous,
            } => {
                let directory = cx.read(self.state, |s| s.library.directory.clone())?;
                if let Err(error) = Library::save_color(&directory, &id, style.as_ref()).await {
                    cx.update_in_place(self.state, |s| {
                        if let Some(colors) = &mut s.library.colors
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
                Ok(())
            }
            Request::Change | Request::Save => self.save(cx, None).await,
        }
    }
}

pub fn workspace(frame: chrome::Frame, library: Library) -> impl Render {
    component(move |cx| {
        let window = frame.window.clone();
        let (tx, rx) = async_channel::unbounded();
        let tabs: Vec<_> = library
            .session
            .open_files()
            .cloned()
            .map(Tab::restored)
            .collect();
        let headers = cx.signal_vec(tabs.iter().map(Tab::header));
        let errors = cx.signal(String::new());
        let playback = crate::media::Playback::new(cx, window.clone(), errors);
        let state = cx.signal(Studio {
            library,
            playback,
            catalog: Default::default(),
            shaper: cx.text_shaper(),
            next: tabs.len() + 1,
            quit_after_export: false,
            tabs,
            active: None,
            tx: tx.clone(),
            scrub: None,
            clipboard: None,
            gesture: Default::default(),
            grid_guides: true,
        });
        let images = crate::media::Images::attach(cx);
        let home = home::Files::new(cx);
        let documents = Documents {
            home,
            shaper: cx.text_shaper(),
            state,
            headers,
            images,
        };
        let pages = cx.navigation_stack(Page::Workspace);
        #[cfg(any(unix, windows))]
        let updates = settings::Updates::start(cx, state);
        window.set_close_guard(move || tx.try_send(Request::Quit).is_err());
        cx.spawn(move |cx| async move {
            for path in std::env::args_os().skip(1) {
                if let Err(error) = documents
                    .handle(&cx, Request::Open(path.into()), &window)
                    .await
                {
                    log::error!("{error:#}");
                    cx.set(errors, format!("{error:#}"))?;
                }
            }
            let mut next = None;
            let mut save_error: Option<String> = None;
            loop {
                let request = match next.take() {
                    Some(request) => request,
                    None => match rx.recv().await {
                        Ok(request) => request,
                        Err(_) => break,
                    },
                };
                if matches!(request, Request::Change) {
                    documents.update_dirty(&cx)?;
                    solor_io::sleep(Duration::from_millis(250)).await?;
                    while let Ok(msg) = rx.try_recv() {
                        if !matches!(msg, Request::Change) {
                            next = Some(msg);
                            break;
                        }
                    }
                }
                let saving = matches!(
                    request,
                    Request::Change | Request::Save | Request::Close(_) | Request::Quit
                );
                if let Err(error) = documents.handle(&cx, request, &window).await {
                    log::error!("{error:#}");
                    let mut message = format!("{error:#}");
                    if saving {
                        message = rovar_i18n::message("save-failed", &[("error", message)]);
                        save_error = Some(message.clone());
                    }
                    cx.set(errors, message)?;
                } else if saving
                    && let Some(previous) = save_error.take()
                    && cx.read(errors, |s| s == &previous)?
                {
                    cx.set(errors, String::new())?;
                }
            }
            Ok(())
        });
        pages
            .host(move |page| {
                let page = *page;
                let frame = frame.clone();
                component(move |cx| {
                    let dark =
                        match cx.read(state).expect("workspace").library.config["theme"].as_str() {
                            Some("dark") => true,
                            Some("light") => false,
                            _ => frame.window.color_scheme() != Some(ColorScheme::Light),
                        };
                    let app = App {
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
                        composition: state
                            .derived(cx, |s| {
                                s.editor()
                                    .map(inspector::Composition::from)
                                    .unwrap_or_default()
                            })
                            .expect("composition controls"),
                        headers,
                        images,
                        home,
                        server_dialog: cx.signal(false),
                        #[cfg(any(unix, windows))]
                        updates,
                        records: records::Prompts::new(cx),
                        svg: canvas::svg::Prompt::new(cx),
                        assets: assets::Panel::new(cx, state),
                        pages,
                        error: errors,
                        player: cx.signal(None),
                        focus: FocusHandle::new(),
                        layers: layers::Tree::new(cx),
                        picker: canvas::LayerPicker::new(cx),
                        menu: cx.signal(None),
                        paint: inspector::PaintEditor::new(cx, state),
                        prototype: inspector::Prototype::new(cx),
                        fonts: cx.signal_vec([]),
                        typing: cx.signal(false),
                    };
                    let theme = solor_widgets::WidgetThemeRuntime::new(cx, app.colors);
                    let view = match page {
                        Page::Workspace => shell(app, cx, &frame),
                        Page::Settings(section) => settings::view(app, cx, &frame, section),
                    };
                    #[cfg(any(unix, windows))]
                    let view = view.child(updates.dialog(app));
                    let font = settings::font(cx.read(state).expect("workspace"));
                    let view = view.when(font != rovar_core::text::SYSTEM_FONT, |v| {
                        v.font_family(solor::FontFamily::from(font.to_owned()))
                    });
                    solor_widgets::provide_widget_theme(theme, view)
                })
            })
            .w_full()
            .h_full()
    })
}

fn shell(app: App, cx: &mut Context<'_>, frame: &chrome::Frame) -> solor::Div {
    #[derive(Clone, PartialEq)]
    enum View {
        Home,
        Loading(PathBuf),
        Editor,
    }
    let state = app.state;
    let view = state
        .derived(cx, |s| match s.tab() {
            None => View::Home,
            Some(tab) if tab.editor().is_none() => View::Loading(tab.file.path.clone()),
            Some(_) => View::Editor,
        })
        .expect("workspace view");
    let motion = solor::SnapshotTransition::new(cx);
    let escape_motion = motion.clone();
    div()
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
        .on_key_down(move |event, cx| {
            #[cfg(any(unix, windows))]
            if *cx.read(app.updates.open)? {
                return Ok(());
            }
            if cx.read(app.player)?.is_some() {
                if event.key == Key::Escape {
                    crate::present::escape(app, cx, &escape_motion)?;
                }
                cx.prevent_default();
                return Ok(());
            }
            if cx.is_default_prevented()
                || *cx.read(app.server_dialog)?
                || app.records.active(cx)?
                || app.assets.prompt_active(cx)?
                || *cx.read(app.svg.open)?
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
            if app.layers.cancel_sort(event, cx)? {
                cx.prevent_default();
                return Ok(());
            }
            if event.key == Key::Escape && cx.read(app.menu)?.is_some() {
                app.paint.cancel(app, cx)?;
                app.paint.dismiss(app, cx)?;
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
            let modifiers = event.modifiers;
            if modifiers.secondary() {
                match *Shortcut::from(event.key.clone()).key() {
                    Key::N | Key::T => app.new_tab(cx)?,
                    Key::Tab => {
                        cx.set(app.menu, None)?;
                        cx.focus(app.focus)?;
                        cx.update_in_place(state, |s| s.cycle_tab(modifiers.shift))?;
                    }
                    Key::O => app.choose_file(cx)?,
                    Key::S => app.save(cx)?,
                    Key::E if modifiers.shift => app.export(cx)?,
                    Key::Comma => app.settings(cx)?,
                    Key::W => {
                        if let Some(path) = cx.read(state)?.tab().map(|tab| tab.file.path.clone()) {
                            app.close(cx, &path)?;
                        } else if cfg!(target_os = "macos") {
                            cx.read(state)?.request(Request::Quit);
                        }
                    }
                    Key::Z if !*cx.read(app.typing)? => app.history(cx, modifiers.shift)?,
                    Key::Y if !*cx.read(app.typing)? => app.history(cx, true)?,
                    _ => return canvas::key(app, event, cx),
                }
                cx.prevent_default();
                return Ok(());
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
        .child(frame.bar(
            app.colors,
            chrome::titlebar(app, cx).inert(app.player.map(Option::is_some)),
        ))
        .child_match(view, move |view| {
            let view = view.clone();
            Some(component(move |cx| {
                match view {
                    View::Home => return home::view(app, cx),
                    View::Loading(_) => return app.load_tab(cx),
                    View::Editor => {}
                }
                div()
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_hidden()
                    .child(canvas::view(app))
                    .child(layers::sidebar(app, cx))
                    .child(inspector::sidebar(app, cx))
                    .child(
                        canvas::vector::toolbar(app, cx)
                            .display(app.nodes.map(|p| ui::show(p.is_some()))),
                    )
                    .child_match(state.map(|s| s.gesture.crop.is_some()), move |&cropping| {
                        Some(component(move |cx| {
                            if cropping {
                                canvas::crop::overlay(app, cx)
                            } else {
                                canvas::toolbar(app, cx)
                            }
                        }))
                    })
                    .child(assets::drag_preview(app))
            }))
        })
        .child(ui::overlay(app))
        .child(app.records.rename_dialog(app))
        .child(canvas::svg::dialog(app))
        .child(app.records.delete_dialog(app))
        .child(assets::dialog(app))
        .child(app.assets.styles.dialog(app))
        .child(crate::servers::dialog(app))
        .child_when(app.player.map(Option::is_some), move || {
            let motion = motion.clone();
            component(move |cx| crate::present::view(app, cx, motion))
        })
}
