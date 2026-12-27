pub mod records;

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use anyhow::{Context as _, Result};
use async_channel::Sender;
use rovar_core::session::Recent;
use rovar_i18n::t;
use solor::{
    AsyncContext, Context, Render, Signal, SignalVec, Styled, component, div,
    keyboard::{FocusHandle, Key, Shortcut},
    px,
};
use solor_platform::{ColorScheme, FilePickerOptions, WindowHandle, pick_files};
use solor_widgets::TabItem;

use crate::{
    canvas, chrome,
    document::{Canvas, Tab},
    home, inspector, layers,
    storage::{self, Library},
    ui::{self, Palette},
};

pub struct Studio {
    pub library: Library,
    pub tabs: Vec<Tab>,
    pub active: Option<usize>,
    next: usize,
    tx: Sender<Request>,
    pub gesture: canvas::Gesture,
    pub clipboard: Option<canvas::Clipboard>,
    pub scrub: Option<inspector::Scrub>,
}

#[derive(Clone, Copy)]
pub struct App {
    pub state: Signal<Studio>,
    pub page_count: Signal<usize>,
    pub composition: Signal<inspector::Composition>,
    pub resize: Signal<Option<canvas::ResizeFrame>>,
    pub headers: SignalVec<TabItem>,
    pub fonts: SignalVec<String>,
    pub images: Signal<crate::media::Images>,
    pub player: Signal<Option<crate::present::Player>>,
    pub focus: FocusHandle,
    pub rename: FocusHandle,
    pub menu: Signal<Option<ui::Menu>>,
    pub paint: inspector::PaintEditor,
    pub error: Signal<String>,
    pub typing: Signal<bool>,
    pub colors: Palette,
    pub home: home::Files,
    pub server_dialog: Signal<bool>,
    pub records: records::Prompts,
    pages: solor::NavigationStack<Page>,
}

#[derive(Clone, Copy)]
enum Page {
    Workspace,
    Settings,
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
    LibraryColor(String, rovar_core::paint::ColorStyle),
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

    fn tab_at_mut(&mut self, path: &Path) -> Option<&mut Tab> {
        self.tabs.iter_mut().find(|tab| tab.file.path == path)
    }

    fn request(&self, request: Request) {
        let _ = self.tx.try_send(request);
    }

    pub fn changed(&self) {
        self.request(Request::Change);
    }

    pub fn save_library_color(&mut self, id: String, style: rovar_core::paint::ColorStyle) {
        if let Some(colors) = &mut self.library.colors {
            colors.insert(id.clone(), style.clone());
            self.request(Request::LibraryColor(id, style));
        }
    }

    pub(crate) fn cancel_gesture(&mut self) {
        self.finish_scrub(false);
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
    }

    pub fn activate(&mut self, index: Option<usize>) {
        if self.active == index {
            return;
        }
        self.cancel_gesture();
        let size = self.gesture.size.get();
        self.gesture = canvas::Gesture::default();
        self.gesture.size.set(size);
        self.active = index;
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
            cx.read(self.state)?.changed();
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
        cx.update_in_place(self.state, |studio| {
            studio.library.config[name] = value.into();
            studio.request(Request::Preferences);
        })?;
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
                    cx.update_in_place(self.state, |studio| {
                        if let Some(tab) = studio.tab_at_mut(&source) {
                            tab.exporting = false;
                        }
                    })?;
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
        self.pages.push(Page::Settings, cx)
    }

    pub fn back(self, cx: &mut Context<'_>) -> Result<()> {
        self.pages.pop(cx)?;
        self.pages.replace(Page::Workspace, cx)
    }

    pub fn history(self, cx: &mut Context<'_>, redo: bool) -> Result<()> {
        if cx.read(self.state)?.scrub.is_some() {
            self.paint.cancel(self, cx)?;
            return self.paint.sync(self, cx);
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
                cx.update_in_place(self.state, |s| {
                    if s.tab().is_some_and(|t| t.file.path == path) {
                        s.cancel_gesture();
                    }
                })?;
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
                cx.update_in_place(self.state, |studio| {
                    if let Some(tab) = studio.tab_at_mut(&source) {
                        tab.exporting = false;
                    }
                })?;
                result
            }
            Request::Quit => {
                cx.update_in_place(self.state, Studio::cancel_gesture)?;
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
            Request::LibraryColor(id, style) => {
                let directory = cx.read(self.state, |s| s.library.directory.clone())?;
                match Library::save_color(&directory, id.clone(), style).await {
                    Ok(updated) => cx.update_in_place(self.state, |s| {
                        if let Some(colors) = &mut s.library.colors {
                            colors.extend(updated);
                        }
                    }),
                    Err(error) => {
                        cx.update_in_place(self.state, |s| {
                            if let Some(colors) = &mut s.library.colors {
                                colors.remove(&id);
                            }
                        })?;
                        Err(error)
                    }
                }
            }
            Request::Change | Request::Save => self.save(cx, None).await,
        }
    }
}

