mod editor;
mod service;
pub(super) use service::{Call, Service, service};

use super::{App, Documents, Studio};
use crate::{
    canvas,
    export::Host,
    present::{Player, exit::Session},
};
use rovar_agent::{
    Command, Operation,
    protocol::{self, Error, Reply, Request, Result},
    transport,
};
use serde_json::{Value, json};
use solor::{AsyncContext, Context, Instant, Signal};

#[derive(Clone, Copy, PartialEq)]
struct Ui {
    busy: bool,
    insets: (f32, f32),
    player: Option<Signal<Option<Player>>>,
}

/// The workspace stays mounted behind settings and reports busy while covered.
#[derive(Clone, Copy)]
pub(super) struct Endpoint(Signal<Option<Signal<Ui>>>);

impl Endpoint {
    pub(super) fn bind(self, cx: &mut Context<'_>, app: App) {
        let state = cx
            .derived(move |r| {
                Ok(Ui {
                    busy: app.workspace_busy(r)? || *r.read(app.typing)?,
                    insets: *r.read(app.panels.insets)?,
                    player: Some(app.player),
                })
            })
            .expect("workspace controls");
        cx.set(self.0, Some(state)).expect("workspace route");
    }

    fn ui(self, cx: &AsyncContext) -> Result<Ui> {
        match cx.read(self.0, |state| *state).map_err(closed)? {
            Some(signal) => cx.read(signal, |ui| *ui).map_err(closed),
            None => Ok(Ui {
                busy: true,
                insets: (0., 0.),
                player: None,
            }),
        }
    }
}

pub(super) fn start(
    cx: &mut Context<'_>,
    documents: Documents,
    handle: solor_platform::WindowHandle,
) -> (Option<Endpoint>, async_channel::Sender<Call>) {
    let (send, receive) = async_channel::bounded::<Call>(1);
    if documents.home.read_only() {
        // A phone has no editor. Leave the shared service unpolled so it
        // never opens an editing endpoint for the reader.
        return (None, send);
    }
    let endpoint = Endpoint(cx.signal(None));
    let service = documents.window.desktop.agent.clone();
    cx.spawn(move |_| async move {
        service.await;
        Ok(())
    });
    cx.spawn(move |cx| async move {
        let mut client = Client {
            window: documents.window.id.to_string(),
            handle,
            endpoint,
            documents,
            fonts: None,
        };
        while let Ok(call) = receive.recv().await {
            let result = client.dispatch(&cx, &call.pending, call.command).await;
            let _ = call.reply.try_send(result);
        }
        Ok(())
    });
    (Some(endpoint), send)
}

struct Client {
    window: String,
    handle: solor_platform::WindowHandle,
    endpoint: Endpoint,
    documents: Documents,
    fonts: Option<Vec<String>>,
}

fn closed(error: anyhow::Error) -> Error {
    Error::new("WINDOW_CLOSED", error.to_string())
}

fn editing(s: &Studio, index: usize) -> bool {
    s.tabs[index].editor().is_none() || s.tabs[index].pending_reload() || s.editing(index)
}

fn presentation(session: &Session) -> Value {
    let (status, agent, remaining) = session.status(Instant::now());
    json!({
        "presentation_id":session.id,
        "agent_name":agent,
        "exit_status":status,
        "remaining_seconds":remaining
    })
}

fn tab_info(s: &Studio, index: usize, busy: bool) -> Value {
    let tab = &s.tabs[index];
    let editor = tab.editor();
    let active = s.active == Some(index);
    json!({
        "tab_id":tab.token,"document_id":tab.document_id(),"title":tab.file.title,
        "path":tab.file.path,"active":active,"loaded":editor.is_some(),
        "loading":active && editor.is_none(),"checking_remote":tab.reloading || tab.pending_reload(),"saving":tab.saving,
        "closing":tab.closing,"error":tab.error,"ready":!busy && !tab.deleted && !editing(s,index),
        "session":editor.map(|e|tab.agent.scope(tab.document_id(),e)),"dirty":tab.dirty()
    })
}

