use super::{Section, cards::tone, catalog::Target, cover_image};
use crate::{
    app::App,
    ui::{self, center, icon, row},
};
use anyhow::Result;
use rovar_core::session::{
    FileSort,
    folders::{Folder, FolderError, Folders},
};
use rovar_i18n::{message, t};
use solor::{
    Context, Div, IntoElement, Signal, Styled, component, div, px, text, text::TextInputState,
};
use solor_widgets::MenuItem;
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
    name: Signal<TextInputState>,
    error: Signal<String>,
}

impl Prompts {
    pub(super) fn new(cx: &mut Context<'_>) -> Self {
        Self {
            open: cx.signal(false),
            mode: cx.signal(Mode::Create(None, None)),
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

    pub(super) fn menu_items(self, app: App, id: Uuid) -> Vec<MenuItem> {
        folder_actions(id)
            .into_iter()
            .map(|(title, name, mode)| {
                let remove = matches!(mode, Mode::Remove(_));
                MenuItem::action(t(title), move |cx| self.begin(app, cx, mode.clone()))
                    .icon(name)
                    .destructive(remove)
            })
            .collect()
    }

    fn close(self, app: App, cx: &mut Context<'_>) -> Result<()> {
        cx.set(self.open, false)?;
        cx.focus(app.focus)
    }

    fn confirm(self, app: App, cx: &mut Context<'_>) -> Result<()> {
        let s = cx.read(app.state)?;
        let mode = cx.read(self.mode)?.clone();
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
                Mode::Rename(id) => {
                    folders.rename(source, *id, name)?;
                    return Ok(None);
                }
                Mode::Remove(id) => {
                    folders.remove_empty(source, *id)?;
                    return Ok(None);
                }
                Mode::Create(parent, _) => Some(folders.create(source, *parent, name)?),
                Mode::Move(_, parent) => *parent,
                _ => return Err(FolderError::Missing),
            };
            match target {
                Some(Target::Project(path)) => folders.move_file(source, path, destination)?,
                Some(Target::Folder(id)) => folders.move_folder(source, *id, destination)?,
                None => {}
            }
            Ok(Some(Section::Files(destination)))
        })();
        drop(session);
        match result {
            Ok(section) => {
                s.folders_changed();
                self.close(app, cx)?;
                if let Some(section) = section {
                    app.home.navigate_to(app, cx, section, target)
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
                cx.set(self.error, t(message).to_owned())
            }
        }
    }

    fn move_here(
        self,
        app: App,
        cx: &mut Context<'_>,
        target: Target,
        id: Option<Uuid>,
    ) -> Result<()> {
        cx.set(self.mode, Mode::Move(target, id))?;
        self.confirm(app, cx)
    }

    pub(crate) fn dialog(self, app: App) -> solor::AnyElement {
        #[cfg(any(target_os = "android", target_family = "wasm"))]
        if app.home.read_only() {
            return super::phone::sheet(app, self.open)
                .content(move |_| self.content(app))
                .into_element();
        }
        ui::dialog(app, self.open, 510.)
            .auto_focus_surface(false)
            .body(move || self.content(app))
            .into_element()
    }

