use super::{Mode, Prompts, Target};
use crate::{
    app::App,
    home::{cards::tone, cover_image, picker_viewport},
    ui::{self, center, icon, icons, row},
};
use anyhow::Result;
use rovar_core::session::{Recent, folders::Folders};
use rovar_i18n::t;
use solor::{
    Context, Div, IntoElement, ListScrollHandle, Signal, Styled, component, div, px, rgba, text,
    uniform_list,
};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};
use uuid::Uuid;

#[derive(Default)]
pub(super) struct Browser {
    offsets: BTreeMap<Option<Uuid>, f64>,
    scroll: ListScrollHandle,
}

impl Browser {
    pub(super) fn remember(&mut self, folder: Option<Uuid>) {
        if let Some(position) = self.scroll.position() {
            self.offsets.insert(folder, position.offset_px);
        }
    }

    pub(super) fn restore(&mut self, folder: Option<Uuid>) -> Result<()> {
        self.scroll = ListScrollHandle::new();
        if let Some(offset) = self.offsets.remove(&folder) {
            self.scroll.scroll_to_offset_px(offset)?;
        }
        Ok(())
    }
}

pub(super) struct Location<'a> {
    pub target: &'a Target,
    pub title: String,
    pub folders: &'a Folders,
    pub source: Option<&'a str>,
    pub current: Option<Uuid>,
}

pub(super) fn short_sheet(height: f32) -> bool {
    height < 480.
}

impl Prompts {
    pub(super) fn destinations(
        self,
        app: App,
        cx: &mut Context<'_>,
        Location {
            target,
            title,
            folders,
            source,
            current,
        }: Location<'_>,
    ) -> Div {
        let c = app.colors;
        let origin = match target {
            Target::Project(path) => folders.parent_of(path),
            Target::Folder(id) => folders.get(source, *id).and_then(|f| f.parent),
        };
        let size = if app.home.mobile() { 44. } else { 32. };
        let mut bar = row().flex_shrink(0.).gap(px(6.));
        let trail = folders.trail(source, current);
        if let Some(folder) = trail.last() {
            let parent = folder.parent;
            let item = target.clone();
            bar = bar.child(ui::hint(
                t("folder-up"),
                ui::button(cx, c, icons::ARROW_LEFT, 17.)
                    .size(px(size))
                    .on_click(move |cx| self.begin(app, cx, Mode::Move(item.clone(), parent))),
            ));
            let item = target.clone();
            bar = bar
                .child(ui::hint(
                    t(app.home.root_label()),
                    ui::button(cx, c, icons::HOUSE, 16.)
                        .size(px(size))
                        .text_color(c.muted)
                        .on_click(move |cx| self.begin(app, cx, Mode::Move(item.clone(), None))),
                ))
                .when(trail.len() > 1, |r| r.child(text("…").text_color(c.muted)))
                .child(icon(icons::CHEVRON_RIGHT, 14.).text_color(c.muted))
                .child(label(folder.name.clone()).font_weight(600));
        } else {
            bar = bar
                .child(
                    center()
                        .size(px(size))
                        .child(icon(icons::HOUSE, 16.).text_color(c.muted)),
                )
                .child(label(t(app.home.root_label()).to_owned()).font_weight(600));
        }
        let item = target.clone();
        bar = bar.child(ui::hint(
            t("folder-new"),
            ui::button(cx, c, icons::FOLDER_PLUS, 18.)
                .size(px(size))
                .text_color(c.accent)
                .on_click(move |cx| self.begin(app, cx, Mode::Create(current, Some(item.clone())))),
        ));

        let mut children: Vec<_> = folders
            .iter(source)
            .filter(|f| f.parent == current && Target::Folder(f.id) != *target)
            .map(|f| (f.id, f.name.clone(), tone(f, c)))
            .collect();
        children.sort_by_cached_key(|(_, name, _)| name.to_lowercase());
        let item = target.clone();
        let list = entries(
            app,
            children.len(),
            // Keep the path and confirmation button in place as we descend.
            Contents::Folders(folders.iter(source).take(5).count()),
            &cx.read(self.browser).expect("folder browser").scroll,
            move |index, cx| {
                let (id, name, color) = children[index].clone();
                let item = item.clone();
                entry(app, cx)
                    .child(icon(icons::FOLDER, 18.).text_color(color))
                    .child(label(name))
                    .when(Some(id) == origin, |r| {
                        r.child(
                            text(t("folder-current"))
                                .text_size(px(11.))
                                .text_color(c.muted),
                        )
                    })
                    .child(icon(icons::CHEVRON_RIGHT, 15.).text_color(c.muted))
                    .on_click(move |cx| self.begin(app, cx, Mode::Move(item.clone(), Some(id))))
            },
        );
        let disabled = cx.signal(current == origin);
        let footer = row()
            .gap(px(8.))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .items_stretch()
                    .when(app.home.is_phone(), |r| {
                        r.child(
                            text(title)
                                .display(
                                    app.panels
                                        .viewport_height
                                        .map(|h| ui::show(short_sheet(*h))),
                                )
                                .text_size(px(13.))
                                .font_weight(550)
                                .truncate(),
                        )
                    })
                    .when(origin == current, |r| {
                        r.child(
                            text(t("folder-current"))
                                .text_size(px(11.))
                                .text_color(c.muted)
                                .truncate(),
                        )
                    }),
            )
            .child(self.actions(app, cx, disabled, move |cx| self.confirm(app, cx)));
        div()
            .items_stretch()
            .min_h(px(0.))
            .gap(px(12.))
            .child(div().items_stretch().min_h(px(0.)).child(bar).child(list))
            .child(footer)
    }

    pub(super) fn projects(
        self,
        app: App,
        cx: &mut Context<'_>,
        id: Uuid,
        files: Vec<&Recent>,
        directory: &Path,
    ) -> Div {
        let c = app.colors;
        let selected = cx.signal(None::<PathBuf>);
        let disabled = cx
            .derived(move |r| Ok(r.read(selected)?.is_none()))
            .expect("project selection");
        let files: Vec<_> = files
            .into_iter()
            .map(|file| (file.path.clone(), file.title.clone(), file.preview.clone()))
            .collect();
        let previews = directory.join("previews");
        let list = entries(
            app,
            files.len(),
            Contents::Projects,
            &ListScrollHandle::new(),
            move |index, cx| {
                let (path, name, preview) = files[index].clone();
                let art = center()
                    .w(px(44.))
                    .h(px(26.))
                    .flex_shrink(0.)
                    .rounded(px(4.))
                    .bg(c.workspace)
                    .overflow_hidden();
                let art = match preview {
                    Some(name) => art.child(cover_image(previews.join(name))),
                    None => art.child(icon(icons::PEN_TOOL, 15.).text_color(c.accent)),
                };
                let key = path.clone();
                entry(app, cx)
                    .child(art)
                    .child(label(name))
                    .child(
                        icon(icons::CHECK, 17.)
                            .text_color(c.accent)
                            .display(selected.map(move |s| ui::show(s.as_ref() == Some(&key)))),
                    )
                    .on_click(move |cx| cx.set(selected, Some(path.clone())))
            },
        );
        div()
            .items_stretch()
            .min_h(px(0.))
            .gap(px(12.))
            .child(list)
            .child(self.actions(app, cx, disabled, move |cx| {
                if let Some(path) = cx.read(selected)?.clone() {
                    self.apply(app, cx, Mode::Move(Target::Project(path), Some(id)))?;
                }
                Ok(())
            }))
    }

    fn actions(
        self,
        app: App,
        cx: &mut Context<'_>,
        disabled: Signal<bool>,
        confirm: impl Fn(&mut Context<'_>) -> Result<()> + 'static,
    ) -> Div {
        let c = app.colors;
        let hover = cx.signal(false);
        let height = px(if app.home.mobile() { 44. } else { 34. });
        row()
            .justify_end()
            .gap(px(8.))
            .flex_shrink(0.)
            .child(
                ui::dialog_button("cancel")
                    .h(height)
                    .bg(hover.map(move |over| if *over { c.hover } else { c.input }))
                    .on_hover(move |over, cx| cx.set(hover, over))
                    .on_click(move |cx| self.close(app, cx)),
            )
            .child(
                ui::dialog_button("folder-move-here")
                    .h(height)
                    .bg(c.accent)
                    .text_color(c.on_accent)
                    .opacity(disabled.map(|off| if *off { 0.38 } else { 1. }))
                    .inert(disabled)
                    .on_click(confirm),
            )
    }
}

