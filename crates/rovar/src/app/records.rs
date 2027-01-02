use super::{App, Documents, Request, Studio};
use crate::{
    home::FileAction,
    storage,
    ui::{self, dialog, icon, icons, row},
};
use anyhow::{Result, ensure};
use rovar_i18n::t;
use solor::{
    AsyncContext, Context, Div, IntoElement, Signal, Styled, component, div, px, text,
    text::TextInputState,
};
use std::path::{Path, PathBuf};

impl Studio {
    fn document_busy(&self, path: &Path) -> bool {
        !self.library.servers.accessible(path)
            || self.window.other_owner(path).is_some()
            || self.tabs.iter().enumerate().any(|(i, tab)| {
                tab.file.path == path
                    && (tab.exporting || (Some(i) == self.active && tab.editor().is_none()))
            })
    }

    fn document_title(&self, path: &Path) -> Option<String> {
        if !self.library.servers.accessible(path) {
            return None;
        }
        self.library
            .session
            .borrow()
            .recent
            .iter()
            .find(|file| file.path == path)
            .map(|f| f.title.clone())
    }
}

impl Documents {
    pub(super) fn renamed(&self, cx: &AsyncContext, path: &Path) -> Result<()> {
        let change = cx.update_in_place(self.state, |s| {
            let i = s.tabs.iter().position(|t| t.file.path == path)?;
            let title = s.document_title(path)?;
            s.tabs[i].file.title.clone_from(&title);
            Some((i, title))
        })?;
        if let Some((i, title)) = change {
            let item = cx.items(self.headers, |items| items[i])?;
            cx.update_in_place(item, |header| header.title = title.into())?;
        }
        self.home.refresh_catalog(self.state, cx)
    }

    pub(super) async fn set_recent(
        &self,
        cx: &AsyncContext,
        path: &Path,
        visible: bool,
    ) -> Result<()> {
        let Some(directory) = cx.read(self.state, |studio| {
            (studio.document_title(path).is_some()
                && studio
                    .library
                    .session
                    .borrow()
                    .removed_recent
                    .contains(path)
                    == visible)
                .then(|| studio.library.directory.clone())
        })?
        else {
            return Ok(());
        };
        storage::set_recent(&directory, path, visible).await?;
        cx.update_in_place(self.state, |studio| {
            let removed = &mut studio.library.session.borrow_mut().removed_recent;
            if visible {
                removed.remove(path);
            } else {
                removed.insert(path.into());
            }
        })?;
        self.window.refresh_others();
        self.home.refresh_catalog(self.state, cx)
    }

    pub(super) async fn delete(&self, cx: &AsyncContext, path: &Path) -> Result<()> {
        let Some((directory, hidden, busy)) = cx.read(self.state, |studio| {
            let library = &studio.library;
            studio.document_title(path)?;
            (path.parent() == Some(library.directory.join("documents").as_path())).then(|| {
                (
                    library.directory.clone(),
                    library.session.borrow().removed_recent.contains(path),
                    studio.document_busy(path),
                )
            })
        })?
        else {
            return Ok(());
        };
        ensure!(!busy, "{}", t("document-busy"));
        storage::delete_file(path).await?;
        cx.read(self.state, |s| s.library.servers.changed(path, None, true))?;
        self.remove_tab(cx, path, true)?;
        cx.update_in_place(self.state, |studio| {
            let mut session = studio.library.session.borrow_mut();
            session.recent.retain(|f| f.path != path);
            session.removed_recent.remove(path);
            session.folders.forget(path);
            studio.library.frame_index.borrow_mut().invalidate(path);
        })?;
        self.home.refresh_catalog(self.state, cx)?;
        self.window.refresh_others();
        self.persist_session(cx, false).await?;
        if hidden {
            storage::set_recent(&directory, path, true).await?;
        }
        Ok(())
    }
}

#[derive(Clone, PartialEq)]
enum Target {
    Document(PathBuf),
    Page(String),
}

#[derive(Clone, PartialEq)]
pub(crate) enum Rename {
    Document(PathBuf),
    Layer(usize),
    Page(String),
}

#[derive(Clone, Copy)]
pub struct Prompts {
    target: Signal<Target>,
    naming: Signal<Rename>,
    name: Signal<TextInputState>,
    pub(super) rename: Signal<bool>,
    pub(super) delete: Signal<bool>,
}

impl Prompts {
    pub(super) fn new(cx: &mut Context<'_>) -> Self {
        Self {
            target: cx.signal(Target::Document(PathBuf::new())),
            naming: cx.signal(Rename::Document(PathBuf::new())),
            name: cx.signal(TextInputState::new("")),
            rename: cx.signal(false),
            delete: cx.signal(false),
        }
    }