    fn content(self, app: App) -> Div {
        div()
            .items_stretch()
            .min_w(px(0.))
            .min_h(px(0.))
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
            Mode::Create(_, _) => t("folder-new"),
            Mode::Rename(_) => t("folder-rename"),
            Mode::Remove(_) => t("folder-delete"),
            Mode::Move(_, _) => t("folder-move-to"),
            Mode::Choose(_) => t("folder-bring"),
        };
        let panel = div().items_stretch().min_h(px(0.)).gap(px(16.)).child(
            row()
                .gap(px(12.))
                .flex_shrink(0.)
                .child(
                    text(title.to_owned())
                        .flex_1()
                        .min_w(px(0.))
                        .truncate()
                        .font_weight(650)
                        .text_size(px(18.)),
                )
                .child(
                    ui::button(cx, c, "x", 17.)
                        .size(px(34.))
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
                panel
                    .child(
                        ui::input_frame(app, cx).h(px(44.)).px(px(12.)).child(
                            div().min_w(px(0.)).flex_1().child(
                                ui::text_input(app, self.name)
                                    .placeholder(t("folder-name"))
                                    .auto_focus(true)
                                    .on_change(move |_, cx| cx.set(self.error, String::new()))
                                    .on_submit(move |_, cx| self.confirm(app, cx)),
                            ),
                        ),
                    )
                    .child(ui::dialog_actions(
                        app,
                        cx,
                        self.open,
                        confirm,
                        false,
                        move |cx| self.confirm(app, cx),
                    ))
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
                let destination = Some(*id);
                let files = session.matching("", true, FileSort::ModifiedNewest, |path| {
                    library.in_workspace(path, source) && folders.parent_of(path) != destination
                });
                if files.is_empty() {
                    return panel.child(text(t("folder-no-projects")).text_color(c.muted));
                }
                // Keep previews lazy when the library contains many projects.
                let files: Vec<_> = files
                    .into_iter()
                    .map(|file| (file.path.clone(), file.title.clone(), file.preview.clone()))
                    .collect();
                let rows = files.len().div_ceil(2);
                let directory = library.directory.clone();
                let list = solor::uniform_list(rows, px(130.), move |index| {
                    let project = |i: usize| {
                        let Some((path, title, preview)) = files.get(i).cloned() else {
                            return div().flex_1().into_element();
                        };
                        let image = project_icon(&directory, preview.as_deref(), c);
                        component(move |cx| {
                            tile(app, cx, title, "folder-bring", false)
                                .child(image)
                                .on_click(move |cx| {
                                    self.move_here(
                                        app,
                                        cx,
                                        Target::Project(path.clone()),
                                        destination,
                                    )
                                })
                        })
                        .into_element()
                    };
                    row()
                        .gap(px(12.))
                        .child(project(index * 2))
                        .child(project(index * 2 + 1))
                })
                .w_full()
                .h(px((rows.min(3) * 130) as f32));
                panel.child(list)
            }
            Mode::Move(target, current) => {
                let header = match target {
                    Target::Project(path) => {
                        session.recent.iter().find(|f| f.path == *path).map(|file| {
                            row()
                                .gap(px(12.))
                                .child(project_icon(&library.directory, file.preview.as_deref(), c))
                                .child(text(file.title.clone()).min_w(px(0.)).truncate())
                        })
                    }
                    Target::Folder(id) => folders.get(source, *id).map(|folder| {
                        row()
                            .gap(px(12.))
                            .child(icon("folder", 24.).text_color(tone(folder, c)))
                            .child(text(folder.name.clone()).min_w(px(0.)).truncate())
                    }),
                };
                let Some(header) = header else {
                    return panel.child(text(t("folder-missing")));
                };
                let panel = panel.child(header.pb(px(12.)).border_b(px(1.)).border_color(c.border));
                panel.child(self.destinations(app, cx, target, folders, source, *current))
            }
        }
    }

    fn destinations(
        self,
        app: App,
        cx: &mut Context<'_>,
        target: &Target,
        folders: &Folders,
        source: Option<&str>,
        current: Option<Uuid>,
    ) -> Div {
        let c = app.colors;
        let mut tiles = Vec::new();
        let destination = current.and_then(|id| folders.get(source, id));
        if let Some(folder) = destination {
            let parent = folder.parent;
            let subject = target.clone();
            tiles.push(
                tile(app, cx, t("folder-up").into(), "folder-browse", false)
                    .child(icon("arrow-left", 24.).text_color(c.muted))
                    .on_click(move |cx| self.begin(app, cx, Mode::Move(subject.clone(), parent))),
            );
        }
        let origin = match target {
            Target::Project(path) => folders.parent_of(path),
            Target::Folder(id) => folders.get(source, *id).and_then(|f| f.parent),
        };
        let move_card = |cx: &mut Context<'_>, folder: Option<&Folder>| {
            let subject = target.clone();
            let id = folder.map(|f| f.id);
            let name =
                folder.map_or_else(|| t(app.home.root_label()).to_string(), |f| f.name.clone());
            let has_children =
                id.is_some() && id != current && folders.iter(source).any(|f| f.parent == id);
            let label = if has_children {
                "folder-browse"
            } else if id == origin {
                "folder-current"
            } else {
                "folder-move-here"
            };
            tile(app, cx, name, label, false)
                .child(
                    icon(if folder.is_some() { "folder" } else { "house" }, 27.)
                        .text_color(folder.map_or(c.muted, |f| tone(f, c))),
                )
                .when(id == origin && !has_children, |d| {
                    d.opacity(0.55).inert(true)
                })
                .on_click(move |cx| {
                    if has_children {
                        self.begin(app, cx, Mode::Move(subject.clone(), id))
                    } else {
                        self.move_here(app, cx, subject.clone(), id)
                    }
                })
        };
        tiles.push(move_card(cx, destination));
        for f in folders
            .iter(source)
            .filter(|f| f.parent == current && Target::Folder(f.id) != *target)
        {
            tiles.push(move_card(cx, Some(f)));
        }
        let subject = target.clone();
        tiles.push(
            tile(app, cx, t("folder-new").into(), "folder-create-move", true)
                .child(icon("folder-plus", 27.).text_color(c.accent))
                .on_click(move |cx| {
                    self.begin(app, cx, Mode::Create(current, Some(subject.clone())))
                }),
        );
        grid(tiles)
    }
}

