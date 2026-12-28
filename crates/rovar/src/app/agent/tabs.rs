use super::*;
use rovar_agent::Operation;
use serde_json::Value;

pub(super) fn blocked(studio: &Studio) -> bool {
    studio.closing
        || studio.comparison.is_some()
        || studio.strip.drag.is_some()
        || studio.dragging.is_some()
        || !studio.open_errors.is_empty()
        || studio.preferences.is_some()
        || studio.update_prompt.is_some()
        || studio.renaming.is_some()
        || studio.deleting_document.is_some()
        || studio.server_action.is_some()
        || studio.signing_out
}

fn describe_tab(
    tab: &Tab,
    active: Option<usize>,
    blocked: bool,
    window: &Window,
    cx: &gpui::App,
) -> Value {
    let editor = tab.editor.as_ref().map(|editor| editor.read(cx));
    json!({
        "tab_id": tab.token.to_string(), "document_id": tab.document_id,
        "title": tab.file.title, "path": tab.file.path, "active": active == Some(tab.token),
        "loaded": tab.editor.is_some(), "loading": tab.loading,
        "checking_remote": tab.checking_remote, "saving": tab.saving,
        "closing": tab.close_after_save, "error": tab.error,
        "ready": !blocked && !tab.loading && !tab.checking_remote && !tab.close_after_save
            && editor.is_some_and(|editor| !editor.agent_busy(window, cx)),
        "session": editor.map(|editor| editor.agent_scope(&tab.document_id)),
        "dirty": tab.editor.as_ref().is_some_and(|editor| {
            tab.needs_upgrade || tab.saved_revision != Some(editor.read(cx).document_revision())
        }),
    })
}

pub(super) fn list(remaining: usize, cx: &mut gpui::App) -> Value {
    let mut windows = Vec::new();
    for handle in cx
        .windows()
        .into_iter()
        .filter_map(|w| w.downcast::<Studio>())
    {
        let _ = handle.update(cx, |studio, window, cx| {
            windows.push(json!({
                "window_id": studio.window_id.to_string(),
                "source": studio.source, "busy": blocked(studio),
                "active_tab_id": studio.active.map(|token| token.to_string()),
                "tabs": studio.tabs.iter().map(|tab| describe_tab(tab, studio.active, blocked(studio), window, cx)).collect::<Vec<_>>(),
                "open_errors": studio.open_errors.iter().map(|error| json!({
                    "tab_id": error.token.to_string(), "title": error.title, "message": error.detail,
                })).collect::<Vec<_>>(),
            }));
        });
    }
    windows.sort_by(|a, b| a["window_id"].as_str().cmp(&b["window_id"].as_str()));
    json!({"windows": windows, "remaining_tab_receipts": remaining})
}

pub(super) fn execute(
    request: &Request,
    mut window_id: String,
    operation: Operation,
    cx: &mut gpui::App,
) -> protocol::Result<Value> {
    let handles = cx
        .windows()
        .into_iter()
        .filter_map(|w| w.downcast::<Studio>())
        .collect::<Vec<_>>();
    let find_window = |id: &str| {
        handles
            .iter()
            .find(|h| h.window_id().as_u64().to_string() == id)
            .copied()
    };
    let mut handle = find_window(&window_id)
        .ok_or_else(|| Error::new("WINDOW_CLOSED", "Window no longer exists; call tabs.list"))?;
    // Match UI behavior: opening an already-open file activates its owning window.
    if let Operation::Open(path) = &operation {
        for candidate in &handles {
            let found = candidate
                .update(cx, |studio, _, _| {
                    studio.tabs.iter().any(|tab| &tab.file.path == path)
                })
                .unwrap_or(false);
            if found {
                handle = *candidate;
                window_id = handle.window_id().as_u64().to_string();
                break;
            }
        }
    }
    handle.update(cx, |studio, window, cx| {
        if blocked(studio) {
            return Err(Error::new("BUSY", "Window has a pending dialog, drag, comparison, or close"));
        }
        let token = match operation {
            Operation::Create(title) => {
                studio.new_named_document(title, window, cx);
                studio.active.ok_or_else(|| Error::new("BUSY", "Could not create document"))?
            }
            Operation::Open(path) => {
                if studio.tabs.iter().any(|tab| tab.file.path == path && tab.close_after_save) {
                    return Err(Error::new("BUSY", "The existing tab is closing"));
                }
                studio.open_path(path, window, cx);
                studio.active.ok_or_else(|| Error::new("OPEN_FAILED", "Could not open document"))?
            }
            Operation::Target(id) => {
                let tab = studio.tabs.iter_mut().find(|tab| tab.token.to_string() == id)
                    .ok_or_else(|| Error::new("TAB_CLOSED", "Tab no longer exists; call tabs.list"))?;
                let token = tab.token;
                if tab.close_after_save || tab.loading || tab.checking_remote {
                    return Err(Error::new("BUSY", "Tab is loading, checking remote state, or closing"));
                }
                match request.method.as_str() {
                    "tabs.activate" => studio.select_tab(Some(token), window, cx),
                    "tabs.close" => studio.close_tab(token, window, cx),
                    "tabs.save" => {
                        let editor = tab.editor.clone().ok_or_else(|| Error::new("BUSY", "Activate the tab to load it before saving"))?;
                        editor.update(cx, |editor, cx| editor.suspend(window, cx));
                        tab.save_requested = true;
                        studio.save_tab(token, window, cx);
                    }
                    _ => unreachable!(),
                }
                token
            }
        };
        if matches!(request.method.as_str(), "tabs.create" | "tabs.open" | "tabs.activate") {
            window.activate_window();
        }
        Ok(json!({"window_id":window_id,"tab_id":token.to_string(),"status":"accepted",
            "tab":studio.tabs.iter().find(|tab| tab.token == token).map(|tab| describe_tab(tab, studio.active, blocked(studio), window, cx))}))
    }).map_err(|e| Error::new("WINDOW_CLOSED", e.to_string()))?
}