pub fn workspace(window: WindowHandle, library: Library) -> impl Render {
    component(move |cx| {
        let (tx, rx) = async_channel::unbounded();
        let tabs: Vec<_> = library
            .session
            .open_files()
            .cloned()
            .map(Tab::restored)
            .collect();
        let headers = cx.signal_vec(tabs.iter().map(Tab::header));
        let system_dark = window.color_scheme() != Some(ColorScheme::Light);
        let state = cx.signal(Studio {
            library,
            next: tabs.len() + 1,
            tabs,
            active: None,
            tx: tx.clone(),
            scrub: None,
            clipboard: None,
            gesture: Default::default(),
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
        let errors = cx.signal(String::new());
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
                if let Err(error) = documents.handle(&cx, request, &window).await {
                    log::error!("{error:#}");
                    cx.set(errors, format!("{error:#}"))?;
                }
            }
            Ok(())
        });
        pages
            .host(move |page| {
                let page = *page;
                component(move |cx| {
                    let dark =
                        match cx.read(state).expect("workspace").library.config["theme"].as_str() {
                            Some("dark") => true,
                            Some("light") => false,
                            _ => system_dark,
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
                        records: records::Prompts::new(cx),
                        pages,
                        error: errors,
                        player: cx.signal(None),
                        focus: FocusHandle::new(),
                        rename: FocusHandle::new(),
                        menu: cx.signal(None),
                        paint: inspector::PaintEditor::new(cx),
                        fonts: cx.signal_vec([]),
                        typing: cx.signal(false),
                    };
                    let theme = solor_widgets::WidgetThemeRuntime::new(cx, app.colors);
                    let view = match page {
                        Page::Workspace => shell(app, cx),
                        Page::Settings => ui::settings(app, cx),
                    };
                    solor_widgets::provide_widget_theme(theme, view)
                })
            })
            .w_full()
            .h_full()
    })
}

fn shell(app: App, cx: &mut Context<'_>) -> solor::Div {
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
            if cx.read(app.player)?.is_some() {
                if event.key == Key::Escape {
                    crate::present::stop(app, cx)?;
                }
                cx.prevent_default();
                return Ok(());
            }
            if cx.is_default_prevented()
                || *cx.read(app.server_dialog)?
                || app.records.active(cx)?
            {
                return Ok(());
            }
            if event.key == Key::Escape && cx.read(app.menu)?.is_some() {
                app.paint.cancel(app, cx)?;
                app.paint.dismiss(app, cx)?;
                cx.prevent_default();
                return Ok(());
            }
            let modifiers = event.modifiers;
            if modifiers.secondary() {
                match *Shortcut::from(event.key.clone()).key() {
                    Key::N => app.new_tab(cx)?,
                    Key::O => app.choose_file(cx)?,
                    Key::S => app.save(cx)?,
                    Key::E if modifiers.shift => app.export(cx)?,
                    Key::Comma => app.settings(cx)?,
                    Key::W => {
                        if let Some(path) = cx.read(state)?.tab().map(|tab| tab.file.path.clone()) {
                            app.close(cx, &path)?;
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
            if event.key == Key::Space && cx.read(state)?.gesture.space {
                cx.update_in_place(state, |studio| studio.gesture.space = false)?;
            }
            Ok(())
        })
        .child(chrome::titlebar(app, cx).inert(app.player.map(Option::is_some)))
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
                    .child(canvas::toolbar(app, cx))
            }))
        })
        .child(ui::overlay(app))
        .child(app.records.rename_dialog(app))
        .child(app.records.delete_dialog(app))
        .child(crate::servers::dialog(app))
        .child_when(app.player.map(Option::is_some), move || {
            component(move |cx| crate::present::view(app, cx))
        })
}
