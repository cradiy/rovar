#[cfg(test)]
use crate::document::export::Format;
use crate::render::svg::render_options;
#[cfg(test)]
use crate::{
    document::{AssetSource, Page},
    scene::artboard::Rect,
};
use anyhow::{Context, Result, ensure};
#[cfg(test)]
use rovar_core::text::layout::TextFragment;
#[cfg(test)]
use std::{collections::BTreeMap, sync::Arc};
use std::{io::Write as _, path::PathBuf};
#[cfg(test)]
mod tests;

#[derive(Debug)]
struct ExportError(&'static str);
impl std::fmt::Display for ExportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(crate::i18n::t(self.0))
    }
}
impl std::error::Error for ExportError {}

pub(crate) type Job = rovar_export::Job<super::svg::Host>;

pub(crate) fn write(jobs: Vec<Job>, destination: PathBuf, batch: bool) -> Result<Vec<PathBuf>> {
    ensure!(!jobs.is_empty(), "Empty export");
    if !batch {
        let extension = jobs[0].extension(jobs[0].preset.format)?;
        ensure!(
            destination
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case(&extension)),
            ExportError("export-extension")
        );
    }
    let parent = if batch {
        destination.as_path()
    } else {
        destination.parent().context("Missing export directory")?
    };
    let options = render_options(jobs.iter().any(|job| !job.text.is_empty()))?;
    let mut prepared = Vec::new();
    for job in jobs {
        let name = job.output_name(job.preset.format)?;
        let mut file = rovar_storage::tempfile::NamedTempFile::new_in(parent)?;
        if let Some(source) = &job.original {
            source.path.verify()?;
            let mut input = source.path.open()?;
            std::io::copy(&mut input, &mut file)?;
        } else {
            file.write_all(&job.render(job.preset.format, job.preset.scale, &options)?)?;
        }
        file.as_file().sync_all()?;
        prepared.push((name, file));
    }
    if !batch {
        let (_, file) = prepared.pop().context("Empty export")?;
        file.persist(&destination)?;
        return Ok(vec![destination]);
    }
    let mut written = Vec::new();
    for (name, mut file) in prepared {
        let mut suffix = 0;
        loop {
            let name = rovar_export::numbered_filename(&name, suffix);
            let path = parent.join(name);
            match file.persist_noclobber(&path) {
                Ok(_) => {
                    written.push(path);
                    break;
                }
                Err(error) if error.error.kind() == std::io::ErrorKind::AlreadyExists => {
                    file = error.file;
                    suffix += 1;
                }
                Err(error) => {
                    for path in &written {
                        let _ = rovar_storage::fs::remove_file(path);
                    }
                    return Err(error.error.into());
                }
            }
        }
    }
    Ok(written)
}
