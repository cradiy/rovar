use crate::{
    editor::{Import, Media, Prepared},
    imports::{self, Input},
    protocol::{self, CreateTab, Error, OpenTab, Reply, Request, Result, TabTarget},
    transport::{self, Pending},
};
use futures_channel::mpsc;
use futures_util::StreamExt;
use rovar_export::Backend;
use serde_json::{Value, json};
use solor_base::Instant;
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

pub enum Command<B: Backend> {
    List {
        remaining: usize,
    },
    Tab {
        window_id: String,
        operation: Operation,
    },
    Describe,
    Edit(Option<Prepared<B>>),
}

pub enum Operation {
    Create(Option<String>),
    Open(PathBuf),
    Target(String),
}

type Receipts = HashMap<String, (Request, Value)>;

/// Each host executes only the window-bound part of a request on its UI thread.
pub async fn run<B: Backend<Content: Media> + 'static>(
    mut requests: mpsc::Receiver<Pending>,
    stop: Arc<AtomicBool>,
    mut dispatch: impl AsyncFnMut(&Pending, Command<B>) -> Result<Reply<B>>,
    load: impl AsyncFn(Input) -> anyhow::Result<Import<B>>,
) where
    rovar_export::Job<B>: Send,
{
    let mut tabs = Receipts::new();
    while let Some(pending) = requests.next().await {
        let started = Instant::now();
        let request = &pending.request;
        let result = async {
            if request.request_id.is_empty() || request.request_id.len() > 128 {
                return Err(Error::invalid("request_id must contain 1 to 128 bytes"));
            }
            let mut send = async |command| {
                if stop.load(Ordering::Acquire) {
                    return Err(Error::new("SESSION_CLOSED", "Editor endpoint has closed"));
                }
                pending.check_deadline()?;
                dispatch(&pending, command).await
            };
            match request.method.as_str() {
                "schema.get" => {
                    let params: protocol::Schema = protocol::parse(request.params.clone())?;
                    protocol::schema(params.method.as_deref())
                }
                "session.describe" => {
                    let _: protocol::Empty = protocol::parse(request.params.clone())?;
                    send(Command::Describe).await?.finish().map(describe)
                }
                method if method.starts_with("tabs.") => {
                    tab_command(request, &mut tabs, send).await
                }
                _ => {
                    let mut reply = send(Command::Edit(None)).await?;
                    if let Reply::PrepareImports(sources) = reply {
                        let assets = imports::prepare::<B>(sources, &load).await?;
                        // Re-enter the host so the document, revision and busy state are checked again.
                        reply = send(Command::Edit(Some(assets))).await?;
                    }
                    match reply {
                        Reply::Ready(value) => Ok(value),
                        job => solor_io::run_blocking(move || job.finish())
                            .await
                            .map_err(|e| Error::new("INTERNAL", e.to_string()))?,
                    }
                }
            }
        }
        .await;
        match &result {
            Ok(_) => log::debug!(
                "Agent request method={} id={} elapsed_ms={}",
                request.method,
                request.request_id,
                started.elapsed().as_millis()
            ),
            Err(error) => log::warn!(
                "Agent request failed method={} id={} elapsed_ms={} code={} message={}",
                request.method,
                request.request_id,
                started.elapsed().as_millis(),
                error.code,
                error.message
            ),
        }
        let _ = pending.reply.send(protocol::response(request, result));
    }
}

