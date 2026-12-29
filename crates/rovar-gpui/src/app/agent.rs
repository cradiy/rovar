use super::*;
use crate::agent::{
    protocol::{self, Error, Request},
    transport,
};
use crate::render::svg::Host;
use rovar_agent::Command;
use serde_json::json;
mod tabs;
#[cfg(test)]
mod tests;

struct Endpoint {
    _server: transport::Server,
}
impl gpui::Global for Endpoint {}

pub(super) fn start(base: &std::path::Path, cx: &mut gpui::App) -> anyhow::Result<()> {
    let (server, requests) = transport::listen(base)?;
    log::info!("Agent endpoint started");
    let stop = server.stop.clone();
    cx.set_global(Endpoint { _server: server });
    cx.on_app_quit(|cx| {
        cx.remove_global::<Endpoint>();
        async {}
    })
    .detach();
    cx.spawn(async move |cx| {
        rovar_agent::run::<Host>(
            requests,
            stop,
            async |pending, command| cx.update(|cx| dispatch(&pending.request, command, cx)),
            crate::agent::imports::load,
        )
        .await;
    })
    .detach();
    Ok(())
}

fn dispatch(
    request: &Request,
    command: Command<Host>,
    cx: &mut gpui::App,
) -> protocol::Result<protocol::Reply<Host>> {
    let imports = match command {
        Command::List { remaining } => {
            return Ok(protocol::Reply::Ready(tabs::list(remaining, cx)));
        }
        Command::Tab {
            window_id,
            operation,
        } => return tabs::execute(request, window_id, operation, cx).map(protocol::Reply::Ready),
        Command::Describe => None,
        Command::Edit(imports) => imports,
    };
    let mut sessions = Vec::new();
    let mut target = None;
    for handle in cx
        .windows()
        .into_iter()
        .filter_map(|w| w.downcast::<Studio>())
    {
        let _ = handle.update(cx, |studio, window, cx| {
            for tab in &studio.tabs {
                let Some(editor) = &tab.editor else {
                    continue;
                };
                let active = Some(tab.token) == studio.active;
                let blocked = tabs::blocked(studio)
                    || tab.loading
                    || tab.checking_remote
                    || tab.close_after_save;
                if request.method == "session.describe" {
                    let mut session = editor.read(cx).agent_session(
                        &tab.document_id,
                        &tab.file.title,
                        window,
                        cx,
                    );
                    session["window_id"] = json!(studio.window_id.to_string());
                    session["tab_id"] = json!(tab.token.to_string());
                    session["active"] = json!(active);
                    session["busy"] = json!(blocked || session["busy"] == true);
                    sessions.push(session);
                }
                if request.session_id.as_deref() == Some(editor.read(cx).agent_session_id())
                    && request.document_id.as_deref() == Some(tab.document_id.as_str())
                {
                    target = Some((handle, editor.clone(), active, blocked));
                }
            }
        });
    }
    if request.method == "session.describe" {
        return Ok(protocol::Reply::Ready(sessions.into()));
    }
    let (handle, editor, active, blocked) = target.ok_or_else(|| Error::new("SESSION_CLOSED",
        "No matching loaded session; call session.describe and use its document_id and session_id"))?;
    if blocked {
        return Err(Error::new(
            "BUSY",
            "Window or tab has a pending dialog, drag, load, comparison, or close",
        ));
    }
    handle
        .update(cx, |_, window, cx| {
            editor.update(cx, |editor, cx| {
                editor.agent_request(request, imports.as_ref(), active, window, cx)
            })
        })
        .map_err(|e| Error::new("SESSION_CLOSED", e.to_string()))?
}
