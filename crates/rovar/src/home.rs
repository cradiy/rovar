mod cards;
mod catalog;
mod desktop;
mod dialogs;
pub(crate) mod frames;
#[cfg(any(target_os = "android", target_family = "wasm"))]
pub(crate) mod phone;
#[cfg(any(test, target_os = "android", target_family = "wasm"))]
mod reading;
mod state;
mod workspace;

pub use state::Files;
pub(super) use state::Section;

use crate::{
    app::App,
    ui::{self, Palette, alpha, center, icon, row, show},
};
use rovar_core::session::{FileSort, Recent};
use rovar_i18n::{count, t};
#[cfg(target_family = "wasm")]
use solor::component;
use solor::{
    Context, Div, Signal, Styled, div, px,
    style::{BoxShadow, ObjectFit},
    text,
};
use std::rc::Rc;
use web_time::{SystemTime, UNIX_EPOCH};

// Lists inside a bottom sheet own vertical drags. Leave room for the fixed
// controls within Solor's 90% sheet limit, including after rotation.
fn picker_viewport(
    app: App,
    scroll: &solor::ListScrollHandle,
    list: impl solor::IntoElement,
    content: f32,
    controls: impl Fn(f32) -> f32 + 'static,
) -> Div {
    div()
        .relative()
        .w_full()
        .h(app
            .panels
            .viewport_height
            .map(move |h| px(content.min((h * 0.9 - controls(*h)).max(50.)))))
        .touch_pan_exclude(true)
        .child(list)
        .child(
            solor_widgets::ThemedScrollbar::for_list(scroll)
                .variant("thin")
                .overlay_vertical(px(4.), px(4.), px(1.)),
        )
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct SortLabel {
    pub field: &'static str,
    pub arrow: &'static str,
    pub description: &'static str,
}

pub(crate) fn sort_label(sort: FileSort) -> SortLabel {
    use FileSort::*;
    let (field, arrow, description) = match sort {
        CreatedNewest => (t("sort-created"), "arrow-down", "sort-created-newest"),
        CreatedOldest => (t("sort-created"), "arrow-up", "sort-created-oldest"),
        ModifiedNewest => (t("sort-modified"), "arrow-down", "sort-modified-newest"),
        ModifiedOldest => (t("sort-modified"), "arrow-up", "sort-modified-oldest"),
        NameAscending => ("A–Z", "arrow-up", "sort-name-ascending"),
        NameDescending => ("Z–A", "arrow-down", "sort-name-descending"),
    };
    SortLabel {
        field,
        arrow,
        description: t(description),
    }
}

pub fn view(app: App, cx: &mut Context<'_>) -> Div {
    if app.home.mobile() {
        workspace::view(app, cx)
    } else {
        desktop::view(app, cx)
    }
}

#[cfg(not(target_family = "wasm"))]
fn cover_image(path: std::path::PathBuf) -> impl solor::IntoElement {
    solor::image(path)
        .w_full()
        .h_full()
        .object_fit(ObjectFit::Contain)
}

#[cfg(target_family = "wasm")]
fn cover_image(path: std::path::PathBuf) -> impl solor::IntoElement {
    component(move |cx| {
        let image = cx.signal(None::<solor::ImageAsset>);
        cx.spawn(move |cx| async move {
            let bytes = crate::storage::file(path).read().await?;
            let asset = solor::ImageAsset::from_bytes(&bytes)?;
            cx.update_in_place(image, |slot| *slot = Some(asset))
        });
        div().w_full().h_full().paint(move |cx| {
            if let Some(asset) = cx.read(image)? {
                cx.paint_image(Default::default(), cx.size, asset, ObjectFit::Contain)?;
            }
            Ok(())
        })
    })
}

fn preview(app: App, cx: &mut Context<'_>, key: Signal<Recent>, container: Div, card: bool) -> Div {
    let c = app.colors;
    let file = cx.read(key).expect("preview file");
    let studio = cx.read(app.state).expect("workspace");
    let directory = studio.library.directory.clone();
    let previews = directory.join("previews");
    let cover = move |name: Option<&String>| {
        let Some(name) = name else {
            return if card {
                blank_canvas(c)
            } else {
                center().child(icon("frame", 30.).text_color(c.muted))
            };
        };
        let framed = card && !app.home.mobile();
        let body = center()
            .absolute()
            .inset(px(if framed { 18. } else { 0. }))
            .overflow_hidden()
            .rounded(px(7.))
            .bg(c.workspace)
            .when(framed, |node| {
                node.rounded(px(5.))
                    .border(px(1.))
                    .border_color(alpha(c.text, 21))
            });
        let image = cover_image(previews.join(name));
        if card && app.home.mobile() {
            // Reclaim the safe margin for mobile covers without cropping tall artwork.
            let scale = 1. + 2. * crate::canvas::render::COVER_PADDING;
            body.child(
                div()
                    .size(solor::percent(scale * 100.))
                    .flex_shrink(0.)
                    .child(image),
            )
        } else {
            body.child(image)
        }
    };
    if file.preview.is_some()
        || studio
            .tabs
            .iter()
            .any(|t| t.file.path == file.path && t.dirty())
    {
        return container.child(cover(file.preview.as_ref()));
    }
    let path = file.path.clone();
    let modified = file.modified;
    cx.spawn(move |cx| async move {
        let name = match crate::document::recover_preview(path.clone(), &directory).await {
            Ok(Some(name)) => name,
            Ok(None) => return Ok(()),
            Err(error) => {
                log::warn!(
                    "Could not restore preview for {}: {error:#}",
                    path.display()
                );
                return Ok(());
            }
        };
        let preview = cx.update_in_place(app.state, |studio| {
            let mut session = studio.library.session.borrow_mut();
            let file = session
                .recent
                .iter_mut()
                .find(|f| f.path == path && f.modified == modified)?;
            let name = file.preview.get_or_insert(name).clone();
            drop(session);
            if let Some(tab) = studio.tab_at_mut(&path)
                && tab.file.modified == modified
                && !tab.dirty()
            {
                tab.file.preview.get_or_insert_with(|| name.clone());
            }
            Some(name)
        })?;
        if let Some(name) = preview {
            cx.update_in_place(key, |file| file.preview = Some(name))?;
        }
        Ok(())
    });
    container.child_match(key.map(|f| f.preview.clone()), move |name| {
        Some(cover(name.as_ref()))
    })
}

pub fn tab_preview(app: App, cx: &mut Context<'_>, id: &str) -> Div {
    let c = app.colors;
    let studio = cx.read(app.state).expect("workspace");
    let Some(file) = studio
        .tabs
        .iter()
        .find(|t| t.file.path.to_string_lossy() == id)
        .map(|tab| tab.file.clone())
    else {
        return div();
    };
    let mut card = div()
        .w_full()
        .items_stretch()
        .p(px(10.))
        .gap(px(10.))
        .child(
            div()
                .px(px(2.))
                .min_w(px(0.))
                .max_h(px(56.))
                .overflow_hidden()
                .text_size(px(13.))
                .text_color(c.text)
                .child(text(file.title.clone())),
        );
    {
        let remote = studio.library.servers.read();
        if let Some(link) = remote.link(&file.path)
            && let Some(account) = remote.connection(&link.connection)
        {
            let space = if account.space.kind == "team" {
                "users"
            } else {
                "house"
            };
            card = card.child(
                row()
                    .px(px(2.))
                    .gap(px(7.))
                    .text_size(px(11.))
                    .text_color(c.muted)
                    .child(icon("user", 12.))
                    .child(
                        div()
                            .max_w(px(90.))
                            .min_w(px(0.))
                            .child(text(account.identity.username.clone()).truncate()),
                    )
                    .child(text("·").flex_shrink(0.))
                    .child(icon(space, 12.))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .child(text(account.space_label()).truncate()),
                    ),
            );
        }
    }
    let container = center()
        .w_full()
        .h(px(168.))
        .overflow_hidden()
        .rounded(px(7.))
        .bg(c.workspace);
    let key = cx.signal(file);
    card.child(preview(app, cx, key, container, false))
}

