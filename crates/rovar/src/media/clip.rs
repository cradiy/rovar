use super::{Asset, File, Picture, Source};
use anyhow::Result;
use rovar_core::{asset, shape::ShapeKind};
use solor::ImageAsset;
use solor_io::FileHandle;
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

/// A playable snapshot. The decoder and the document writer must see the same
/// bytes even if the original file changes or the archive is saved again.
pub struct Clip(pub FileHandle);

#[cfg(not(target_family = "wasm"))]
mod native {
    use super::*;
    use anyhow::Context as _;
    use solor_io::{FileSystem, FileWriter, IoExecutor, SystemLocation, WriteOptions};
    use std::io::{Read, Write};

    struct Output(FileWriter);

    impl Write for Output {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            pollster::block_on(self.0.write_all(bytes)).map_err(std::io::Error::other)?;
            Ok(bytes.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            pollster::block_on(self.0.flush()).map_err(std::io::Error::other)
        }
    }

    impl Drop for Clip {
        fn drop(&mut self) {
            let file = self.0.clone();
            IoExecutor::default().dispatch(move || {
                if let Err(error) = pollster::block_on(file.delete()) {
                    log::warn!("Could not release media cache file: {error:#}");
                }
            });
        }
    }

    impl Clip {
        pub fn open(&self) -> Result<impl Read + std::io::Seek + Send + 'static> {
            Ok(solor_io::open_regular_file(self.0.path().context("Missing media path")?)?.0)
        }

        fn write<T>(
            name: &Path,
            copy: impl FnOnce(&mut Output) -> Result<T>,
        ) -> Result<(Arc<Self>, T)> {
            // Called on the I/O worker. Dispatching each chunk back to the same
            // bounded pool would deadlock concurrent imports.
            let fs = FileSystem::desktop("rovar", IoExecutor::new(|work| work()))?;
            let root = pollster::block_on(fs.location(SystemLocation::Cache))?;
            let ext = name
                .extension()
                .and_then(|s| s.to_str())
                .context("Missing media extension")?;
            let key = format!("media/{}.{}", uuid::Uuid::new_v4(), ext);
            let file = Arc::new(Clip(pollster::block_on(
                root.create_file(key, Default::default()),
            )?));
            let mut out = Output(pollster::block_on(
                file.0.open_write(WriteOptions::truncate()),
            )?);
            let result = copy(&mut out)?;
            pollster::block_on(out.0.close())?;
            Ok((file, result))
        }

        pub fn from_block(name: &Path, block: &rovar_format::BlockHandle) -> Result<Arc<Self>> {
            Self::write(name, |out| block.copy_verified(out)).map(|(file, _)| file)
        }
    }

    pub(super) fn import(name: PathBuf, input: impl Read) -> Result<Asset> {
        let (clip, hash) = Clip::write(&name, |out| asset::copy_and_hash(input, out))?;
        let decoded = decode(&name, clip.clone(), None)?;
        Ok(File::decoded(
            name,
            Arc::new(Source::Cached(clip)),
            hash,
            decoded,
        ))
    }

    pub(super) fn decode(
        name: &Path,
        clip: Arc<Clip>,
        dimensions: Option<[u32; 2]>,
    ) -> Result<(u32, u32, Picture)> {
        if asset::kind(name) == ShapeKind::Audio {
            return Ok(audio(clip.open()?, clip, dimensions));
        }
        #[cfg(any(target_os = "linux", target_os = "macos", windows))]
        match pollster::block_on(video_frame(&clip)) {
            Ok(frame) => return Ok(video(clip, frame, dimensions)),
            Err(error) if dimensions.is_none() => return Err(error),
            Err(error) => log::warn!(
                "Could not extract video preview for {}: {error:#}",
                name.display()
            ),
        }
        let [width, height] = dimensions.unwrap_or([320, 180]);
        let poster = None.into();
        Ok((width, height, Picture::Media { clip, poster }))
    }
}