impl Client {
    fn list(&self, s: &Studio, ui: Ui) -> Value {
        let busy = ui.busy || s.quitting;
        let tabs = (0..s.tabs.len())
            .map(|i| tab_info(s, i, busy))
            .collect::<Vec<_>>();
        json!({
            "window_id":self.window,"source":s.source_id(),"busy":busy,
            "active_tab_id":s.tab().map(|tab|tab.token),
            "tabs":tabs,"open_errors":s.open_errors
        })
    }

    fn describe(&self, s: &Studio, ui: Ui, presenting: Option<Session>) -> Value {
        let mut sessions = Vec::new();
        for (i, tab) in s.tabs.iter().enumerate() {
            let Some(e) = tab.editor() else { continue };
            let busy = ui.busy || s.quitting || tab.deleted || editing(s, i);
            let mut session = tab
                .agent
                .describe(tab.document_id(), &tab.file.title, e, busy);
            session["window_id"] = json!(self.window);
            session["tab_id"] = json!(tab.token);
            session["active"] = json!(s.active == Some(i));
            if let Some(p) = presenting
                .as_ref()
                .filter(|p| p.tab == tab.token && s.active == Some(i))
            {
                session["presentation"] = presentation(p);
            }
            sessions.push(session);
        }
        sessions.into()
    }

    fn request_exit(&self, cx: &AsyncContext, ui: Ui, request: &Request) -> Result<Value> {
        let params: protocol::RequestPresentationExit = protocol::parse(request.params.clone())?;
        let name = params.agent_name.trim();
        if name.is_empty() || name.chars().count() > 32 || name.chars().any(char::is_control) {
            return Err(Error::invalid(
                "agent_name must be a single line of 1 to 32 characters",
            ));
        }
        let token = cx
            .read(self.documents.state, |s| {
                let index = editor::session_index(s, request)?;
                let tab = &s.tabs[index];
                if s.active != Some(index) || tab.deleted {
                    return Err(Error::new("SESSION_CLOSED", "No matching active session"));
                }
                Ok(tab.token)
            })
            .map_err(closed)??;
        let ended = || {
            Error::new(
                "PRESENTATION_CLOSED",
                "Call session.describe for the current presentation",
            )
        };
        let player = ui.player.ok_or_else(ended)?;
        cx.update_in_place(player, |player| {
            let session = &mut player.as_mut().ok_or_else(ended)?.session;
            if session.tab != token || session.id.to_string() != params.presentation_id {
                return Err(ended());
            }
            session.request(name, Instant::now());
            Ok(presentation(session))
        })
        .map_err(closed)?
    }

    async fn dispatch(
        &mut self,
        cx: &AsyncContext,
        pending: &transport::Pending,
        command: Command<Host>,
    ) -> Result<Reply<Host>> {
        pending.check_deadline()?;
        let request = &pending.request;
        let state = self.documents.state;
        let mut ui = self.endpoint.ui(cx)?;
        ui.busy |= self.documents.window.transferring();
        let result = match command {
            Command::List { .. } => cx.read(state, |s| self.list(s, ui)).map_err(closed)?,
            Command::Describe => {
                let presenting = match ui.player {
                    Some(player) => cx
                        .read(player, |p| p.as_ref().map(|p| p.session.clone()))
                        .map_err(closed)?,
                    None => None,
                };
                cx.read(state, |s| self.describe(s, ui, presenting))
                    .map_err(closed)?
            }
            Command::Tab { operation, .. } => self.tab(cx, pending, operation, ui).await?,
            Command::Edit(_) if request.method == "presentation.request_exit" => {
                self.request_exit(cx, ui, request)?
            }
            Command::Edit(imports) => {
                if let Some(reply) = cx
                    .read(state, |s| editor::query(s, ui, request))
                    .map_err(closed)??
                {
                    return Ok(reply);
                }
                let apply = |ui, fonts: &[String]| {
                    cx.update_in_place(state, |s| {
                        editor::request(s, ui, request, imports.as_ref(), fonts)
                    })
                    .map_err(closed)?
                };
                let result = apply(ui, self.fonts.as_deref().unwrap_or_default());
                // Font validation precedes commit. Only scan when a named family was used.
                if self.fonts.is_none()
                    && result.as_ref().is_err_and(|e| e.code == "FONT_NOT_FOUND")
                {
                    let fonts = canvas::font_families()
                        .await
                        .map_err(|e| Error::new("FONT_NOT_FOUND", e.to_string()))?;
                    pending.check_deadline()?;
                    self.fonts = Some(fonts);
                    return apply(
                        self.endpoint.ui(cx)?,
                        self.fonts.as_deref().unwrap_or_default(),
                    );
                }
                return result;
            }
        };
        Ok(Reply::Ready(result))
    }