fn blank_canvas(c: Palette) -> Div {
    let mut canvas = center()
        .w(px(124.))
        .h(px(88.))
        .bg(c.surface)
        .border(px(1.))
        .border_color(alpha(c.accent, 102))
        .shadow(Rc::<[_]>::from([BoxShadow::new(
            px(0.),
            px(8.),
            solor::rgba(0x00000038),
        )
        .blur(px(20.))]))
        .child(icon("frame", 22.).text_color(alpha(c.accent, 128)));
    for (x, y) in [(0., 0.), (0., 88.), (124., 0.), (124., 88.)] {
        canvas = canvas.child(
            div()
                .absolute()
                .size(px(5.))
                .left(px(x - 3.))
                .top(px(y - 3.))
                .bg(c.accent),
        );
    }
    canvas
}

pub(crate) fn elapsed(modified: u64) -> String {
    let seconds = age(modified);
    match seconds {
        0..60 => t("edited-now").into(),
        60..3600 => count("edited-minutes", (seconds / 60) as usize),
        3600..86400 => count("edited-hours", (seconds / 3600) as usize),
        _ => count("edited-days", (seconds / 86400) as usize),
    }
}

fn age(modified: u64) -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
        .saturating_sub(modified)
}

fn refresh_button(app: App, cx: &mut Context<'_>) -> Div {
    let c = app.colors;
    let active = cx
        .derived(move |r| {
            r.read(app.server_rows.epoch)?;
            let s = r.read(app.state)?;
            Ok(s.source_id()
                .map(|id| s.library.servers.read().connection_busy(id)))
        })
        .expect("remote workspace activity");
    let button = ui::button(cx, c, "refresh-cw", 16.)
        .size(px(36.))
        .rounded(px(9.))
        .border(px(1.))
        .border_color(c.border)
        .text_color(active.map(move |busy| {
            if *busy == Some(true) {
                c.accent
            } else {
                c.muted
            }
        }))
        .on_click(move |cx| {
            let studio = cx.read(app.state)?;
            if let Some(id) = studio.source_id() {
                studio.library.servers.refresh(id.to_owned());
            }
            Ok(())
        });
    div()
        .ml(px(8.))
        .display(active.map(|remote| show(remote.is_some())))
        .child(ui::hint(t("server-refresh"), button))
}
