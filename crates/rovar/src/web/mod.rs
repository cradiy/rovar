use rovar_storage::browser::{self, report_error};
pub use rovar_storage::browser::{flush_for_navigation, set_unsaved};
use std::{borrow::Cow, path::Path, sync::OnceLock};
use wasm_bindgen::prelude::*;

#[wasm_bindgen(module = "/src/web/storage.js")]
extern "C" {
    #[wasm_bindgen(catch, js_name = loadFonts)]
    async fn load_fonts_data() -> Result<js_sys::Array, JsValue>;
    fn downloadBytes(name: &str, bytes: &[u8]);
    #[wasm_bindgen(js_name = loginMotionAllowed)]
    pub fn login_motion_allowed() -> bool;
}
static FONTS: OnceLock<Vec<Vec<u8>>> = OnceLock::new();
pub fn fonts() -> &'static [Vec<u8>] {
    FONTS.get().map(Vec::as_slice).unwrap_or_default()
}
pub fn load_fonts(cx: &mut gpui::App) {
    let _ = cx
        .text_system()
        .add_fonts(fonts().iter().cloned().map(Cow::Owned).collect());
}
pub fn start() {
    console_error_panic_hook::set_once();
    gpui_web::init_logging();
    wasm_bindgen_futures::spawn_local(async {
        let result = async {
            browser::open().await.map_err(anyhow::Error::msg)?;
            let fonts = load_fonts_data()
                .await
                .map_err(browser::message)
                .map_err(anyhow::Error::msg)?;
            let _ = FONTS.set(
                fonts
                    .iter()
                    .map(|f| js_sys::Uint8Array::new(&f).to_vec())
                    .collect(),
            );
            crate::app::start();
            browser::editor_ready();
            Ok::<_, anyhow::Error>(())
        }
        .await;
        if let Err(error) = result {
            report_error(&error.to_string());
        }
    });
}

pub fn download(path: &Path) -> anyhow::Result<()> {
    let bytes = rovar_storage::fs::read(path)?;
    downloadBytes(
        &path.file_name().unwrap_or_default().to_string_lossy(),
        &bytes,
    );
    rovar_storage::fs::remove_file(path)?;
    Ok(())
}
