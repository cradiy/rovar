mod picker;

use super::{FileAction, Section, catalog::Target};
use crate::{
    app::App,
    ui::{self, icons, row},
};
use anyhow::Result;
use rovar_core::session::folders::FolderError;
use rovar_i18n::{message, t};
use solor::{
    Context, Div, IntoElement, Signal, Styled, component, div, px, text, text::TextInputState,
};
use std::path::PathBuf;
use uuid::Uuid;

#[derive(Clone, PartialEq)]
enum Mode {
    Create(Option<Uuid>, Option<Target>),
    Rename(Uuid),
    Remove(Uuid),
    Move(Target, Option<Uuid>),
    Choose(Uuid),
}

#[derive(Clone, Copy)]
pub(crate) struct Prompts {
    pub(crate) open: Signal<bool>,
    mode: Signal<Mode>,
    browser: Signal<picker::Browser>,
    name: Signal<TextInputState>,
    error: Signal<String>,
}

impl Prompts {
    pub(super) fn new(cx: &mut Context<'_>) -> Self {
        Self {
            open: cx.signal(false),
            mode: cx.signal(Mode::Create(None, None)),
            browser: cx.signal(picker::Browser::default()),
            name: cx.signal(TextInputState::new("")),
            error: cx.signal(String::new()),
        }
    }

    fn begin(self, app: App, cx: &mut Context<'_>, mode: Mode) -> Result<()> {
        cx.set(app.menu, None)?;
        let mut name = TextInputState::new("");
        if let Mode::Rename(id) = mode {
            let s = cx.read(app.state)?;
            let session = s.library.session.borrow();
            let Some(folder) = session.folders.get(s.source_id(), id) else {
                return Ok(());
            };
            name = TextInputState::new(folder.name.as_str());
            name.select_all();
        }
        if !*cx.read(self.open)? {
            cx.update_in_place(self.browser, |b| *b = picker::Browser::default())?;
        } else {
            if let Mode::Move(_, folder) = *cx.read(self.mode)? {
                cx.update_in_place(self.browser, |b| b.remember(folder))?;
            }
            if let Mode::Move(_, folder) = mode {
                cx.update_in_place(self.browser, |b| b.restore(folder))??;
            }
        }
        cx.update_in_place(self.name, |draft| *draft = name)?;
        cx.set(self.error, String::new())?;
        cx.set(self.mode, mode)?;
        cx.set(self.open, true)
    }

    pub(super) fn create(self, app: App, cx: &mut Context<'_>) -> Result<()> {
        self.begin(
            app,
            cx,
            Mode::Create(cx.read(app.home.section)?.folder(), None),
        )
    }

    pub(crate) fn move_file(self, app: App, cx: &mut Context<'_>, path: PathBuf) -> Result<()> {
        self.begin(app, cx, Mode::Move(Target::Project(path), None))
    }

    pub(super) fn choose(self, app: App, cx: &mut Context<'_>, id: Uuid) -> Result<()> {
        self.begin(app, cx, Mode::Choose(id))
    }

    pub(super) fn folder_actions(self, app: App, id: Uuid) -> Vec<FileAction> {
        folder_actions(id)
            .into_iter()
            .map(|(title, name, mode)| {
                let remove = matches!(mode, Mode::Remove(_));
                FileAction::new(title, name, move |cx| self.begin(app, cx, mode.clone()))
                    .destructive(remove)
            })
            .collect()
    }

    fn close(self, app: App, cx: &mut Context<'_>) -> Result<()> {
        cx.set(self.open, false)?;
        cx.focus(app.focus)
    }

    fn confirm(self, app: App, cx: &mut Context<'_>) -> Result<()> {
        let mode = cx.read(self.mode)?.clone();
        self.apply(app, cx, mode)
    }