fn label(name: String) -> solor::Label {
    text(name)
        .text_size(px(13.))
        .min_w(px(0.))
        .flex_1()
        .truncate()
}

fn entry(app: App, cx: &mut Context<'_>) -> Div {
    let c = app.colors;
    let hovered = cx.signal(false);
    row()
        .px(px(10.))
        .gap(px(10.))
        .h(px(row_height(app) - 2.))
        .rounded(px(7.))
        .cursor_pointer()
        .bg(hovered.map(move |over| if *over { c.hover } else { rgba(0) }))
        .on_hover(move |over, cx| cx.set(hovered, over))
}

fn row_height(app: App) -> f32 {
    if app.home.mobile() { 50. } else { 40. }
}

enum Contents {
    Folders(usize),
    Projects,
}

fn entries(
    app: App,
    count: usize,
    contents: Contents,
    scroll: &ListScrollHandle,
    build: impl Fn(usize, &mut Context<'_>) -> Div + 'static,
) -> Div {
    let c = app.colors;
    let height = row_height(app);
    let (rows, empty) = match contents {
        Contents::Folders(total) => (total.max(2), "folder-no-children"),
        Contents::Projects => (count.clamp(1, 6), "folder-no-projects"),
    };
    let panel = div()
        .min_h(px(0.))
        .items_stretch()
        .py(px(6.))
        .border_t(px(1.))
        .border_b(px(1.))
        .border_color(c.border);
    let list = if count == 0 {
        center()
            .w_full()
            .h_full()
            .child(text(t(empty)).text_size(px(13.)).text_color(c.muted))
            .into_element()
    } else {
        let build = std::rc::Rc::new(build);
        uniform_list(count, px(height), move |index| {
            let build = build.clone();
            component(move |cx| build(index, cx))
        })
        .scroll_handle(scroll)
        .w_full()
        .h_full()
        .into_element()
    };
    let sheet = app.home.is_phone();
    panel.child(picker_viewport(
        app,
        scroll,
        list,
        height * rows as f32,
        move |h| {
            // Form padding, actions, and one or two header rows.
            if !sheet {
                204.
            } else if matches!(contents, Contents::Folders(_)) && !short_sheet(h) {
                216.
            } else {
                160.
            }
        },
    ))
}