fn folder_actions(id: Uuid) -> [(&'static str, &'static str, Mode); 3] {
    [
        ("rename", "pencil", Mode::Rename(id)),
        (
            "folder-move-to",
            "folder-open",
            Mode::Move(Target::Folder(id), None),
        ),
        ("folder-delete", "trash-2", Mode::Remove(id)),
    ]
}

fn grid(tiles: Vec<Div>) -> Div {
    let mut grid = div()
        .items_stretch()
        .gap(px(12.))
        .min_h(px(0.))
        .max_h(px(360.))
        .overflow_y_scroll();
    let mut iter = tiles.into_iter();
    while let Some(left) = iter.next() {
        grid = grid.child(
            row()
                .gap(px(12.))
                .flex_shrink(0.)
                .child(left)
                .child(iter.next().unwrap_or_else(|| div().flex_1())),
        );
    }
    grid
}

fn tile(app: App, cx: &mut Context<'_>, title: String, hint: &'static str, primary: bool) -> Div {
    let c = app.colors;
    let hovered = cx.signal(false);
    div()
        .flex_1()
        .min_w(px(0.))
        .h(px(118.))
        .px(px(8.))
        .py(px(12.))
        .flex_col_reverse()
        .items_center()
        .justify_center()
        .gap(px(7.))
        .rounded(px(11.))
        .cursor_pointer()
        .on_hover(move |over, cx| cx.set(hovered, over))
        .bg(hovered.map(move |over| {
            if *over || primary {
                c.selected
            } else {
                c.surface
            }
        }))
        .border(px(1.))
        .border_color(hovered.map(move |over| if *over { c.accent } else { c.border }))
        .child(
            text(t(hint))
                .text_size(px(11.))
                .text_color(c.accent)
                .truncate(),
        )
        .child(
            text(title)
                .max_w(solor::percent(100.))
                .text_size(px(14.))
                .font_weight(550)
                .truncate(),
        )
}

fn project_icon(directory: &std::path::Path, preview: Option<&str>, c: ui::Palette) -> Div {
    let art = center()
        .w(px(60.))
        .h(px(34.))
        .overflow_hidden()
        .rounded(px(5.))
        .bg(c.workspace);
    match preview {
        Some(name) => art.child(cover_image(directory.join("previews").join(name))),
        None => art.child(icon("pen-tool", 17.).text_color(c.accent)),
    }
}