    pub(super) fn active(self, cx: &Context<'_>) -> Result<bool> {
        Ok(*cx.read(self.rename)? || *cx.read(self.delete)?)
    }

    pub fn begin_rename(self, app: App, path: &Path, cx: &mut Context<'_>) -> Result<()> {
        self.rename_item(app, Rename::Document(path.into()), cx)
    }

    pub(crate) fn rename_item(self, app: App, target: Rename, cx: &mut Context<'_>) -> Result<()> {
        let studio = cx.read(app.state)?;
        let title = match &target {
            Rename::Document(path) => studio.document_title(path),
            Rename::Layer(id) => studio.editor().map(|e| crate::layers::label(e, *id)),
            Rename::Page(id) => studio
                .editor()
                .and_then(|e| Some(e.pages.entries[e.pages.index(id)?].page.name.clone())),
        };
        let Some(title) = title else {
            return Ok(());
        };
        let mut draft = TextInputState::new(title.as_str());
        draft.select_all();
        cx.update_in_place(self.name, |name| *name = draft)?;
        cx.update_in_place(app.state, Studio::cancel_gesture)?;
        cx.set(self.naming, target)?;
        cx.set(self.rename, true)
    }

    fn finish_rename(self, app: App, cx: &mut Context<'_>) -> Result<()> {
        let title = cx.read(self.name)?.text().trim().to_owned();
        cx.set(self.rename, false)?;
        cx.focus(app.focus)?;
        if title.is_empty() {
            return Ok(());
        }
        let path = match cx.read(self.naming)?.clone() {
            Rename::Document(path) => path,
            Rename::Layer(id) => {
                return crate::layers::edit(app, cx, |e, _| {
                    Ok(crate::layers::label(e, id) != title && e.rename_layer(id, &title))
                });
            }
            Rename::Page(id) => {
                return crate::layers::edit(app, cx, |e, _| Ok(e.rename_page(&id, &title)));
            }
        };
        if cx.read(app.state)?.document_title(&path).as_ref() == Some(&title) {
            return Ok(());
        }
        let tab = cx.update_in_place(app.state, |studio| {
            let mut session = studio.library.session.borrow_mut();
            let file = session.recent.iter_mut().find(|f| f.path == path)?;
            file.title.clone_from(&title);
            studio
                .library
                .servers
                .changed(&path, Some(title.clone()), false);
            studio.window.broadcast(|| Request::Renamed(path.clone()));
            studio.request(Request::Save(path.clone()));
            let index = studio.tabs.iter().position(|tab| tab.file.path == path)?;
            studio.tabs[index].file.title.clone_from(&title);
            Some(index)
        })?;
        if let Some(index) = tab {
            let item = app.headers.item(index, cx)?;
            cx.update_in_place(item, |tab| tab.title = title.into())?;
        }
        if cx.read(app.state)?.active.is_none() {
            app.home.refresh_current(app, cx)?;
        }
        Ok(())
    }

    pub fn delete_page(self, app: App, id: String, cx: &mut Context<'_>) -> Result<()> {
        cx.update_in_place(app.state, Studio::cancel_gesture)?;
        cx.set(self.target, Target::Page(id))?;
        cx.set(self.delete, true)
    }

    fn confirm_delete(self, app: App, cx: &mut Context<'_>) -> Result<()> {
        let target = cx.read(self.target)?.clone();
        cx.set(self.delete, false)?;
        cx.focus(app.focus)?;
        match target {
            Target::Document(path) => cx.read(app.state)?.request(Request::Delete(path)),
            Target::Page(id) => crate::layers::delete_page(app, cx, &id)?,
        }
        Ok(())
    }

    fn rename_input(self, app: App) -> solor_widgets::TextInput {
        ui::text_input(app, self.name)
            .auto_focus(true)
            .on_submit(move |_, cx| self.finish_rename(app, cx))
    }

    pub(super) fn rename_dialog(self, app: App) -> solor::AnyElement {
        #[cfg(any(target_os = "android", target_family = "wasm"))]
        if app.home.is_phone() {
            use crate::home::phone;
            return phone::form_sheet(app, self.rename)
                .content(move |cx| {
                    phone::name_form(
                        app,
                        t("rename").to_owned(),
                        self.rename_input(app),
                        actions(app, self.rename, false, cx),
                    )
                })
                .into_element();
        }
        dialog(app, self.rename, 340.)
            .title(t("rename"))
            .auto_focus_surface(false)
            .body(move || {
                component(move |cx| {
                    ui::input_frame(app, cx)
                        .h(px(if app.home.mobile() { 44. } else { 36. }))
                        .px(px(10.))
                        .bg(app.colors.workspace)
                        .child(div().min_w(px(0.)).flex_1().child(self.rename_input(app)))
                })
            })
            .footer(move || component(move |cx| actions(app, self.rename, false, cx)))
            .into_element()
    }