    fn apply(self, app: App, cx: &mut Context<'_>, mode: Mode) -> Result<()> {
        let s = cx.read(app.state)?;
        let name = cx.read(self.name)?.text();
        let source = s.source_id();
        let mut session = s.library.session.borrow_mut();
        let target = match &mode {
            Mode::Move(target, _) | Mode::Create(_, Some(target)) => Some(target),
            _ => None,
        };
        let result = (|| {
            // Recheck against the current library: another window can remove an item
            // while the dialog is open.
            if let Some(target) = target {
                match target {
                    Target::Project(path) => {
                        if !s.library.in_workspace(path, source)
                            || !session.recent.iter().any(|f| f.path == *path)
                        {
                            return Err(FolderError::Missing);
                        }
                    }
                    Target::Folder(id) => {
                        session
                            .folders
                            .get(source, *id)
                            .ok_or(FolderError::Missing)?;
                        if let Mode::Create(parent, _) = &mode
                            && session
                                .folders
                                .trail(source, *parent)
                                .iter()
                                .any(|f| f.id == *id)
                        {
                            return Err(FolderError::Cycle);
                        }
                    }
                }
            }
            let folders = &mut session.folders;
            let destination = match &mode {
                Mode::Rename(id) => return folders.rename(source, *id, name),
                Mode::Remove(id) => return folders.remove_empty(source, *id),
                Mode::Create(parent, _) => Some(folders.create(source, *parent, name)?),
                Mode::Move(_, parent) => *parent,
                _ => return Err(FolderError::Missing),
            };
            match target {
                Some(Target::Project(path)) => folders.move_file(source, path, destination),
                Some(Target::Folder(id)) => folders.move_folder(source, *id, destination),
                None => Ok(()),
            }
        })();
        drop(session);
        match result {
            Ok(()) => {
                s.folders_changed();
                self.close(app, cx)?;
                if let Mode::Move(item, folder) = &mode {
                    app.home
                        .navigate_to(app, cx, Section::Files(*folder), Some(item))
                } else {
                    app.home.refresh_current(app, cx)
                }
            }
            Err(error) => {
                let message = match error {
                    FolderError::Missing => "folder-missing",
                    FolderError::Duplicate => "folder-duplicate",
                    FolderError::EmptyName => "folder-name-required",
                    FolderError::NotEmpty => "folder-not-empty",
                    FolderError::Cycle => "folder-cycle",
                };
                #[cfg(any(target_os = "android", target_family = "wasm"))]
                if app.home.is_phone() {
                    let insets = solor_widgets::resolve_window_insets(cx, None);
                    let height = *cx.read(app.panels.viewport_height)?;
                    let overlap = crate::app::insets::keyboard_overlap(cx.read(insets)?);
                    if height - overlap.get() < 180. {
                        // Reveal the error when the keyboard leaves room for only the field.
                        cx.focus(app.focus)?;
                    }
                }
                cx.set(self.error, t(message).to_owned())
            }
        }
    }

    pub(crate) fn dialog(self, app: App) -> solor::AnyElement {
        #[cfg(any(target_os = "android", target_family = "wasm"))]
        if app.home.is_phone() {
            return super::phone::form_sheet(app, self.open)
                .content(move |_| self.content(app))
                .into_element();
        }
        ui::dialog(app, self.open, 448.)
            .auto_focus_surface(false)
            .body(move || self.content(app))
            .into_element()
    }

    fn content(self, app: App) -> Div {
        div()
            .items_stretch()
            .min_w(px(0.))
            .min_h(px(0.))
            .when(app.home.is_phone(), |form| form.flex_shrink(0.))
            .gap(px(10.))
            .child_match(self.mode, move |mode| {
                let mode = mode.clone();
                Some(component(move |cx| self.body(app, cx, &mode)))
            })
            .child(
                text(self.error.map(|s| solor::SharedString::from(s.clone())))
                    .display(self.error.map(|s| ui::show(!s.is_empty())))
                    .text_size(px(13.))
                    .text_color(app.colors.danger),
            )
    }

