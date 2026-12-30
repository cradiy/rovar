#![cfg_attr(windows, windows_subsystem = "windows")]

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
#[cfg(target_family = "wasm")]
mod web;

#[solor_platform::main]
#[cfg(not(target_family = "wasm"))]
fn main() -> anyhow::Result<()> {
    #[cfg(any(unix, windows))]
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg.as_encoded_bytes().starts_with(b"-"))
        && rovar_agent::run_cli()?
    {
        return Ok(());
    }
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    configure_allocator();
    // Android returns from main once the Activity is mounted. The process
    // logger must survive that return and subsequent Activity recreation.
    #[cfg(target_os = "android")]
    {
        static LOGGING: std::sync::OnceLock<Option<rovar_storage::logging::Logging>> =
            std::sync::OnceLock::new();
        LOGGING.get_or_init(rovar_storage::logging::init);
    }
    #[cfg(not(target_os = "android"))]
    let _logging = rovar_storage::logging::init();
    pollster::block_on(storage::Library::open())
        .and_then(|startup| app::run(startup, solor::Ui::new()))
        .inspect_err(|error| log::error!("Rovar exited with an error: {error:#}"))
}

#[cfg(all(target_os = "linux", target_env = "gnu"))]
fn configure_allocator() {
    if std::env::var_os("MALLOC_MMAP_THRESHOLD_").is_some()
        || std::env::var("GLIBC_TUNABLES").is_ok_and(|v| {
            v.split(':')
                .any(|k| k.starts_with("glibc.malloc.mmap_threshold="))
        })
    {
        return;
    }
    // Keep large image decode buffers out of long-lived worker arenas.
    // SAFETY: the glibc allocator is configured before starting any workers.
    unsafe { libc::mallopt(libc::M_MMAP_THRESHOLD, 4 * 1024 * 1024) };
}

const WEB_SERVER: bool = cfg!(all(target_family = "wasm", feature = "web-server"));
const LOCAL_WEB: bool = cfg!(target_family = "wasm") && !WEB_SERVER;

#[cfg(target_family = "wasm")]
#[solor_platform::main]
fn main() {
    console_error_panic_hook::set_once();
    wasm_bindgen_futures::spawn_local(async {
        if let Err(error) = web::start().await {
            rovar_storage::browser::report_error(&format!("{error:#}"));
        }
    });
}