    pub(super) fn delete_dialog(self, app: App) -> solor::AnyElement {
        let c = app.colors;
        let body = move || {
            component(move |cx| {
                let target = cx.read(self.target).expect("deletion target");
                let studio = cx.read(app.state).expect("workspace");
                let (title, hint, name) = match target {
                    Target::Document(path) => (
                        "delete-document-title",
                        if !studio.library.servers.is_local(path) {
                            "delete-server-document-hint"
                        } else if app.home.is_phone() {
                            "phone-delete-hint"
                        } else {
                            "delete-document-hint"
                        },
                        studio.document_title(path),
                    ),
                    Target::Page(id) => (
                        "page-delete",
                        "page-delete-hint",
                        studio.editor().and_then(|e| {
                            Some(e.pages.entries[e.pages.index(id)?].page.name.clone())
                        }),
                    ),
                };
                let name = name.unwrap_or_default();
                let phone = app.home.is_phone();
                div()
                    .items_stretch()
                    .gap(px(if phone { 10. } else { 16. }))
                    .child(
                        row()
                            .gap(px(10.))
                            .child(icon(icons::TRASH_2, 18.).text_color(c.danger))
                            .child(
                                text(t(title))
                                    .text_size(px(if phone { 17. } else { 15. }))
                                    .when(phone, |t| t.font_weight(600)),
                            ),
                    )
                    .child(
                        text(name)
                            .text_size(px(if phone { 15. } else { 13. }))
                            .truncate(),
                    )
                    .child(
                        text(t(hint))
                            .text_size(px(if phone { 14. } else { 12. }))
                            .line_height(px(if phone { 20. } else { 18. }))
                            .text_color(c.muted),
                    )
            })
        };
        #[cfg(any(target_os = "android", target_family = "wasm"))]
        if app.home.is_phone() {
            return crate::home::phone::sheet(app, self.delete)
                .content(move |_| body())
                .footer(move |cx| actions(app, self.delete, true, cx))
                .into_element();
        }
        dialog(app, self.delete, 360.)
            .body(body)
            .footer(move || component(move |cx| actions(app, self.delete, true, cx)))
            .into_element()
    }
}

fn actions(app: App, open: Signal<bool>, delete: bool, cx: &mut Context<'_>) -> Div {
    let label = if !delete {
        "rename"
    } else if matches!(cx.read(app.records.target), Ok(Target::Page(_))) {
        "page-delete"
    } else {
        "delete-document"
    };
    ui::dialog_actions(app, cx, open, label, delete, move |cx| {
        if delete {
            app.records.confirm_delete(app, cx)
        } else {
            app.records.finish_rename(app, cx)
        }
    })
}

#[derive(Clone, Copy)]
pub enum Source {
    Tab,
    #[cfg(any(target_os = "android", target_family = "wasm"))]
    Reader,
    Recent,
    All,
}

pub fn menu(app: App, target: Div, path: PathBuf, source: Source) -> impl solor::IntoElement {
    let items = file_actions(app, path, source)
        .into_iter()
        .map(FileAction::menu_item)
        .collect();
    ui::ContextKind::Document.wrap(app, target, items)
}

pub(crate) fn file_actions(app: App, path: PathBuf, source: Source) -> Vec<FileAction> {
    let rename_path = path.clone();
    let mut items = vec![FileAction::new("rename", icons::PENCIL, move |cx| {
        app.records.begin_rename(app, &rename_path, cx)
    })];
    if !matches!(source, Source::Tab) {
        let moving = path.clone();
        items.push(FileAction::new(
            "folder-move-to",
            icons::FOLDER_OPEN,
            move |cx| app.home.prompts.move_file(app, cx, moving.clone()),
        ));
    }
    match source {
        Source::Tab => {}
        #[cfg(any(target_os = "android", target_family = "wasm"))]
        Source::Reader => {}
        Source::Recent => items.push(FileAction::new("remove-recent", icons::X, move |cx| {
            cx.read(app.state)?.request(Request::Recent {
                path: path.clone(),
                visible: false,
            });
            Ok(())
        })),
        Source::All => {
            let busy_path = path.clone();
            items.push(
                FileAction::new("delete-document", icons::TRASH_2, move |cx| {
                    cx.set(app.records.target, Target::Document(path.clone()))?;
                    cx.set(app.records.delete, true)
                })
                .destructive(true)
                .disabled(
                    app.state
                        .map(move |studio| studio.document_busy(&busy_path)),
                ),
            );
        }
    }
    items
}
