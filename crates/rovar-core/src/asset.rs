use crate::shape::ShapeKind;
use anyhow::Result;
#[cfg(feature = "audio-cover")]
mod audio;
#[cfg(feature = "audio-cover")]
pub use audio::cover as audio_cover;
use std::{
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
};

pub trait CacheSource: Sized {
    fn cache(path: &Path) -> Result<(Arc<Self>, String)>;
}

pub fn content_hash(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    hex::encode(Sha256::digest(bytes))
}

pub fn copy_and_hash(
    mut input: impl std::io::Read,
    mut output: impl std::io::Write,
) -> Result<String> {
    use sha2::{Digest, Sha256};
    let mut digest = Sha256::new();
    let mut bytes = vec![0; 1024 * 1024];
    loop {
        let count = input.read(&mut bytes)?;
        if count == 0 {
            break;
        }
        output.write_all(&bytes[..count])?;
        digest.update(&bytes[..count]);
    }
    Ok(hex::encode(digest.finalize()))
}

pub trait Decode<S>: Sized {
    fn decode(path: &Path, source: &S, stored_size: Option<[u32; 2]>) -> Result<(u32, u32, Self)>;
}

/// Path geometry is only needed until the importer chooses between artwork and an asset.
pub struct Import<A> {
    pub asset: A,
    pub size: [f32; 2],
    pub nodes: Arc<[rovar_svg::Node]>,
}

impl<S, C> Import<Arc<FileAsset<S, C>>> {
    pub fn material(asset: Arc<FileAsset<S, C>>) -> Self {
        Self {
            size: [asset.width as f32, asset.height as f32],
            asset,
            nodes: Arc::default(),
        }
    }
}

pub struct AssetSource<S> {
    pub hash: String,
    pub name: String,
    pub path: Arc<S>,
    pub size: [u32; 2],
}

impl<S> Clone for AssetSource<S> {
    fn clone(&self) -> Self {
        Self {
            hash: self.hash.clone(),
            name: self.name.clone(),
            path: self.path.clone(),
            size: self.size,
        }
    }
}

pub struct FileAsset<S, C> {
    pub path: PathBuf,
    pub source: Arc<S>,
    pub hash: String,
    pub width: u32,
    pub height: u32,
    pub content: OnceLock<Result<C, String>>,
}

// Document snapshots share decoded assets; playback state is kept separately.
impl<S, C> PartialEq for FileAsset<S, C> {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl<S, C> std::fmt::Debug for FileAsset<S, C> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FileAsset")
            .field("path", &self.path)
            .field("width", &self.width)
            .field("height", &self.height)
            .finish()
    }
}
impl<S, C> crate::presentation::paint::ImageAsset for FileAsset<S, C> {
    fn hash(&self) -> &str {
        &self.hash
    }
}

impl<S, C> FileAsset<S, C> {
    pub fn source_info(&self) -> AssetSource<S> {
        AssetSource {
            hash: self.hash.clone(),
            name: self.name(),
            path: self.source.clone(),
            size: [self.width, self.height],
        }
    }
    pub fn kind(&self) -> ShapeKind {
        kind(&self.path)
    }
    pub fn content(&self) -> Option<&C> {
        self.content.get().and_then(|result| result.as_ref().ok())
    }
    pub fn is_pending(&self) -> bool {
        self.content.get().is_none()
    }
    pub fn deferred(path: PathBuf, source: Arc<S>, hash: String, size: [u32; 2]) -> Arc<Self> {
        Arc::new(Self {
            path,
            source,
            hash,
            width: size[0],
            height: size[1],
            content: OnceLock::new(),
        })
    }

    pub fn name(&self) -> String {
        self.path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    }

    /// Fit new media in the visible canvas without enlarging small sources.
    pub fn placement_size(&self, available: [f32; 2], zoom: f32) -> [f32; 2] {
        placement_size([self.width as f32, self.height as f32], available, zoom)
    }

    pub fn decoded(
        path: PathBuf,
        source: Arc<S>,
        hash: String,
        (width, height, content): (u32, u32, C),
    ) -> Arc<Self> {
        Arc::new(Self {
            path,
            source,
            hash,
            width,
            height,
            content: OnceLock::from(Ok(content)),
        })
    }
    fn checked(&self, result: Result<(u32, u32, C)>) -> Result<C, String> {
        result
            .and_then(|(w, h, content)| {
                anyhow::ensure!(
                    (w, h) == (self.width, self.height),
                    "Asset dimensions differ from stored metadata"
                );
                Ok(content)
            })
            .map_err(|e| format!("{e:#}"))
    }
    pub fn finish_decode(&self, result: Result<(u32, u32, C)>) -> Result<()> {
        Self::status(self.content.get_or_init(|| self.checked(result)))
    }
    fn status(result: &Result<C, String>) -> Result<()> {
        result
            .as_ref()
            .map(|_| ())
            .map_err(|e| anyhow::anyhow!(e.clone()))
    }
}

impl<S, C: Decode<S>> FileAsset<S, C> {
    pub fn ensure_decoded(&self) -> Result<()> {
        Self::status(self.content.get_or_init(|| {
            self.checked(C::decode(
                &self.path,
                &self.source,
                Some([self.width, self.height]),
            ))
        }))
    }
    pub fn load(path: PathBuf) -> Result<Arc<Self>>
    where
        S: CacheSource,
    {
        let (source, hash) = S::cache(&path)?;
        Self::from_cached(path, source, hash)
    }
    pub fn from_cached(path: PathBuf, source: Arc<S>, hash: String) -> Result<Arc<Self>> {
        let decoded = C::decode(&path, &source, None)?;
        Ok(Self::decoded(path, source, hash, decoded))
    }
}

pub fn placement_size([width, height]: [f32; 2], available: [f32; 2], zoom: f32) -> [f32; 2] {
    let scale = (0.8 * available[0].max(1.) / zoom / width)
        .min(0.8 * available[1].max(1.) / zoom / height)
        .min(320. / zoom / width.max(height))
        .min(1.);
    [width * scale, height * scale]
}

pub const VIDEO_EXTENSIONS: &[&str] = &["mp4", "mov", "mkv", "webm", "avi", "m4v"];
pub const AUDIO_EXTENSIONS: &[&str] = &["mp3", "wav", "flac", "ogg", "oga", "m4a", "aac"];

pub fn kind(path: &Path) -> ShapeKind {
    let extension = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or_default();
    let matches = |extensions: &[&str]| {
        extensions
            .iter()
            .any(|ext| extension.eq_ignore_ascii_case(ext))
    };
    if extension.eq_ignore_ascii_case("svg") {
        ShapeKind::Svg
    } else if matches(VIDEO_EXTENSIONS) {
        ShapeKind::Video
    } else if matches(AUDIO_EXTENSIONS) {
        ShapeKind::Audio
    } else {
        ShapeKind::Image
    }
}
