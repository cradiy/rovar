//! The browser workspace is shared by both front ends on the same origin.
use std::sync::atomic::{AtomicBool, Ordering};
use wasm_bindgen::prelude::*;

#[wasm_bindgen(module = "/src/browser.js")]
extern "C" {
    #[wasm_bindgen(catch)]
    async fn initialize() -> Result<js_sys::Array, JsValue>;
    #[wasm_bindgen(catch)]
    async fn persist(changes: js_sys::Array) -> Result<(), JsValue>;
    #[wasm_bindgen(js_name = reportError)]
    pub fn report_error(message: &str);
    #[wasm_bindgen(js_name = editorReady)]
    pub fn editor_ready();
    #[wasm_bindgen(js_name = clearStorageError)]
    fn clear_storage_error();
    fn watch(dirty: &js_sys::Function, save: &js_sys::Function);
}

static UNSAVED: AtomicBool = AtomicBool::new(false);
static SAVE_FAILED: AtomicBool = AtomicBool::new(false);
pub fn set_unsaved(unsaved: bool) {
    UNSAVED.store(unsaved, Ordering::Relaxed);
}

pub fn message(error: JsValue) -> String {
    error
        .as_string()
        .or_else(|| {
            js_sys::Reflect::get(&error, &JsValue::from_str("message"))
                .ok()?
                .as_string()
        })
        .unwrap_or_else(|| "Browser storage is unavailable.".into())
}

pub async fn open() -> Result<(), String> {
    let entries = initialize().await.map_err(message)?;
    let files = entries
        .iter()
        .map(|entry| {
            let entry = js_sys::Array::from(&entry);
            let key = entry
                .get(0)
                .as_string()
                .ok_or("Invalid workspace file key")?;
            Ok((key, js_sys::Uint8Array::new(&entry.get(1)).to_vec()))
        })
        .collect::<Result<_, &str>>()?;
    crate::restore(files);

    let dirty = Closure::<dyn Fn() -> bool>::new(|| {
        crate::has_pending() || UNSAVED.load(Ordering::Relaxed)
    });
    let save = Closure::<dyn Fn() -> js_sys::Promise>::new(|| {
        wasm_bindgen_futures::future_to_promise(async {
            flush_workspace().await;
            Ok(JsValue::UNDEFINED)
        })
    });
    watch(
        dirty.as_ref().unchecked_ref(),
        save.as_ref().unchecked_ref(),
    );
    dirty.forget();
    save.forget();
    Ok(())
}

async fn flush_workspace() {
    let (revision, changes) = crate::pending();
    if changes.is_empty() {
        return;
    }
    let entries = js_sys::Array::new();
    for (name, bytes) in changes {
        let entry = js_sys::Array::new();
        entry.push(&name.into());
        entry.push(
            &bytes
                .map(|b| JsValue::from(js_sys::Uint8Array::from(b.as_slice())))
                .unwrap_or(JsValue::NULL),
        );
        entries.push(&entry);
    }
    match persist(entries).await {
        Ok(()) => {
            crate::acknowledge(revision);
            if SAVE_FAILED.swap(false, Ordering::Relaxed) {
                clear_storage_error();
            }
        }
        Err(error) => {
            if !SAVE_FAILED.swap(true, Ordering::Relaxed) {
                log::error!("Could not save browser workspace: {}", message(error));
                report_error(rovar_i18n::t("web-save-failed"));
            }
        }
    }
}

pub async fn flush_for_navigation() -> bool {
    // Closing tabs and acknowledging a server save can enqueue another write
    // while IndexedDB is committing the previous snapshot.
    for _ in 0..20 {
        flush_workspace().await;
        if !crate::has_pending() {
            return true;
        }
        if SAVE_FAILED.load(Ordering::Relaxed) {
            return false;
        }
    }
    false
}