    fn check_tabs(&self, cx: &AsyncContext, ui: Ui) -> Result<()> {
        if ui.busy
            || self.documents.window.transferring()
            || cx
                .read(self.documents.state, |s| {
                    s.quitting
                        || s.active
                            .is_some_and(|i| s.tabs[i].editor().is_some() && editing(s, i))
                })
                .map_err(closed)?
        {
            return Err(Error::new(
                "BUSY",
                "Finish the current interaction before changing tabs",
            ));
        }
        Ok(())
    }

    async fn tab(
        &self,
        cx: &AsyncContext,
        pending: &transport::Pending,
        operation: Operation,
        ui: Ui,
    ) -> Result<Value> {
        let state = self.documents.state;
        let request = &pending.request;
        self.check_tabs(cx, ui)?;
        let index = match operation {
            Operation::Create(title) => {
                let (index, item) = cx
                    .update_in_place(state, |s| {
                        let item = s.create(title, None);
                        (s.tabs.len() - 1, item)
                    })
                    .map_err(closed)?;
                cx.extend(self.documents.headers, [item]).map_err(closed)?;
                index
            }
            Operation::Open(path) => {
                let imported = self
                    .documents
                    .import_external(cx, &path)
                    .await
                    .map_err(|e| Error::new("OPEN_FAILED", e.to_string()))?;
                pending.check_deadline()?;
                self.check_tabs(cx, self.endpoint.ui(cx)?)?;
                if self.documents.window.other_owner(&path).is_some()
                    || cx
                        .read(state, |s| {
                            s.tabs.iter().any(|t| t.matches_path(&path) && t.closing)
                        })
                        .map_err(closed)?
                {
                    return Err(Error::new("BUSY", "The existing tab is closing"));
                }
                let index = self
                    .documents
                    .open(cx, &path, imported, None)
                    .map_err(|e| Error::new("OPEN_FAILED", e.to_string()))?;
                cx.read(state, |s| s.request(super::Request::Change))
                    .map_err(closed)?;
                index
            }
            Operation::Target(id) => cx
                .update_in_place(state, |s| {
                    let index = s
                        .tabs
                        .iter()
                        .position(|t| t.token.to_string() == id)
                        .ok_or_else(|| {
                            Error::new("TAB_CLOSED", "Tab no longer exists; call tabs.list")
                        })?;
                    let tab = &mut s.tabs[index];
                    if tab.closing
                        || tab.reloading
                        || (s.active == Some(index) && tab.editor().is_none())
                    {
                        return Err(Error::new("BUSY", "Tab is loading or closing"));
                    }
                    match request.method.as_str() {
                        "tabs.activate" => s.activate(Some(index)),
                        "tabs.close" => {
                            let path = tab.file.path.clone();
                            tab.closing = true;
                            s.request(super::Request::Close(path));
                        }
                        "tabs.save" => {
                            if tab.deleted {
                                return Err(Error::new(
                                    "SESSION_CLOSED",
                                    "The document was deleted on the server",
                                ));
                            }
                            if tab.editor().is_none() {
                                return Err(Error::new(
                                    "BUSY",
                                    "Activate the tab to load it before saving",
                                ));
                            }
                            let path = tab.file.path.clone();
                            s.request(super::Request::Save(path));
                        }
                        _ => unreachable!(),
                    }
                    Ok(index)
                })
                .map_err(closed)??,
        };
        if matches!(
            request.method.as_str(),
            "tabs.create" | "tabs.open" | "tabs.activate"
        ) {
            self.handle.activate();
        }
        cx.read(state, |s| {
            json!({"window_id":self.window,"tab_id":s.tabs[index].token,
            "status":"accepted","tab":tab_info(s,index,false)})
        })
        .map_err(closed)
    }
}
