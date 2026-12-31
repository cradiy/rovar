use super::{
    Section, age,
    catalog::{Card, FolderCard},
    cover_image,
    frames::Board,
    preview,
    workspace::{CardSize, Layout},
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
    size: Signal<CardSize>,
    layout: Layout,
    section: Section,
) -> solor::AnyElement {
    let c = app.colors;
    let phone = app.home.read_only();
    let compact = layout.compact();
    let small_text = matches!(layout, Layout::WidePhone | Layout::Compact);
    let inline = layout.inline(section);
    let hover = cx.signal(false);
    let tile = div()
        .items_stretch()
        .w(size.map(|s| px(s.width)))
        .h(size.map(|s| px(s.height)))
        .min_w(px(0.))
        .flex_shrink(0.)
        .overflow_hidden()
        .rounded(px(if compact && !phone { 11. } else { 15. }))
        .cursor_pointer()
        .bg(hover.map(move |v| if *v { c.hover } else { c.panel }))
        .on_hover(move |v, cx| cx.set(hover, v))
        .border(px(if phone { 0. } else { 1. }))
        .border_color(hover.map(move |v| if *v { alpha(c.accent, 152) } else { c.border }));
    let margin = if phone {
        0.
    } else if compact {
        6.
    } else {
        9.
    };
    let thumbnail = |w, h| {
        thumb(c, w, h).when(phone, |el| {
            el.rounded(px(11.))
                .w(size.map(|s| px((s.width * 0.24).clamp(54., 86.))))
        })
    };
    let art = if inline {
        thumbnail(78., 52.)
    } else {
        center()
            .mt(px(margin))
            .mx(px(margin))
            .flex_1()
            .min_h(px(0.))
            .rounded(px(if phone {
                15.
            } else if compact {
                7.
            } else {
                10.
            }))
            .overflow_hidden()
            .bg(c.workspace)
    };
    let footer = row()
        .when(inline, |r| r.flex_1())
        .when(!inline, |r| {
            r.h(px(if compact { 65. } else { 80. })).flex_shrink(0.)
        })
        .pl(px(if compact { 10. } else { 17. }))
        .pr(px(if compact { 5. } else { 12. }))
        .gap(px(if inline { 8. } else { 6. }))
        .when(phone, |r| {
            r.pl(px(if inline { 0. } else { 3. }))
                .pr(px(0.))
                .gap(px(0.))
        });
    let details = |name: &str, subtitle| {
        details(c, name, subtitle, small_text, phone)
            .when(phone && inline, |d| d.pl(px(12.)).pr(px(4.)))
    };
    match cx.read(key).expect("file card").clone() {
        Card::Folder(card) => {
            let id = card.folder.id;
            let art = folder_art(app, cx, &card, small_text, art);
            let details = details(&card.folder.name, count("folder-items", card.count));
            let items = app.home.prompts.menu_items(app, id);
            let more = ui::ContextKind::Document.more(app, cx, &items);
            let tile = if inline {
                tile.child(footer.child(art).child(details).child(more))
            } else {
                tile.child(art).child(footer.child(details).child(more))
            };
            let tile =
                tile.on_click(move |cx| app.home.navigate(app, cx, Section::Files(Some(id))));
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
            let items = records::menu_items(app, file.path.clone(), source);
            let more = ui::ContextKind::Document.more(app, cx, &items);
            let summary = match boards {
                Some(n) if phone && matches!(section, Section::Files(_)) => count("home-boards", n),
                Some(n) => format!("{} · {}", timestamp(file.modified), count("home-boards", n)),
                None => timestamp(file.modified),
            };
            let file_key = cx.signal(file.clone());
            let info = details(&file.title, summary);
            let recent = section == Section::Recent;
            let cover = preview(app, cx, file_key, art, !inline);
            let (tile, footer) = if inline {
                (tile, footer.child(cover))
            } else {
                (tile.child(cover), footer)
            };
            let footer = footer
                .child(info)
                .when(recent, |r| {
                    r.child(play_button(app, cx, file.clone(), None))
                })
                .child(more);
            ui::ContextKind::Document
                .wrap(
                    app,
                    tile.child(footer)
                        .on_click(move |cx| app.open_recent(file.clone(), cx)),
                    items,
                )
                .into_element()
        }
        Card::Board(file, board, image) => {
            let desc = format!("{}  /  {}", file.title, board.page_name);
            let (w, h) = if small_text { (78., 52.) } else { (128., 68.) };
            let cover = match image {
                Some(image) => thumbnail(w, h).child(
                    solor::image(image)
                        .w_full()
                        .h_full()
                        .object_fit(solor::style::ObjectFit::Contain),
                ),
                None => thumbnail(w, h).child(icon("frame", 21.).text_color(c.muted)),
            };
            let play = play_button(app, cx, file.clone(), Some(board.clone()));
            tile.child(
                row()
                    .flex_1()
                    .px(px(if phone { 0. } else { 12. }))
                    .gap(px(if phone {
                        0.
                    } else if compact {
                        10.
                    } else {
                        18.
                    }))
                    .child(cover)
                    .child(details(&board.name, desc))
                    .child(play),
            )
            .on_click(move |cx| app.play_from_home(cx, file.clone(), Some(board.clone())))
            .into_element()
        }
    }
}

fn details(c: Palette, title: &str, subtitle: String, compact: bool, phone: bool) -> Div {
    let (title_size, subtitle_size) = if phone {
        (15., 12.)
    } else if compact {
        (13., 11.)
    } else {
        (16., 13.)
    };
    div()
        .flex_1()
        .min_w(px(0.))
        .items_stretch()
        .gap(px(4.))
        .child(
            text(title.to_owned())
                .text_size(px(title_size))
                .font_weight(600)
                .truncate(),
        )
        .child(
            text(subtitle)
                .text_color(c.muted)
                .text_size(px(subtitle_size))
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

fn play_button(app: App, cx: &mut Context<'_>, file: Recent, board: Option<Board>) -> Div {
    let c = app.colors;
    let hover = cx.signal(false);
    center()
        .size(px(44.))
        .flex_shrink(0.)
        .rounded(px(22.))
        .on_hover(move |v, cx| cx.set(hover, v))
        .bg(hover.map(move |v| if *v { c.selected } else { c.input }))
        .cursor_pointer()
        .label(t("play"))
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
    let factor = if compact { 0.40 } else { 1. };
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