async fn tab_command<B: Backend>(
    request: &Request,
    receipts: &mut Receipts,
    send: impl AsyncFnOnce(Command<B>) -> Result<Reply<B>>,
) -> Result<Value> {
    if request.session_id.is_some() || request.document_id.is_some() {
        return Err(Error::invalid(
            "Tab methods use window_id/tab_id in params, without document/session scope",
        ));
    }
    if request.method == "tabs.list" {
        let _: protocol::Empty = protocol::parse(request.params.clone())?;
        return send(Command::List {
            remaining: protocol::MAX_RECEIPTS - receipts.len(),
        })
        .await?
        .finish();
    }
    // Retry before resolving paths: the original file may have moved since the request.
    if let Some((previous, value)) = receipts.get(&request.request_id) {
        return if previous == request {
            Ok(value.clone())
        } else {
            Err(Error::new(
                "REQUEST_ID_REUSED",
                "Use a new request_id for a different tab operation",
            ))
        };
    }
    if receipts.len() >= protocol::MAX_RECEIPTS {
        return Err(Error::new(
            "RECEIPT_LIMIT",
            "Tab operation receipt limit reached for this process",
        ));
    }
    if serde_json::to_vec(request)
        .map_err(|e| Error::invalid(e.to_string()))?
        .len()
        > 16 * 1024
    {
        return Err(Error::invalid("Tab requests must not exceed 16 KiB"));
    }
    let (window_id, operation) = match request.method.as_str() {
        "tabs.create" => {
            let params: CreateTab = protocol::parse(request.params.clone())?;
            if params
                .title
                .as_ref()
                .is_some_and(|t| t.trim().is_empty() || t.len() > 256)
            {
                return Err(Error::invalid(
                    "title must contain 1 to 256 bytes and not be blank",
                ));
            }
            (params.window_id, Operation::Create(params.title))
        }
        "tabs.open" => {
            let params: OpenTab = protocol::parse(request.params.clone())?;
            if !params.path.is_absolute()
                || !params
                    .path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("rovar"))
            {
                return Err(Error::invalid("path must be an absolute .rovar file path"));
            }
            let path = solor_io::run_blocking(move || {
                let path = params
                    .path
                    .canonicalize()
                    .map_err(|e| Error::new("OPEN_FAILED", e.to_string()))?;
                if solor_io::open_regular_file(&path).is_err() {
                    return Err(Error::invalid("path must name a file"));
                }
                Ok(path)
            })
            .await
            .map_err(|e| Error::new("OPEN_FAILED", e.to_string()))??;
            (params.window_id, Operation::Open(path))
        }
        "tabs.activate" | "tabs.close" | "tabs.save" => {
            let params: TabTarget = protocol::parse(request.params.clone())?;
            (params.window_id, Operation::Target(params.tab_id))
        }
        _ => return Err(Error::new("UNSUPPORTED", "Unknown tab method")),
    };
    let value = send(Command::Tab {
        window_id,
        operation,
    })
    .await?
    .finish()?;
    receipts.insert(request.request_id.clone(), (request.clone(), value.clone()));
    Ok(value)
}

fn describe(sessions: Value) -> Value {
    json!({"sessions":sessions,"capabilities":{
        "methods":["session.describe","schema.get","presentation.request_exit","tabs.list","tabs.create","tabs.open","tabs.activate","tabs.close","tabs.save","pages.list","pages.apply","pages.activate","colors.list","components.list","nodes.get","nodes.find","document.apply","document.undo","document.redo","canvas.capture","selection.set","canvas.focus","canvas.fit"],
        "page_operations":["create","duplicate","rename","delete","reorder"],
        "create_types":["frame","rectangle","ellipse","bezier","text","group"],
        "operations":["create","update","delete","set_interaction","set_start_frame","set_prototype","import","replace_source",
            "duplicate","reparent","set_mask","set_boolean","create_component","instantiate_component","detach_component","edit_text",
            "create_color_style","update_color_style","delete_color_style","bind_color_style",
            "create_variant_set","add_variant","rename_variant_set","rename_variant","switch_variant","reset_component"],
        "import_types":["image","svg","video","audio"],
        "import_data_types":["image","svg"],"max_import_data_bytes":imports::MAX_DATA_BYTES,
        "appearance_properties":["fills","strokes","effects","blend"],
        "fill_paints":["solid","gradient","points","image"],"stroke_paints":["solid","gradient"],
        "max_effects":rovar_core::effects::MAX_EFFECTS,
        "text_offset_unit":"unicode_scalar","layout_directions":["horizontal","vertical","grid"],
        "sizing_modes":["fixed","hug","fill"],"max_grid_tracks":rovar_core::auto_layout::MAX_GRID_TRACKS,
        "interaction_triggers":["click","hover"],
        "interaction_actions":["none","navigate","back","open_overlay","close_overlay","change_variant","media","set_property","scroll_to","multiple"],
        "prototype_easings":["linear","ease_in","ease_out","ease_in_out"],
        "prototype_transition_effects":["slide","push","zoom_in","zoom_out","rotate","flip","iris","blinds","pixelate","noise"],
        "prototype_scroll_axes":["none","vertical","horizontal","both"],
        "coordinates":"page","atomic_apply":true,"undo":"one apply per undo entry",
        "max_operations":protocol::MAX_OPERATIONS,"max_read_nodes":protocol::MAX_NODES,
        "max_apply_receipts":protocol::MAX_RECEIPTS,"max_request_bytes":transport::MAX_REQUEST_BYTES,
        "max_receipt_bytes":protocol::MAX_RECEIPT_BYTES,
        "capture_renderer":"export","capture_media":false,
        "scope":"all pages in loaded tabs; view operations require the active tab and page","assets_import":true
    }})
}
