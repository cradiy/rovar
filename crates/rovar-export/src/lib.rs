//! Export planning and vector composition shared by the editor hosts.
mod job;
mod snapshot;
mod svg;

use anyhow::Result;
use rovar_core::asset::{AssetSource, FileAsset};
use std::sync::Arc;

pub use job::{Job, numbered_filename};
pub use snapshot::Snapshot;
pub use svg::{Output, Scene, glow};

type Asset<B> = Arc<FileAsset<<B as Backend>::Source, <B as Backend>::Content>>;
type Page<B> = rovar_core::document::Page<Asset<B>>;

pub enum Glyphs<'a> {
    Text {
        family: String,
        text: &'a str,
    },
    /// Positioned outlines in the local coordinate space of the text box.
    Path(String),
}

/// The host supplies decoded images, text runs and the rasterizer.
pub trait Backend {
    type Source;
    type Content;
    type Options;
    type Run: Clone;

    fn image_uri(source: &AssetSource<Self::Source>, output: Output) -> Result<String>;
    fn glyphs(fragment: &rovar_core::text::layout::TextFragment<Self::Run>) -> Result<Glyphs<'_>>;
    fn options(with_text: bool) -> Result<Self::Options>;
    fn render(
        svg: &str,
        size: [u32; 2],
        scale: f32,
        vector: bool,
        options: &Self::Options,
    ) -> Result<Vec<u8>>;
}
