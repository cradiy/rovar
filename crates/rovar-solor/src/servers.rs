use crate::{
    app::App,
    storage,
    ui::{self, center, icon, row, show},
};
use anyhow::{Context as _, Result, ensure};
use rovar_client::Client;
use rovar_i18n::t;
use solor::{
    Context, Div, SharedString, Signal, SignalVec, Styled, component, div, px, text,
    text::TextInputState,
};
use solor_io::FileHandle;
use solor_widgets::{Dialog, TextInput};
use std::path::{Path, PathBuf};

#[derive(Clone)]
struct Server {
    address: String,
    name: String,
}

async fn catalog(path: &Path) -> Result<serde_json::Value> {
    let Some(bytes) = storage::optional(FileHandle::from_path(path)).await? else {
        return Ok(serde_json::json!({"servers": {}, "connections": [], "links": {}}));
    };
    let data: serde_json::Value = serde_json::from_slice(&bytes)?;
    ensure!(data["servers"].is_object(), "Invalid server catalog");
    Ok(data)
}

async fn save(path: PathBuf, name: String, address: String) -> Result<Server> {
    let client = Client::new(&address)?;
    ensure!(
        !name.is_empty() && name.chars().count() <= 80,
        "Use a server name of 1–80 characters"
    );
    client.server_info().await?;
    let mut data = catalog(&path).await?;
    data["servers"][&client.url] = name.clone().into();
    storage::replace(path, &serde_json::to_vec(&data)?).await?;
    Ok(Server {
        address: client.url,
        name,
    })
}

pub fn dialog(app: App) -> Dialog {
    Dialog::new(app.server_dialog)
        .width(px(460.))
        .on_close(move |cx| cx.focus(app.focus))
        .title(t("server-manage"))
        .description(t("server-address-first"))
        .body(move || component(move |cx| panel(app, cx)))
}

#[derive(Clone, Copy)]
struct Form {
    list: SignalVec<Server>,
    name: Signal<TextInputState>,
    address: Signal<TextInputState>,
    error: Signal<String>,
    busy: Signal<bool>,
    editing: Signal<bool>,
}

impl Form {
    fn start(self, cx: &mut Context<'_>, server: Option<&Server>) -> Result<()> {
        if *cx.read(self.busy)? {
            return Ok(());
        }
        cx.update_in_place(self.name, |v| {
            *v = TextInputState::new(server.map_or("", |s| &s.name))
        })?;
        cx.update_in_place(self.address, |v| {
            *v = TextInputState::new(server.map_or("", |s| &s.address))
        })?;
        cx.set(self.error, String::new())?;
        cx.set(self.editing, true)
    }

    fn submit(self, app: App, cx: &mut Context<'_>) -> Result<()> {
        if *cx.read(self.busy)? {
            return Ok(());
        }
        let path = cx.read(app.state)?.library.directory.join("servers.json");
        let name = cx.read(self.name)?.text().trim().to_owned();
        let address = cx.read(self.address)?.text().trim().to_owned();
        cx.set(self.busy, true)?;
        cx.set(self.error, String::new())?;
        cx.spawn(move |cx| async move {
            match save(path, name, address).await {
                Ok(server) => {
                    let existing = cx
                        .items(self.list, |items| items.to_vec())?
                        .into_iter()
                        .find(|&item| {
                            cx.read(item, |s| s.address == server.address)
                                .unwrap_or(false)
                        });
                    if let Some(item) = existing {
                        cx.update_in_place(item, |s| *s = server)?;
                    } else {
                        cx.extend(self.list, [server])?;
                    }
                    cx.set(self.editing, false)?;
                }
                Err(error) => cx.set(self.error, format!("{error:#}"))?,
            }
            cx.set(self.busy, false)
        })
        .detach();
        Ok(())
    }
}

fn panel(app: App, cx: &mut Context<'_>) -> Div {
    let c = app.colors;
    let form = Form {
        list: cx.signal_vec([]),
        name: cx.signal(TextInputState::new("")),
        address: cx.signal(TextInputState::new("")),
        error: cx.signal(String::new()),
        busy: cx.signal(false),
        editing: cx.signal(false),
    };
    let path = cx
        .read(app.state)
        .expect("workspace")
        .library
        .directory
        .join("servers.json");
    cx.spawn(move |cx| async move {
        match catalog(&path).await {
            Ok(data) => {
                let entries = data["servers"]
                    .as_object()
                    .context("Invalid server catalog")?;
                cx.extend(
                    form.list,
                    entries.iter().map(|(url, name)| Server {
                        address: url.clone(),
                        name: name.as_str().unwrap_or("Rovar").to_owned(),
                    }),
                )?;
                cx.set(form.editing, entries.is_empty())?;
            }
            Err(error) => cx.set(form.error, format!("{error:#}"))?,
        }
        Ok(())
    })
    .detach();
    let field = |label: &'static str, value, hint| {
        div()
            .items_stretch()
            .gap(px(6.))
            .child(text(t(label)).text_color(c.muted).text_size(px(12.)))
            .child(
                div()
                    .bg(c.input)
                    .rounded(px(8.))
                    .p(px(3.))
                    .items_stretch()
                    .child(
                        TextInput::new(value)
                            .full_width(true)
                            .placeholder(hint)
                            .on_submit(move |_, cx| form.submit(app, cx))
                            .style_with(move |s, _| ui::input_style(s, c)),
                    ),
            )
    };
    div()
        .items_stretch()
        .gap(px(12.))
        .text_size(px(13.))
        .text_color(c.text)
        .keyed_children(form.list, move |item| {
            row()
                .gap(px(12.))
                .px(px(12.))
                .h(px(58.))
                .bg(c.input)
                .rounded(px(10.))
                .cursor_pointer()
                .child(icon("server", 16.).text_color(c.accent))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .items_stretch()
                        .gap(px(4.))
                        .child(text(item.map(|s| SharedString::from(s.name.clone()))).truncate())
                        .child(
                            text(item.map(|s| SharedString::from(s.address.clone())))
                                .truncate()
                                .text_size(px(11.))
                                .text_color(c.muted),
                        ),
                )
                .child(icon("pencil", 14.).text_color(c.muted))
                .on_click(move |cx| {
                    let server = cx.read(item)?.clone();
                    form.start(cx, Some(&server))
                })
        })
        .child(
            center()
                .display(form.editing.map(|v| show(!*v)))
                .h(px(38.))
                .gap(px(8.))
                .border(px(1.))
                .border_color(c.border)
                .rounded(px(8.))
                .cursor_pointer()
                .child(icon("plus", 16.).text_color(c.accent))
                .child(text(t("server-add")))
                .on_click(move |cx| form.start(cx, None)),
        )
        .child(
            div()
                .display(form.editing.map(|v| show(*v)))
                .items_stretch()
                .gap(px(12.))
                .child(field(
                    "server-name",
                    form.name,
                    t("server-name-placeholder"),
                ))
                .child(field("server-address", form.address, "https://"))
                .child(
                    center()
                        .h(px(38.))
                        .rounded(px(8.))
                        .bg(c.accent)
                        .text_color(c.on_accent)
                        .cursor_pointer()
                        .child(text(form.busy.map(|busy| {
                            SharedString::from(t(if *busy {
                                "server-connecting"
                            } else {
                                "server-continue"
                            }))
                        })))
                        .on_click(move |cx| form.submit(app, cx)),
                ),
        )
        .child(
            text(form.error.map(|e| SharedString::from(e.clone())))
                .display(form.error.map(|e| show(!e.is_empty())))
                .text_color(c.muted),
        )
}
