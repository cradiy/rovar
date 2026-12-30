use super::{
    Section, age,
    catalog::{Card, FolderCard},
    cover_image,
    frames::Board,
    preview,
};
use crate::{
    app::{App, records},
    ui::{self, Palette, alpha, center, icon, row},
};
use rovar_core::session::{Recent, folders::Folder};
use rovar_i18n::{count, t};
use solor::{Context, Div, IntoElement, Signal, Styled, div, px, rgb, text};
use solor_widgets::{ThemeMode, WidgetTheme};

fn timestamp(modified: u64) -> String {
    let seconds = age(modified);
    match seconds {
        0..60 => t("home-now").into(),
        60..3600 => count("home-minutes", (seconds / 60) as usize),
        3600..86400 => count("home-hours", (seconds / 3600) as usize),
        _ => count("home-days", (seconds / 86400) as usize),
    }
}

pub(super) fn tone(folder: &Folder, c: Palette) -> solor::Rgba {
    let palette = if c.mode() == ThemeMode::Dark {
        [0xb5a2f2, 0x75cebd, 0xefad78, 0x8cb7ef, 0xef94af]
    } else {
        [0x9170e5, 0x36ad9b, 0xe68b46, 0x608ed8, 0xd96485]
    };
    rgb(palette[folder.color as usize % palette.len()])
}

pub(super) fn view(
    app: App,
    cx: &mut Context<'_>,
    key: Signal<Card>,
    width: Signal<f32>,
    compact: bool,
    section: Section,
) -> solor::AnyElement {
    let c = app.colors;
    let hover = cx.signal(false);
    let tile = div()
        .items_stretch()
        .w(width.map(|w| px(*w)))
        .min_w(px(0.))
        .flex_shrink(0.)
        .overflow_hidden()
        .rounded(px(if compact { 11. } else { 15. }))
        .cursor_pointer()
        .bg(hover.map(move |v| if *v { c.hover } else { c.panel }))
        .on_hover(move |v, cx| cx.set(hover, v))
        .border(px(1.))
        .border_color(hover.map(move |v| if *v { alpha(c.accent, 152) } else { c.border }));
    let margin = if compact { 6. } else { 9. };
    let art = center()
        .mt(px(margin))
        .mx(px(margin))
        .h(width.map(move |w| px((w - margin * 2.) * 0.5625)))
        .rounded(px(if compact { 7. } else { 10. }))
        .overflow_hidden()
        .bg(c.workspace);
    let footer = row()
        .h(px(if compact { 65. } else { 80. }))
        .px(px(if compact { 10. } else { 17. }))
        .gap(px(if compact { 4. } else { 8. }));
    match cx.read(key).expect("file card").clone() {
        Card::Folder(card) => {
            let id = card.folder.id;
            let art = folder_art(app, cx, &card, compact, art);
            let details = details(
                c,
                &card.folder.name,
                count("folder-items", card.count),
                compact,
            );
            let items = app.home.prompts.menu_items(app, id);
            let more = ui::ContextKind::Document.more(app, cx, &items);
            let tile = tile
                .child(art)
                .child(
                    footer
                        .child(details)
                        .child(more)
                        .child(icon("chevron-right", 16.).text_color(c.muted)),
                )
                .on_click(move |cx| app.home.navigate(app, cx, Section::Files(Some(id))));
            ui::ContextKind::Document
                .wrap(app, tile, items)
                .into_element()
        }
        Card::Project(file, boards) => {
            let source = if section == Section::Recent {
                records::Source::Recent
            } else {
                records::Source::All
            };
            let path = file.path.clone();
            let summary = match boards {
                Some(n) => format!("{} · {}", timestamp(file.modified), count("home-boards", n)),
                None => timestamp(file.modified),
            };
            let file_key = cx.signal(file.clone());
            let info = details(c, &file.title, summary, compact);
            let tile = if section == Section::Recent && compact {
                let cover = preview(app, cx, file_key, thumb(c, 96., 60.), false);
                let play = play_button(app, cx, file.clone(), None);
                tile.child(
                    row()
                        .h(px(91.))
                        .px(px(11.))
                        .gap(px(12.))
                        .child(cover)
                        .child(info)
                        .child(play),
                )
            } else {
                let body = preview(app, cx, file_key, art, true);
                let moving = path.clone();
                let action = if section == Section::Recent {
                    play_button(app, cx, file.clone(), None)
                } else {
                    move_button(app, cx, moving, compact, hover)
                };
                tile.child(body).child(footer.child(info).child(action))
            };
            records::menu(
                app,
                tile.on_click(move |cx| app.open_recent(file.clone(), cx)),
                path,
                source,
            )
            .into_element()
        }
        Card::Board(file, board, image) => {
            let desc = format!("{}  /  {}", file.title, board.page_name);
            let (w, h) = if compact { (84., 58.) } else { (128., 76.) };
            let cover = match image {
                Some(image) => thumb(c, w, h).child(
                    solor::image(image)
                        .w_full()
                        .h_full()
                        .object_fit(solor::style::ObjectFit::Contain),
                ),
                None => thumb(c, w, h).child(icon("frame", 21.).text_color(c.muted)),
            };
            let play = play_button(app, cx, file.clone(), Some(board.clone()));
            tile.child(
                row()
                    .h(px(h + 24.))
                    .px(px(12.))
                    .gap(px(if compact { 10. } else { 18. }))
                    .child(cover)
                    .child(details(c, &board.name, desc, compact))
                    .child(play),
            )
            .on_click(move |cx| app.play_from_home(cx, file.clone(), Some(board.clone())))
            .into_element()
        }
    }
}

