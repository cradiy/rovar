#[cfg(any(unix, windows))]
mod agent;
mod app;
mod asset;
mod document;
mod editor;
mod i18n;
mod platform;
mod remote;
mod render;
mod scene;
mod settings;
mod svg;
mod ui;

pub fn run() {
    #[cfg(any(unix, windows))]
    agent::run();
    #[cfg(not(any(unix, windows)))]
    app::start();
}
