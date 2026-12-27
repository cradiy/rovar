use super::{App, Documents, Request, Studio};
use crate::{
    storage,
    ui::{self, alpha, center, icon, row},
};
use anyhow::{Result, ensure};
use rovar_i18n::t;
use solor::{
    AsyncContext, Context, Div, Edges, Signal, Styled, component, div, px, text,
    text::TextInputState,
};
use solor_widgets::{ContextMenu, Dialog, MenuItem};
use std::path::{Path, PathBuf};

impl Studio {
    fn document_busy(&self, path: &Path) -> bool {
        self.tabs.iter().enumerate().any(|(i, tab)| {
            tab.file.path == path
                && (tab.exporting || (Some(i) == self.active && tab.editor().is_none()))
        })
    }

    fn document_title(&self, path: &Path) -> Option<&str> {
        self.library
            .session
            .recent
            .iter()
            .find(|file| file.path == path)
            .map(|f| f.title.as_str())
    }
}

impl Documents {
    pub(super) async fn set_recent(
        &self,
        cx: &AsyncContext,
        path: &Path,
        visible: bool,
    ) -> Result<()> {
        let Some(directory) = cx.read(self.state, |studio| {
            (studio.document_title(path).is_some()
                && studio.library.session.removed_recent.contains(path) == visible)
                .then(|| studio.library.directory.clone())
        })?
        else {
            return Ok(());
        };
        storage::set_recent(&directory, path, visible).await?;
        cx.update_in_place(self.state, |studio| {
            let removed = &mut studio.library.session.removed_recent;
            if visible {
                removed.remove(path);
            } else {
                removed.insert(path.into());
            }
        })?;
        self.home.refresh_catalog(self.state, cx)
    }

