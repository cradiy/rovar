use super::{Command, Error, Host, Operation, Reply, Result, transport};
use crate::{app::windows::Desktop, media};
use async_channel::Sender;
use futures_util::{
    FutureExt,
    future::{LocalBoxFuture, Shared, join_all},
};
use serde_json::{Value, json};
use std::rc::Weak;

pub(in crate::app) struct Call {
    pub(super) pending: transport::Pending,
    pub(super) command: Command<Host>,
    pub(super) reply: Sender<Result<Reply<Host>>>,
}

// Every window drives the same foreground future. Closing the first window must
// neither disconnect the other editors nor reset the idempotency receipts.
pub(in crate::app) type Service = Shared<LocalBoxFuture<'static, ()>>;

pub(in crate::app) fn service(desktop: Weak<Desktop>) -> Service {
    async move {
        let started = solor_io::run_blocking(|| transport::listen(&transport::directory())).await;
        let (server, requests) = match started.map_err(anyhow::Error::from).and_then(|s| s) {
            Ok(ready) => ready,
            Err(error) => {
                log::error!("Could not start agent endpoint: {error:#}");
                return;
            }
        };
        log::info!("Agent endpoint started");
        rovar_agent::run::<Host>(
            requests,
            server.stop.clone(),
            async |pending, command| route(&desktop, pending, command).await,
            media::import,
        )
        .await;
    }
    .boxed_local()
    .shared()
}

fn closed() -> Error {
    Error::new("WINDOW_CLOSED", "Window no longer exists; call tabs.list")
}

async fn send(
    window: Sender<Call>,
    pending: &transport::Pending,
    command: Command<Host>,
) -> Result<Reply<Host>> {
    let (reply, result) = async_channel::bounded(1);
    window
        .try_send(Call {
            pending: pending.clone(),
            command,
            reply,
        })
        .map_err(|_| closed())?;
    result.recv().await.map_err(|_| closed())?
}

async fn route(
    desktop: &Weak<Desktop>,
    pending: &transport::Pending,
    command: Command<Host>,
) -> Result<Reply<Host>> {
    let recipients = {
        let desktop = desktop.upgrade().ok_or_else(closed)?;
        let windows = desktop.windows.borrow();
        let target = match &command {
            Command::Describe | Command::List { .. } => None,
            Command::Tab {
                window_id,
                operation,
            } => {
                let id = window_id
                    .parse::<u64>()
                    .ok()
                    .filter(|id| windows.contains_key(id))
                    .ok_or_else(closed)?;
                Some(match operation {
                    Operation::Open(path) => desktop.owner(path).unwrap_or(id),
                    _ => id,
                })
            }
            Command::Edit(_) => Some(
                pending
                    .request
                    .session_id
                    .as_deref()
                    .and_then(|id| desktop.session_owner(id))
                    .ok_or_else(|| {
                        Error::new(
                            "SESSION_CLOSED",
                            "No matching loaded session; call session.describe",
                        )
                    })?,
            ),
        };
        if let Some(id) = target {
            vec![windows.get(&id).ok_or_else(closed)?.agent.clone()]
        } else {
            windows
                .values()
                .map(|window| window.agent.clone())
                .collect()
        }
    };
    let responses = match command {
        Command::List { remaining } => {
            let calls = recipients
                .into_iter()
                .map(|window| send(window, pending, Command::List { remaining }));
            let mut windows = Vec::new();
            for reply in join_all(calls).await {
                windows.push(reply?.finish()?);
            }
            json!({"windows":windows, "remaining_tab_receipts":remaining})
        }
        Command::Describe => {
            let calls = recipients
                .into_iter()
                .map(|window| send(window, pending, Command::Describe));
            let mut sessions = Vec::new();
            for reply in join_all(calls).await {
                if let Value::Array(mut entries) = reply?.finish()? {
                    sessions.append(&mut entries);
                }
            }
            Value::Array(sessions)
        }
        _ => {
            return send(
                recipients.into_iter().next().ok_or_else(closed)?,
                pending,
                command,
            )
            .await;
        }
    };
    Ok(Reply::Ready(responses))
}