    fn body(self, app: App, cx: &mut Context<'_>, mode: &Mode) -> Div {
        let c = app.colors;
        let studio = cx.read(app.state).expect("workspace");
        let library = studio.library.clone();
        let source = studio.source.clone();
        let source = source.as_ref().map(|s| s.id.as_str());
        let session = library.session.borrow();
        let folders = &session.folders;
        let title = match mode {
            Mode::Create(_, _) => t("folder-new").to_owned(),
            Mode::Rename(_) => t("folder-rename").to_owned(),
            Mode::Remove(_) => t("folder-delete").to_owned(),
            Mode::Move(target, _) => {
                let name = match target {
                    Target::Project(path) => session
                        .recent
                        .iter()
                        .find(|f| f.path == *path)
                        .map(|f| &f.title),
                    Target::Folder(id) => folders.get(source, *id).map(|f| &f.name),
                };
                match name {
                    Some(name) => message("folder-move-item", &[("name", name.clone())]),
                    None => t("folder-missing").to_owned(),
                }
            }
            Mode::Choose(_) => t("folder-bring").to_owned(),
        };
        let panel = div().items_stretch().min_h(px(0.)).gap(px(12.)).child(
            row()
                .when(app.home.is_phone() && matches!(mode, Mode::Move(..)), |r| {
                    r.display(
                        app.panels
                            .viewport_height
                            .map(|h| ui::show(!picker::short_sheet(*h))),
                    )
                })
                .gap(px(12.))
                .flex_shrink(0.)
                .child(
                    text(title.clone())
                        .flex_1()
                        .min_w(px(0.))
                        .truncate()
                        .font_weight(650)
                        .text_size(px(16.)),
                )
                .child(
                    ui::button(cx, c, icons::X, 17.)
                        .size(px(if app.home.mobile() { 44. } else { 32. }))
                        .on_click(move |cx| self.close(app, cx)),
                ),
        );
        match mode {
            Mode::Create(_, _) | Mode::Rename(_) => {
                let confirm = match mode {
                    Mode::Create(_, Some(_)) => "folder-create-move",
                    Mode::Create(_, _) => "folder-create",
                    _ => "rename",
                };
                let previous = match mode {
                    Mode::Create(parent, Some(target)) => Some(Mode::Move(target.clone(), *parent)),
                    _ => None,
                };
                let input = ui::text_input(app, self.name)
                    .placeholder(t("folder-name"))
                    .auto_focus(true)
                    .on_change(move |_, cx| cx.set(self.error, String::new()))
                    .on_submit(move |_, cx| self.confirm(app, cx));
                let actions = ui::dialog_choices(
                    app,
                    cx,
                    ("cancel", move |cx| match &previous {
                        Some(mode) => self.begin(app, cx, mode.clone()),
                        None => self.close(app, cx),
                    }),
                    (confirm, move |cx| self.confirm(app, cx)),
                    false,
                );
                #[cfg(any(target_os = "android", target_family = "wasm"))]
                if app.home.is_phone() {
                    return super::phone::name_form(app, title, input, actions);
                }
                let field = ui::input_frame(app, cx)
                    .h(px(44.))
                    .px(px(12.))
                    .child(div().min_w(px(0.)).flex_1().child(input));
                panel.child(field).child(actions)
            }
            Mode::Remove(id) => {
                if folders.has_items(*id) {
                    return panel.child(text(t("folder-not-empty")).text_color(c.muted));
                }
                let name = folders
                    .get(source, *id)
                    .map(|f| f.name.clone())
                    .unwrap_or_default();
                panel
                    .child(
                        text(message("folder-delete-confirm", &[("name", name)]))
                            .text_color(c.muted),
                    )
                    .child(ui::dialog_actions(
                        app,
                        cx,
                        self.open,
                        "folder-delete",
                        true,
                        move |cx| self.confirm(app, cx),
                    ))
            }
            Mode::Choose(id) => {
                let files = session.matching(
                    "",
                    true,
                    rovar_core::session::FileSort::ModifiedNewest,
                    |path| {
                        library.in_workspace(path, source) && folders.parent_of(path) != Some(*id)
                    },
                );
                panel.child(self.projects(app, cx, *id, files, &library.directory))
            }
            Mode::Move(target, current) => panel.child(self.destinations(
                app,
                cx,
                picker::Location {
                    target,
                    title,
                    folders,
                    source,
                    current: *current,
                },
            )),
        }
    }
}

fn folder_actions(id: Uuid) -> [(&'static str, solor::EmbeddedSvg, Mode); 3] {
    [
        ("rename", icons::PENCIL, Mode::Rename(id)),
        (
            "folder-move-to",
            icons::FOLDER_OPEN,
            Mode::Move(Target::Folder(id), None),
        ),
        ("folder-delete", icons::TRASH_2, Mode::Remove(id)),
    ]
}