    pub(super) async fn delete(&self, cx: &AsyncContext, path: &Path) -> Result<()> {
        let Some((directory, hidden, busy)) = cx.read(self.state, |studio| {
            let library = &studio.library;
            studio.document_title(path)?;
            (path.parent() == Some(library.directory.join("documents").as_path())).then(|| {
                (
                    library.directory.clone(),
                    library.session.removed_recent.contains(path),
                    studio.document_busy(path),
                )
            })
        })?
        else {
            return Ok(());
        };
        ensure!(!busy, "{}", t("document-busy"));
        storage::delete_file(path).await?;
        self.remove_tab(cx, path, true)?;
        cx.update_in_place(self.state, |studio| {
            let session = &mut studio.library.session;
            session.recent.retain(|f| f.path != path);
            session.removed_recent.remove(path);
        })?;
        self.home.refresh_catalog(self.state, cx)?;
        self.persist_session(cx).await?;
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

#[derive(Clone, Copy)]
pub struct Prompts {
    target: Signal<Target>,
    name: Signal<TextInputState>,
    rename: Signal<bool>,
    delete: Signal<bool>,
}

impl Prompts {
    pub(super) fn new(cx: &mut Context<'_>) -> Self {
        Self {
            target: cx.signal(Target::Document(PathBuf::new())),
            name: cx.signal(TextInputState::new("")),
            rename: cx.signal(false),
            delete: cx.signal(false),
        }
    }

    pub(super) fn active(self, cx: &Context<'_>) -> Result<bool> {
        Ok(*cx.read(self.rename)? || *cx.read(self.delete)?)
    }

    pub fn begin_rename(self, app: App, path: &Path, cx: &mut Context<'_>) -> Result<()> {
        let Some(title) = cx.read(app.state)?.document_title(path) else {
            return Ok(());
        };
        let mut draft = TextInputState::new(title);
        draft.select_all();
        cx.update_in_place(self.name, |name| *name = draft)?;
        cx.update_in_place(app.state, Studio::cancel_gesture)?;
        cx.set(self.target, Target::Document(path.into()))?;
        cx.set(self.rename, true)
    }

    fn finish_rename(self, app: App, cx: &mut Context<'_>) -> Result<()> {
        let Target::Document(path) = cx.read(self.target)?.clone() else {
            return Ok(());
        };
        let title = cx.read(self.name)?.text().trim().to_owned();
        cx.set(self.rename, false)?;
        cx.focus(app.focus)?;
        if title.is_empty() || cx.read(app.state)?.document_title(&path) == Some(&title) {
            return Ok(());
        }
        let tab = cx.update_in_place(app.state, |studio| {
            let file = studio
                .library
                .session
                .recent
                .iter_mut()
                .find(|f| f.path == path)?;
            file.title.clone_from(&title);
            studio.request(Request::Save);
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

    pub(super) fn rename_dialog(self, app: App) -> Dialog {
        dialog(app, self.rename, 340.)
            .title(t("rename"))
            .auto_focus_surface(false)
            .body(move || {
                component(move |cx| {
                    ui::input_frame(app, cx)
                        .h(px(36.))
                        .px(px(10.))
                        .bg(app.colors.workspace)
                        .child(
                            ui::text_input(app, self.name)
                                .auto_focus(true)
                                .on_submit(move |_, cx| self.finish_rename(app, cx)),
                        )
                })
            })
            .footer(move || component(move |cx| actions(app, self.rename, false, cx)))
    }

    pub(super) fn delete_dialog(self, app: App) -> Dialog {
        let c = app.colors;
        dialog(app, self.delete, 360.)
            .body(move || {
                component(move |cx| {
                    let target = cx.read(self.target).expect("deletion target");
                    let studio = cx.read(app.state).expect("workspace");
                    let (title, hint, name) = match target {
                        Target::Document(path) => (
                            "delete-document-title",
                            "delete-document-hint",
                            studio.document_title(path),
                        ),
                        Target::Page(id) => (
                            "page-delete",
                            "page-delete-hint",
                            studio.editor().and_then(|e| {
                                Some(e.pages.entries[e.pages.index(id)?].page.name.as_str())
                            }),
                        ),
                    };
                    let name = name.unwrap_or_default().to_owned();
                    div()
                        .items_stretch()
                        .gap(px(16.))
                        .child(
                            row()
                                .gap(px(10.))
                                .child(icon("trash-2", 18.).text_color(c.danger))
                                .child(text(t(title)).text_size(px(15.))),
                        )
                        .child(text(name).text_size(px(13.)).truncate())
                        .child(
                            text(t(hint))
                                .text_size(px(12.))
                                .line_height(px(18.))
                                .text_color(c.muted),
                        )
                })
            })
            .footer(move || component(move |cx| actions(app, self.delete, true, cx)))
    }
}

fn dialog(app: App, open: Signal<bool>, width: f32) -> Dialog {
    let c = app.colors;
    Dialog::new(open)
        .width(px(width))
        .show_close_button(false)
        .close_on_backdrop(true)
        .confirm_on_enter(false)
        .style_with(move |style| {
            style.backdrop_bg = c.overlay.into();
            style.surface_bg = c.panel.into();
            style.surface_radius = px(14.);
            style.surface_padding = Edges::all(px(20.));
            style.surface_border_width = px(1.);
            style.surface_border_color = alpha(c.text, 32);
            style.surface_gap = px(16.);
            style.title_size = px(15.);
            style.title_color = c.text;
            style.title_weight = 400;
            style.body_color = c.text;
            style.body_padding = Edges::all(px(0.));
            style.focus_ring = Default::default();
        })
        .on_close(move |cx| cx.focus(app.focus))
}

fn actions(app: App, open: Signal<bool>, delete: bool, cx: &mut Context<'_>) -> Div {
    let c = app.colors;
    let cancel_hover = cx.signal(false);
    let action = |label| {
        center()
            .h(px(32.))
            .px(px(14.))
            .rounded(px(7.))
            .cursor_pointer()
            .text_size(px(12.))
            .child(text(t(label)))
    };
    row()
        .justify_end()
        .gap(px(8.))
        .child(
            action("cancel")
                .text_color(c.text)
                .bg(cancel_hover.map(move |hover| if *hover { c.hover } else { c.input }))
                .on_hover(move |hover, cx| cx.set(cancel_hover, hover))
                .on_click(move |cx| {
                    cx.set(open, false)?;
                    cx.focus(app.focus)
                }),
        )
        .child(
            action(if !delete {
                "rename"
            } else if matches!(cx.read(app.records.target), Ok(Target::Page(_))) {
                "page-delete"
            } else {
                "delete-document"
            })
            .bg(if delete { c.danger_surface } else { c.accent })
            .text_color(if delete { c.text } else { c.on_accent })
            .on_click(move |cx| {
                if delete {
                    app.records.confirm_delete(app, cx)
                } else {
                    app.records.finish_rename(app, cx)
                }
            }),
        )
}

#[derive(Clone, Copy)]
pub enum Source {
    Tab,
    Recent,
    All,
}

pub fn menu(app: App, target: Div, path: PathBuf, source: Source) -> ContextMenu {
    let rename_path = path.clone();
    let mut items = vec![
        MenuItem::action(t("rename"), move |cx| {
            app.records.begin_rename(app, &rename_path, cx)
        })
        .icon("pencil"),
    ];
    match source {
        Source::Tab => {}
        Source::Recent => items.push(
            MenuItem::action(t("remove-recent"), move |cx| {
                cx.read(app.state)?.request(Request::Recent {
                    path: path.clone(),
                    visible: false,
                });
                Ok(())
            })
            .icon("x"),
        ),
        Source::All => {
            let busy_path = path.clone();
            items.push(
                MenuItem::action(t("delete-document"), move |cx| {
                    cx.set(app.records.target, Target::Document(path.clone()))?;
                    cx.set(app.records.delete, true)
                })
                .icon("trash-2")
                .destructive(true)
                .disabled(
                    app.state
                        .map(move |studio| studio.document_busy(&busy_path)),
                ),
            );
        }
    }
    ui::context_menu(app, target, items)
}
