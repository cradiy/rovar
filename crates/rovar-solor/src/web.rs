use crate::{app, storage};
use anyhow::Result;
use solor::{Fonts, Ui};
use std::sync::OnceLock;
use web_sys::{HtmlCanvasElement, wasm_bindgen::JsCast};

const FONTS: [&[u8]; 5] = [
    include_bytes!("../../../web/fonts/IBMPlexSans-Regular.ttf"),
    include_bytes!("../../../web/fonts/IBMPlexSans-SemiBold.ttf"),
    include_bytes!("../../../web/fonts/Lilex-Regular.ttf"),
    include_bytes!("../../../web/fonts/NotoSansCJKsc-Regular.otf"),
    include_bytes!("../../../web/fonts/NotoSansSymbols2-Regular.ttf"),
];

static FAMILIES: OnceLock<Vec<String>> = OnceLock::new();

pub async fn start() -> Result<()> {
    rovar_storage::browser::open()
        .await
        .map_err(anyhow::Error::msg)?;
    let startup = storage::Library::open().await?;
    let mut fonts = Fonts::empty();
    for bytes in FONTS {
        solor_platform::register_font(&mut fonts, bytes.to_vec()).await?;
    }
    fonts.set_default_family("IBM Plex Sans")?;
    let _ = FAMILIES.set(fonts.families().into_iter().map(str::to_owned).collect());
    app::run(startup, Ui::with_fonts(fonts))?;
    rovar_storage::browser::editor_ready();
    // Solor can route keys to the initial text field once the page owns focus.
    if let Some(document) = web_sys::window().and_then(|w| w.document())
        && document.active_element() == document.body().map(Into::into)
        && let Some(canvas) = document.get_element_by_id("solor-canvas")
        && let Some(canvas) = canvas.dyn_ref::<HtmlCanvasElement>()
        && let Err(error) = canvas.focus()
    {
        log::debug!("Cannot focus the editor canvas: {error:?}");
    }
    Ok(())
}

pub async fn stage_archive(
    file: &solor_io::FileHandle,
) -> Result<rovar_storage::tempfile::TempPath> {
    let path = rovar_storage::tempfile::NamedTempFile::new()?.into_temp_path();
    let mut input = file.open_read().await?;
    let mut out = storage::file(&*path)
        .open_write(solor_io::WriteOptions::truncate())
        .await?;
    while let Some(chunk) = input.read_chunk().await? {
        out.write_all(&chunk).await?;
    }
    input.close().await?;
    out.close().await?;
    Ok(path)
}

pub fn font_families() -> Vec<String> {
    FAMILIES.get().cloned().unwrap_or_default()
}

pub fn with_preview_ui<T>(render: impl FnOnce(&mut Ui) -> Result<T>) -> Result<T> {
    // Keep the offscreen shaper between saves without retaining a mounted document.
    thread_local! {
        static PREVIEWS: std::cell::RefCell<Option<Ui>> = const { std::cell::RefCell::new(None) };
    }
    PREVIEWS.with_borrow_mut(|ui| {
        if ui.is_none() {
            let mut fonts = Fonts::empty();
            for bytes in FONTS {
                fonts.add_font(bytes.to_vec())?;
            }
            fonts.set_default_family("IBM Plex Sans")?;
            *ui = Some(Ui::with_fonts(fonts));
        }
        render(ui.as_mut().expect("preview renderer"))
    })
}

pub fn svg_fonts(options: &mut resvg::usvg::Options<'_>) {
    options.font_family = "IBM Plex Sans".into();
    for bytes in FONTS {
        options.fontdb_mut().load_font_data(bytes.to_vec());
    }
}
