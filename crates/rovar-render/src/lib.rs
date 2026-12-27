use std::cell::RefCell;
use wasm_bindgen::prelude::*;

thread_local! {
    static OPTIONS: RefCell<resvg::usvg::Options<'static>> = RefCell::new({
        let mut options = resvg::usvg::Options::default();
        options.fontdb_mut().set_serif_family("IBM Plex Sans");
        options.fontdb_mut().set_sans_serif_family("IBM Plex Sans");
        options
    });
}

#[wasm_bindgen]
pub fn add_font(bytes: Vec<u8>) {
    OPTIONS.with(|options| options.borrow_mut().fontdb_mut().load_font_data(bytes));
}

#[wasm_bindgen]
pub fn import_svg(bytes: &[u8]) -> Result<String, JsValue> {
    OPTIONS.with(|options| {
        let mut options = options.borrow_mut();
        options.image_href_resolver.resolve_string = Box::new(|_, _| None);
        let svg = rovar_svg::parse(bytes, &options).map_err(|error| JsValue::from_str(&error))?;
        serde_json::to_string(&svg).map_err(|error| JsValue::from_str(&error.to_string()))
    })
}

#[wasm_bindgen]
pub fn render(
    svg: &str,
    width: u32,
    height: u32,
    scale: f32,
    preview: bool,
    vector: bool,
) -> Result<Vec<u8>, JsValue> {
    OPTIONS.with(|options| {
        rovar_svg::render(
            svg,
            [width, height],
            scale,
            preview,
            vector,
            &options.borrow(),
        )
        .map_err(|error| JsValue::from_str(&error))
    })
}
