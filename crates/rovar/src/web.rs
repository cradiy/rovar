use crate::{app, storage};
use anyhow::Result;
use solor::{TextShaper, Ui};
use std::cell::{Cell, OnceCell};
use web_sys::{
    AddEventListenerOptions, Event, HtmlCanvasElement, KeyboardEvent, WheelEvent,
    wasm_bindgen::{JsCast, closure::Closure},
};

thread_local! {
    // Offscreen covers use the same browser layout engine as the mounted canvas.
    static SHAPER: OnceCell<TextShaper> = const { OnceCell::new() };
    static CONTROL_DOWN: Cell<bool> = const { Cell::new(false) };
    static LINUX_CHROMIUM: bool = web_sys::window()
        .and_then(|w| w.navigator().user_agent().ok())
        .is_some_and(|ua| ua.contains("Linux") && ua.contains("Chrome/") && !ua.contains("Android"));
}

pub fn text_shaper() -> TextShaper {
    SHAPER.with(|shaper| shaper.get().expect("browser UI initialized").clone())
}

pub fn supports_local_fonts() -> bool {
    web_sys::window().is_some_and(|window| {
        js_sys::Reflect::has(&window, &"queryLocalFonts".into()).unwrap_or(false)
    })
}

// The pointer may enter the canvas with Ctrl already held outside this tab.
pub fn track_control(modifiers: solor::pointer::Modifiers) {
    CONTROL_DOWN.set(modifiers.control);
}

// A browser pinch sets ctrlKey without a Control key press. Leave those events
// unconsumed so Solor can deliver the actual pinch ratio through on_pinch.
pub fn canvas_scroll_y(event: &solor::pointer::ScrollEvent) -> Option<f32> {
    let delta = event.delta.y.get();
    if !event.pointer.sample.modifiers.control {
        return Some(delta);
    }
    if !CONTROL_DOWN.get() {
        return None;
    }
    if LINUX_CHROMIUM.with(|&enabled| enabled)
        && let Some(window) = web_sys::window()
    {
        // Convert CSS pixels back to the finger axis units used by the Wayland editor.
        const DEVICE_PIXELS_PER_AXIS_UNIT: f32 = 12.;
        return Some(delta * window.device_pixel_ratio() as f32 / DEVICE_PIXELS_PER_AXIS_UNIT);
    }
    Some(delta)
}

fn bind_canvas_input(canvas: &HtmlCanvasElement) -> Result<()> {
    if let Some(window) = web_sys::window() {
        let control = Closure::<dyn Fn(Event)>::new(|event: Event| {
            CONTROL_DOWN.set(
                event
                    .dyn_ref::<KeyboardEvent>()
                    .is_some_and(KeyboardEvent::ctrl_key),
            );
        })
        .into_js_value();
        for name in ["keydown", "keyup", "blur"] {
            window
                .add_event_listener_with_callback(name, control.unchecked_ref())
                .map_err(|error| anyhow::anyhow!("Cannot register {name}: {error:?}"))?;
        }
    }
    // The app owns the canvas context menu and zoom, including over overlays.
    let prevent = Closure::<dyn Fn(Event)>::new(|event: Event| {
        if !event.default_prevented()
            && event
                .dyn_ref::<WheelEvent>()
                .is_none_or(|wheel| wheel.ctrl_key())
        {
            event.prevent_default();
        }
    })
    .into_js_value();
    let options = AddEventListenerOptions::new();
    options.set_passive(false);
    for name in [
        "contextmenu",
        "wheel",
        "gesturestart",
        "gesturechange",
        "gestureend",
    ] {
        canvas
            .add_event_listener_with_callback_and_add_event_listener_options(
                name,
                prevent.unchecked_ref(),
                &options,
            )
            .map_err(|error| anyhow::anyhow!("Cannot register {name}: {error:?}"))?;
    }
    Ok(())
}

pub async fn start() -> Result<()> {
    let document = web_sys::window().and_then(|w| w.document());
    if let Some(document) = &document {
        document.set_title("Rovar");
    }
    rovar_storage::browser::open()
        .await
        .map_err(anyhow::Error::msg)?;
    let startup = storage::Library::open().await?;
    let ui = Ui::new();
    SHAPER.with(|shaper| shaper.set(ui.text_shaper()).expect("one browser UI"));
    app::run(startup, ui)?;
    // Solor can route keys to the initial text field once the page owns focus.
    if let Some(document) = document
        && let Some(canvas) = document.get_element_by_id("solor-canvas")
        && let Some(canvas) = canvas.dyn_ref::<HtmlCanvasElement>()
    {
        bind_canvas_input(canvas)?;
        let _ = canvas.set_attribute("aria-label", "Rovar");
        if document.active_element() == document.body().map(Into::into)
            && let Err(error) = canvas.focus()
        {
            log::debug!("Cannot focus the editor canvas: {error:?}");
        }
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
