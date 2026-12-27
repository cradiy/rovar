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
use solor_platform::{ColorScheme, FilePickerOptions, WindowHandle, pick_file};
use solor_widgets::TabItem;

use crate::{
    canvas, chrome,
    document::{self, Canvas, Tab},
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
    pub scrub: Option<inspector::Scrub>,
}

#[derive(Clone, Copy)]
pub struct App {
    pub state: Signal<Studio>,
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
    Export {
        source: PathBuf,
        destination: PathBuf,
    },
    Quit,
    Preferences,
    LibraryColor(String, rovar_core::paint::ColorStyle),
}

impl Studio {
    pub fn tab(&self) -> Option<&Tab> {
        self.tabs.get(self.active?)
    }

    pub fn editor(&self) -> Option<&Canvas> {
        self.tab().map(|tab| &tab.editor)
    }

    pub fn editor_mut(&mut self) -> Option<&mut Canvas> {
        self.tabs.get_mut(self.active?).map(|tab| &mut tab.editor)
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

    fn cancel_gesture(&mut self) {
        self.finish_scrub(false);
        if let Some(tab) = self.active.and_then(|i| self.tabs.get_mut(i)) {
            let editor = &mut tab.editor;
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
        self.cancel_gesture();
        let size = self.gesture.size.get();
        self.gesture = canvas::Gesture::default();
        self.gesture.size.set(size);
        self.active = index;
    }

    fn push(&mut self, tab: Tab) -> TabItem {
        let header = TabItem::new(
            tab.file.path.to_string_lossy().into_owned(),
            tab.file.title.clone(),
        )
        .dirty(tab.dirty());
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
        let mut tab = self.tabs.remove(index);
        tab.file.views = tab.editor.page_views();
        if let Some(recent) = self
            .library
            .session
            .recent
            .iter_mut()
            .find(|entry| entry.path == tab.file.path)
        {
            *recent = tab.file;
        }
        self.active = self.active.and_then(|current| {
            if current > index {
                Some(current - 1)
            } else if current == index {
                self.tabs.len().checked_sub(1).map(|last| current.min(last))
            } else {
                Some(current)
            }
        });
    }

    fn session(&mut self) -> Result<(PathBuf, Vec<u8>)> {
        let session = &mut self.library.session;
        for tab in &mut self.tabs {
            tab.file.views = tab.editor.page_views();
            if let Some(file) = session
                .recent
                .iter_mut()
                .find(|file| file.path == tab.file.path)
            {
                *file = tab.file.clone();
            }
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
        let header = cx.update_in_place(self.state, |studio| {
            let tab = Tab::new(&studio.library.directory, studio.next);
            studio.changed();
            studio.push(tab)
        })?;
        self.headers.push(header, cx)?;
        Ok(())
    }

    pub fn open(self, path: PathBuf, cx: &mut Context<'_>) -> Result<()> {
        cx.read(self.state)?.request(Request::Open(path));
        Ok(())
    }

    pub fn choose_file(self, cx: &mut Context<'_>) -> Result<()> {
        let tx = cx.read(self.state)?.tx.clone();
        cx.set(self.menu, None)?;
        cx.spawn(move |cx| async move {
            let options = FilePickerOptions::default()
                .title(t("open-document"))
                .filter("Rovar", ["rovar"]);
            match pick_file(options).await {
                Ok(Some(file)) => {
                    let path = file.path().context("A local .rovar file is required")?;
                    tx.send(Request::Open(path.into())).await?;
                }
                Err(error) => cx.set(self.error, format!("{error:#}"))?,
                _ => {}
            }
            Ok(())
        })
        .detach();
        Ok(())
    }

    pub fn close(self, cx: &mut Context<'_>, path: &Path) -> Result<()> {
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
        if cx.read(self.state)?.tab().is_some() {
            cx.read(self.state)?.request(Request::Save);
        }
        Ok(())
    }

    pub fn export(self, cx: &mut Context<'_>) -> Result<()> {
        cx.set(self.menu, None)?;
        let Some((source, title, tx)) = cx.update_in_place(self.state, |studio| {
            let tab = studio.tabs.get_mut(studio.active?)?;
            if tab.exporting {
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
    async fn load(&self, cx: &AsyncContext, path: PathBuf) -> Result<()> {
        let known = cx.read(self.state, |studio| {
            studio.tabs.iter().position(|tab| tab.file.path == path)
        })?;
        if known.is_some() {
            return cx.update_in_place(self.state, |studio| studio.activate(known));
        }
        let (directory, recent) = cx.read(self.state, |studio| {
            let recent = studio
                .library
                .session
                .recent
                .iter()
                .find(|file| file.path == path);
            (studio.library.directory.clone(), recent.cloned())
        })?;
        // Imported documents receive their own ID and cover on their first save.
        let cache = recent.as_ref().map(|_| directory.as_path());
        let (loaded, preview) = document::load(path.clone(), cache).await?;
        let header = cx.update_in_place(self.state, |studio| -> Result<TabItem> {
            let import = recent.is_none().then_some(directory.as_path());
            let mut file = recent.unwrap_or_else(|| Recent {
                title: path
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
                path,
                created: 0,
                modified: 0,
                views: Default::default(),
                preview: None,
            });
            file.preview = preview;
            Ok(studio.push(Tab::from_loaded(file, loaded, import)?))
        })??;
        cx.extend(self.headers, [header])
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
                        && !tab.editor.history.borrow().is_previewing()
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
        let mut removed = None;
        let (path, bytes) = cx.update_in_place(self.state, |studio| {
            if let Some(path) = closing
                && let Some(index) = studio.tabs.iter().position(|t| t.file.path == path)
            {
                if studio.tabs[index].dirty() {
                    studio.request(Request::Close(path.into()));
                } else {
                    studio.remove(index);
                    removed = Some(index);
                }
            }
            studio.session()
        })??;
        if let Some(i) = removed {
            cx.splice(self.headers, i..i + 1, [])?;
            cx.update_in_place(self.images, crate::media::Images::prune)?;
        }
        self.update_dirty(cx)?;
        storage::replace(path, &bytes).await
    }

    async fn handle(
        &self,
        cx: &AsyncContext,
        request: Request,
        window: &WindowHandle,
    ) -> Result<()> {
        match request {
            Request::Open(path) => {
                self.load(cx, path).await?;
                self.save(cx, None).await
            }
            Request::Close(path) => {
                cx.update_in_place(self.state, |s| {
                    if s.tab().is_some_and(|t| t.file.path == path) {
                        s.activate(s.active);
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
        let restore = library.session.open.clone();
        let system_dark = window.color_scheme() != Some(ColorScheme::Light);
        let state = cx.signal(Studio {
            library,
            tabs: Vec::new(),
            active: None,
            next: 1,
            tx: tx.clone(),
            scrub: None,
            gesture: Default::default(),
        });
        let headers = cx.signal_vec([]);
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
            for path in restore {
                if let Err(error) = documents.load(&cx, path).await {
                    log::error!("{error:#}");
                    cx.set(errors, format!("{error:#}"))?;
                }
            }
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
                        headers,
                        images,
                        home,
                        server_dialog: cx.signal(false),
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
    let state = app.state;
    let editing = state
        .derived(cx, |s| s.tab().is_some())
        .expect("active editor");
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
            if cx.is_default_prevented() || *cx.read(app.server_dialog)? {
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
                        if let Some(tab) = cx.read(state)?.tab() {
                            cx.read(state)?
                                .request(Request::Close(tab.file.path.clone()));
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
        .child_match(editing, move |&editing| {
            Some(component(move |cx| {
                if !editing {
                    return home::view(app, cx);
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
        .child(crate::servers::dialog(app))
        .child_when(app.player.map(Option::is_some), move || {
            component(move |cx| crate::present::view(app, cx))
        })
}