fn details(c: Palette, title: &str, subtitle: String, compact: bool) -> Div {
    div()
        .flex_1()
        .min_w(px(0.))
        .items_stretch()
        .gap(px(4.))
        .child(
            text(title.to_owned())
                .text_size(px(if compact { 13. } else { 16. }))
                .font_weight(600)
                .truncate(),
        )
        .child(
            text(subtitle)
                .text_color(c.muted)
                .text_size(px(if compact { 11. } else { 13. }))
                .truncate(),
        )
}

fn thumb(c: Palette, w: f32, h: f32) -> Div {
    center()
        .w(px(w))
        .h(px(h))
        .rounded(px(7.))
        .flex_shrink(0.)
        .overflow_hidden()
        .bg(c.workspace)
}

fn move_button(
    app: App,
    cx: &mut Context<'_>,
    path: std::path::PathBuf,
    compact: bool,
    card: Signal<bool>,
) -> Div {
    let c = app.colors;
    let hover = cx.signal(false);
    let action = center()
        .flex_shrink(0.)
        .gap(px(6.))
        .rounded(px(8.))
        .h(px(36.))
        .px(px(if compact { 8. } else { 11. }))
        .on_hover(move |v, cx| cx.set(hover, v))
        .bg(hover.map(move |v| alpha(c.accent, if *v { 55 } else { 27 })))
        .text_color(c.accent)
        .cursor_pointer()
        .child(icon("folder-open", 16.))
        .when(!compact, |d| {
            d.child(text(t("tool-move")).text_size(px(12.)).font_weight(550))
        })
        .on_click(move |cx| app.home.prompts.move_file(app, cx, path.clone()));
    if compact || cfg!(target_os = "android") {
        return action;
    }
    center()
        .flex_shrink(0.)
        .child(
            icon("arrow-up-right", 18.)
                .absolute()
                .top(px(9.))
                .right(px(0.))
                .text_color(c.muted)
                .display(card.map(|v| ui::show(!*v))),
        )
        .child(
            action
                .opacity(card.map(|v| if *v { 1. } else { 0. }))
                .inert(card.map(|v| !*v)),
        )
}

fn play_button(app: App, cx: &mut Context<'_>, file: Recent, board: Option<Board>) -> Div {
    let c = app.colors;
    let hover = cx.signal(false);
    center()
        .size(px(38.))
        .flex_shrink(0.)
        .rounded(px(19.))
        .on_hover(move |v, cx| cx.set(hover, v))
        .bg(hover.map(move |v| if *v { c.selected } else { c.input }))
        .cursor_pointer()
        .child(icon("play", 17.).text_color(c.accent))
        .on_click(move |cx| app.play_from_home(cx, file.clone(), board.clone()))
}

pub(super) fn folder_art(
    app: App,
    cx: &mut Context<'_>,
    card: &FolderCard,
    compact: bool,
    art: Div,
) -> Div {
    let c = app.colors;
    let color = tone(&card.folder, c);
    let directory = cx
        .read(app.state)
        .expect("workspace")
        .library
        .directory
        .join("previews");
    let factor = if compact { 0.50 } else { 1. };
    let u = |v: f32| px(v * factor);
    let mut folder = div()
        .w(u(142.))
        .h(u(102.))
        .flex_shrink(0.)
        .child(
            div()
                .absolute()
                .top(u(0.))
                .left(u(0.))
                .w(u(68.))
                .h(u(35.))
                .rounded(u(9.))
                .bg(color),
        )
        .child(
            div()
                .absolute()
                .inset_x(px(0.))
                .top(u(12.))
                .bottom(px(0.))
                .rounded(u(9.))
                .bg(color),
        )
        .child(
            div()
                .absolute()
                .inset_x(px(0.))
                .top(u(12.))
                .bottom(px(0.))
                .rounded(u(9.))
                .bg(solor::rgba(0x29223d4a)),
        );
    if compact || card.covers.is_empty() {
        folder = folder.child(
            div()
                .absolute()
                .inset_x(u(9.))
                .top(u(24.))
                .h(u(45.))
                .rounded(u(5.))
                .bg(solor::rgba(0xffffffcd)),
        );
    } else {
        for (i, name) in card.covers.iter().enumerate() {
            folder = folder.child(
                div()
                    .absolute()
                    .left(u(3. + i as f32 * 50.))
                    .top(u(18. - 7. * i as f32))
                    .w(u(86.))
                    .h(u(54.))
                    .rounded(u(5.))
                    .bg(c.workspace)
                    .overflow_hidden()
                    .child(cover_image(directory.join(name))),
            );
        }
    }
    let folder = folder.child(
        div()
            .absolute()
            .inset_x(px(0.))
            .top(u(39.))
            .bottom(px(0.))
            .rounded(u(9.))
            .bg(color),
    );
    art.bg(alpha(
        color,
        if c.mode() == ThemeMode::Dark { 28 } else { 40 },
    ))
    .child(folder)
}