pub async fn import(file: FileHandle, name: PathBuf) -> Result<Asset> {
    #[cfg(not(target_family = "wasm"))]
    {
        if let Some(path) = file.path().map(Path::to_owned) {
            return solor_io::run_blocking(move || {
                native::import(name, solor_io::open_regular_file(&path)?.0)
            })
            .await?;
        }
        let data = file.read().await?;
        solor_io::run_blocking(move || native::import(name, std::io::Cursor::new(data))).await?
    }
    #[cfg(target_family = "wasm")]
    {
        let data: Arc<[u8]> = file.read().await?.into();
        let hash = asset::content_hash(&data);
        let clip = Arc::new(Clip(file));
        let decoded = if asset::kind(&name) == ShapeKind::Audio {
            audio(std::io::Cursor::new(data.clone()), clip, None)
        } else {
            let frame = video_frame(&clip).await?;
            video(clip, frame, None)
        };
        Ok(File::decoded(
            name,
            Arc::new(Source::Imported(data)),
            hash,
            decoded,
        ))
    }
}

pub fn from_block(
    name: &Path,
    block: &rovar_format::BlockHandle,
    dimensions: Option<[u32; 2]>,
) -> Result<(u32, u32, Picture)> {
    #[cfg(not(target_family = "wasm"))]
    {
        native::decode(name, Clip::from_block(name, block)?, dimensions)
    }
    #[cfg(target_family = "wasm")]
    {
        let mut bytes = Vec::new();
        block.copy_verified(&mut bytes)?;
        let parts = js_sys::Array::of1(&js_sys::Uint8Array::from(bytes.as_slice()));
        let file = web_sys::File::new_with_u8_array_sequence(&parts, &name.to_string_lossy())
            .map_err(|e| anyhow::anyhow!("Could not prepare browser media: {e:?}"))?;
        let clip = Arc::new(Clip(solor_io::web::selected_file(file)?));
        if asset::kind(name) == ShapeKind::Audio {
            return Ok(audio(std::io::Cursor::new(bytes), clip, dimensions));
        }
        // Playback can use the source immediately, before the browser returns the poster.
        let [width, height] = dimensions.unwrap_or([320, 180]);
        let poster = Default::default();
        Ok((width, height, Picture::Media { clip, poster }))
    }
}

fn audio(
    source: impl std::io::Read + std::io::Seek + Send + 'static,
    clip: Arc<Clip>,
    dimensions: Option<[u32; 2]>,
) -> (u32, u32, Picture) {
    let poster = asset::audio_cover(source, ImageAsset::from_bytes)
        .ok()
        .flatten()
        .into();
    let [width, height] = dimensions.unwrap_or([64, 64]);
    (width, height, Picture::Media { clip, poster })
}

#[cfg(any(
    target_family = "wasm",
    target_os = "linux",
    target_os = "macos",
    windows
))]
fn video(clip: Arc<Clip>, frame: ImageAsset, dimensions: Option<[u32; 2]>) -> (u32, u32, Picture) {
    let pixels = frame.dimensions();
    let [width, height] = dimensions.unwrap_or([pixels.width, pixels.height]);
    let poster = Some(frame).into();
    (width, height, Picture::Media { clip, poster })
}

#[cfg(any(
    target_family = "wasm",
    target_os = "linux",
    target_os = "macos",
    windows
))]
pub(super) async fn video_frame(clip: &Clip) -> Result<ImageAsset> {
    use solor_media::{SeekMode, VideoBackend};
    use solor_media_backend::SystemVideoBackend;
    let mut preview = SystemVideoBackend::default().open_frame_extractor(&clip.0.clone().into())?;
    let frame = preview
        .frame_at(std::time::Duration::ZERO, SeekMode::Accurate)
        .await?;
    ImageAsset::from_rgba8(frame.width, frame.height, frame.rgba.into())
}
