use super::Job;
#[cfg(not(target_family = "wasm"))]
use super::{Backend, Host};
use anyhow::{Context as _, Result, ensure};
use rovar_core::asset;
use solor::ImageAsset;

pub async fn preview(jobs: Result<Vec<Job>>) -> Result<ImageAsset> {
    let job = jobs?.into_iter().next().context("No export selection")?;
    #[cfg(target_family = "wasm")]
    {
        rasterize(&job, job.preview_scale()).await
    }
    #[cfg(not(target_family = "wasm"))]
    crate::storage::work(move || ImageAsset::from_bytes(&job.preview()?)).await?
}

#[cfg(not(target_family = "wasm"))]
async fn render(job: Job) -> Result<Vec<u8>> {
    crate::storage::work(move || {
        job.render(
            job.preset.format,
            job.preset.scale,
            &Host::options(!job.text.is_empty())?,
        )
    })
    .await?
}

#[cfg(target_family = "wasm")]
async fn rasterize(job: &Job, scale: f32) -> Result<ImageAsset> {
    let (svg, [width, height]) = job.raster_source(scale)?;
    solor_platform::rasterize_svg(&svg, width, height).await
}

#[cfg(target_family = "wasm")]
pub async fn save(jobs: Vec<Job>) -> Result<Option<usize>> {
    let count = jobs.len();
    for job in jobs {
        let name = job.output_name(job.preset.format)?;
        let bytes = if let Some(source) = job.original {
            let mut bytes = Vec::new();
            ensure!(
                asset::copy_and_hash(source.path.reader()?, &mut bytes)? == source.hash,
                "Media content changed"
            );
            bytes
        } else {
            match job.preset.format {
                rovar_core::export::Format::Svg => job.svg()?.into_bytes(),
                rovar_core::export::Format::Png => {
                    let image = rasterize(&job, job.preset.scale as f32).await?;
                    let size = image.dimensions();
                    crate::media::encode_png(
                        image.pixels().as_flattened().to_vec(),
                        size.width,
                        size.height,
                    )?
                }
            }
        };
        solor_io::web::download_file(&name, &bytes)?;
    }
    Ok(Some(count))
}

#[cfg(not(target_family = "wasm"))]
pub use native::save;

#[cfg(not(target_family = "wasm"))]
mod native {
    use super::*;
    use rovar_i18n::t;
    use solor_io::{FileHandle, FileWriter, LocationHandle, WriteOptions};
    use std::{io, path::Path};

    pub async fn save(mut jobs: Vec<Job>) -> Result<Option<usize>> {
        if jobs.len() == 1 {
            let job = jobs.pop().unwrap();
            let name = job.output_name(job.preset.format)?;
            let Some(file) = solor_platform::pick_save_file(&name).await? else {
                return Ok(None);
            };
            single(file, job).await?;
            return Ok(Some(1));
        }
        let options = solor_platform::PickerOptions::default().title(t("export-folder"));
        let Some(folder) = solor_platform::pick_directory_for_edit(options).await? else {
            return Ok(None);
        };
        batch(folder, jobs).await.map(Some)
    }

    async fn single(mut file: FileHandle, job: Job) -> Result<()> {
        let ext = job.extension(job.preset.format)?;
        if let Some(path) = file.path()
            && path.extension().is_none()
        {
            file = FileHandle::from_path(path.with_extension(&ext));
        }
        ensure!(
            Path::new(file.name())
                .extension()
                .is_some_and(|v| v.eq_ignore_ascii_case(&ext)),
            "{}",
            t("export-extension")
        );
        output(file, job).await
    }

    async fn create(folder: &LocationHandle, name: &str) -> Result<FileHandle> {
        let mut suffix = 0;
        loop {
            let candidate = rovar_export::numbered_filename(name, suffix);
            match folder.create_file(candidate, Default::default()).await {
                Err(error)
                    if error
                        .downcast_ref::<io::Error>()
                        .is_some_and(|e| e.kind() == io::ErrorKind::AlreadyExists) =>
                {
                    suffix += 1
                }
                result => return result,
            }
        }
    }

    async fn batch(folder: LocationHandle, jobs: Vec<Job>) -> Result<usize> {
        let mut created = Vec::new();
        let result = async {
            for job in jobs {
                let file = create(&folder, &job.output_name(job.preset.format)?).await?;
                created.push(file.clone());
                output(file, job).await?;
            }
            Ok(created.len())
        }
        .await;
        if result.is_err() {
            for file in created {
                if let Err(error) = file.delete().await {
                    log::warn!("Could not remove incomplete export: {error:#}");
                }
            }
        }
        result
    }

    async fn output(file: FileHandle, job: Job) -> Result<()> {
        let options = if file.can_write_atomically() {
            WriteOptions::atomic_replace()
        } else {
            WriteOptions::truncate()
        };
        if let Some(source) = job.original {
            let mut writer = file.open_write(options).await?;
            if let Err(error) = copy_media(source, &mut writer).await {
                writer.abort().await?;
                return Err(error);
            }
            writer.close().await
        } else {
            let bytes = render(job).await?;
            let mut writer = file.open_write(options).await?;
            writer.write_all(&bytes).await?;
            writer.close().await
        }
    }

    // Keep large original media streaming while the async provider writes it.
    async fn copy_media(
        source: asset::AssetSource<crate::media::Source>,
        writer: &mut FileWriter,
    ) -> Result<()> {
        struct Chunks(async_channel::Sender<Vec<u8>>);
        impl io::Write for Chunks {
            fn write(&mut self, data: &[u8]) -> io::Result<usize> {
                self.0
                    .send_blocking(data.to_vec())
                    .map_err(|_| io::ErrorKind::BrokenPipe)?;
                Ok(data.len())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let (tx, rx) = async_channel::bounded(2);
        let read = async move {
            solor_io::run_blocking(move || {
                let hash = asset::copy_and_hash(source.path.reader()?, Chunks(tx))?;
                ensure!(hash == source.hash, "Media content changed");
                Ok(())
            })
            .await?
        };
        let write = async move {
            while let Ok(chunk) = rx.recv().await {
                writer.write_all(&chunk).await?;
            }
            Ok(())
        };
        futures_util::future::try_join(read, write).await?;
        Ok(())
    }
}
