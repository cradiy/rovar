use anyhow::Result;
use std::{
    io::{Read, Seek, SeekFrom},
    sync::Mutex,
};
use symphonia::core::{
    common::Limit,
    formats::{FormatOptions, probe::Hint},
    io::{MediaSource, MediaSourceStream},
    meta::{MetadataOptions, StandardVisualKey},
};

struct Reader<R> {
    inner: Mutex<R>,
    len: u64,
}

impl<R: Read> Read for Reader<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.inner
            .get_mut()
            .map_err(|_| std::io::Error::other("Audio reader poisoned"))?
            .read(buf)
    }
}

impl<R: Seek> Seek for Reader<R> {
    fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
        self.inner
            .get_mut()
            .map_err(|_| std::io::Error::other("Audio reader poisoned"))?
            .seek(pos)
    }
}

impl<R: Read + Seek + Send> MediaSource for Reader<R> {
    fn is_seekable(&self) -> bool {
        true
    }
    fn byte_len(&self) -> Option<u64> {
        Some(self.len)
    }
}

pub fn cover<T>(
    mut inner: impl Read + Seek + Send + 'static,
    decode: impl Fn(&[u8]) -> Result<T>,
) -> Result<Option<T>> {
    let len = inner.seek(SeekFrom::End(0))?;
    inner.rewind()?;
    let stream = MediaSourceStream::new(
        Box::new(Reader {
            inner: Mutex::new(inner),
            len,
        }),
        Default::default(),
    );
    let mut format = symphonia::default::get_probe().probe(
        &Hint::new(),
        stream,
        FormatOptions::default(),
        MetadataOptions::default().limit_visual_bytes(Limit::Maximum(16 * 1024 * 1024)),
    )?;
    let mut metadata = format.metadata();
    let mut fallback = None;
    while let Some(revision) = metadata.current() {
        let visuals = revision.media.visuals.iter().chain(
            revision
                .per_track
                .iter()
                .flat_map(|track| &track.metadata.visuals),
        );
        for visual in visuals {
            if (visual.usage == Some(StandardVisualKey::FrontCover) || fallback.is_none())
                && let Ok(image) = decode(&visual.data)
            {
                if visual.usage == Some(StandardVisualKey::FrontCover) {
                    return Ok(Some(image));
                }
                fallback = Some(image);
            }
        }
        if metadata.pop().is_none() {
            break;
        }
    }
    Ok(fallback)
}
