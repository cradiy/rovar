//! Solor handles for the same browser workspace used by the archive and sync layers.
//! The store is memory-backed. IndexedDB publishes dirty files in one transaction.
use anyhow::{Result, ensure};
use futures_util::future::LocalBoxFuture;
use rovar_storage::{fs, tempfile::NamedTempFile};
use solor_io::{
    CreateOptions, DirectoryEntry, DirectoryEntryKind, FileHandle, FileMetadata, FileReader,
    FileWriter, IoExecutor, LocationHandle, PlatformFile, PlatformLocation, PlatformWriter,
    WriteMode, WriteOptions,
};
use std::{
    ffi::OsStr,
    io::{self, Write},
    path::PathBuf,
    sync::Arc,
};

pub async fn work<T>(job: impl FnOnce() -> T) -> io::Result<T> {
    // The single-threaded browser target has no blocking worker pool.
    Ok(job())
}

pub fn location(path: PathBuf) -> LocationHandle {
    LocationHandle::new(Directory(path))
}

pub fn file(path: impl Into<PathBuf>) -> FileHandle {
    FileHandle::new(Arc::new(File(path.into())))
}

struct Directory(PathBuf);

impl PlatformLocation for Directory {
    fn create_dir(&self, relative: String) -> LocalBoxFuture<'static, Result<()>> {
        let path = self.0.join(relative);
        Box::pin(async move { Ok(fs::create_dir_all(path)?) })
    }

    fn file(&self, relative: &str) -> Result<FileHandle> {
        Ok(file(self.0.join(relative)))
    }

    fn create_file(
        &self,
        relative: String,
        _: CreateOptions,
    ) -> LocalBoxFuture<'static, Result<FileHandle>> {
        let path = self.0.join(relative);
        Box::pin(async move {
            if let Some(dir) = path.parent() {
                fs::create_dir_all(dir)?;
            }
            fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)?;
            Ok(file(path))
        })
    }

    fn read_dir(&self, relative: PathBuf) -> LocalBoxFuture<'static, Result<Vec<DirectoryEntry>>> {
        let path = self.0.join(relative);
        Box::pin(async move {
            fs::read_dir(path)?
                .map(|entry| {
                    let entry = entry?;
                    Ok(DirectoryEntry {
                        name: entry.file_name(),
                        kind: if entry.file_type()?.is_file() {
                            DirectoryEntryKind::File
                        } else {
                            DirectoryEntryKind::Directory
                        },
                    })
                })
                .collect()
        })
    }
}

#[derive(Debug)]
struct File(PathBuf);

impl PlatformFile for File {
    fn name(&self) -> &OsStr {
        self.0.file_name().unwrap_or_default()
    }

    fn can_delete(&self) -> LocalBoxFuture<'static, Result<bool>> {
        Box::pin(async { Ok(true) })
    }

    fn delete(&self) -> LocalBoxFuture<'static, Result<()>> {
        let path = self.0.clone();
        Box::pin(async move { Ok(fs::remove_file(path)?) })
    }

    fn metadata(&self) -> LocalBoxFuture<'static, Result<FileMetadata>> {
        let path = self.0.clone();
        Box::pin(async move {
            Ok(FileMetadata {
                byte_len: Some(fs::metadata(path)?.len()),
                ..Default::default()
            })
        })
    }

    fn open_read(&self) -> LocalBoxFuture<'static, Result<FileReader>> {
        let path = self.0.clone();
        Box::pin(async move {
            Ok(FileReader::from_seekable(
                fs::File::open(path)?,
                IoExecutor::new(|run| run()),
            ))
        })
    }

    fn can_write(&self) -> bool {
        true
    }
    fn can_write_atomically(&self) -> bool {
        true
    }

    fn open_write(&self, options: WriteOptions) -> LocalBoxFuture<'static, Result<FileWriter>> {
        let path = self.0.clone();
        Box::pin(async move {
            ensure!(
                options.mode != WriteMode::Append,
                "Appending to workspace files is unsupported"
            );
            if options.mode == WriteMode::Truncate {
                fs::File::create(&path)?;
            }
            Ok(FileWriter::new(Output {
                path,
                pending: Some(NamedTempFile::new()?),
            }))
        })
    }
}

struct Output {
    path: PathBuf,
    pending: Option<NamedTempFile>,
}

impl PlatformWriter for Output {
    fn write_all<'a>(&'a mut self, bytes: &'a [u8]) -> LocalBoxFuture<'a, Result<()>> {
        Box::pin(async move {
            Ok(self
                .pending
                .as_mut()
                .expect("open writer")
                .write_all(bytes)?)
        })
    }

    fn flush(&mut self) -> LocalBoxFuture<'_, Result<()>> {
        Box::pin(async { Ok(()) })
    }

    fn close(&mut self) -> LocalBoxFuture<'_, Result<()>> {
        Box::pin(async move {
            if let Some(file) = self.pending.take() {
                file.persist(&self.path).map_err(|e| e.error)?;
            }
            Ok(())
        })
    }

    fn abort(&mut self) -> LocalBoxFuture<'_, Result<()>> {
        self.pending = None;
        Box::pin(async { Ok(()) })
    }
}
