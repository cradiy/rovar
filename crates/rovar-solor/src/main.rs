use solor::{Ui, px};
use solor_platform::{Renderer, WindowOptions, run_window_with};

mod app;
mod assets;
mod canvas;
mod chrome;
mod document;
mod export;
mod home;
mod inspector;
mod layers;
mod media;
mod present;
mod servers;
mod settings;
mod storage;
mod ui;

#[solor_platform::main]
fn main() -> anyhow::Result<()> {
    #[cfg(not(target_family = "wasm"))]
    let _logging = rovar_storage::logging::init();
    let library = pollster::block_on(storage::Library::open())?;
    let mode = chrome::Mode::from_config(&library.config);
    let options = WindowOptions::new("Rovar")
        .app_id("rovar")
        .size(px(1280.), px(800.))
        .min_size(px(840.), px(520.))
        .decorations(mode == chrome::Mode::System)
        .renderer(Renderer::Gpu);
    run_window_with(options, Ui::new().with_assets(ui::Icons), |window| {
        app::workspace(chrome::Frame { window, mode }, library)
    })
}
