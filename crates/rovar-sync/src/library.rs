use anyhow::{Result, ensure};
use rovar_core::paint::{ColorStyle, Palette};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct Entry {
    pub id: String,
    pub name: String,
    pub path: PathBuf,
    pub preview: Option<PathBuf>,
    pub size: [f32; 2],
    pub error: Option<String>,
    pub fingerprint: Option<Fingerprint>,
}

#[derive(Clone, Debug)]
pub struct Fingerprint {
    pub hash: String,
    pub stamp: (u64, web_time::SystemTime),
}

impl Entry {
    pub fn scan(
        id: String,
        path: PathBuf,
        synchronize: bool,
        preview: impl FnOnce(&rovar_format::Reader) -> Result<Option<PathBuf>>,
    ) -> Self {
        let mut entry = Self {
            name: String::new(),
            id,
            path,
            preview: None,
            size: [0.; 2],
            error: None,
            fingerprint: None,
        };
        let result = (|| -> Result<()> {
            ensure!(
                uuid::Uuid::parse_str(&entry.id).is_ok(),
                "Invalid component ID"
            );
            let before = synchronize
                .then(|| Fingerprint::stamp(&entry.path))
                .transpose()?;
            let reader = crate::reader(&entry.path)?;
            let metadata: rovar_core::components::LibraryMetadata =
                serde_json::from_slice(&reader.read("component", 4096)?)?;
            metadata.validate()?;
            entry.name = metadata.name;
            entry.size = metadata.size;
            entry.preview = preview(&reader)?;
            if let Some(stamp) = before {
                let hash = fingerprint(&entry.path, &entry.name)?;
                ensure!(
                    stamp == Fingerprint::stamp(&entry.path)?,
                    "Component changed during scan"
                );
                entry.fingerprint = Some(Fingerprint { hash, stamp });
            }
            Ok(())
        })();
        entry.error = result.err().map(|error| format!("{error:#}"));
        entry
    }
}

#[cfg(not(target_family = "wasm"))]
fn fingerprint(path: &Path, name: &str) -> Result<String> {
    use sha2::{Digest, Sha256};
    use std::io::Read;

    let (mut file, _) = solor_io::open_regular_file(path)?;
    let mut hash = Sha256::new();
    let mut bytes = [0; 32 * 1024];
    loop {
        let n = file.read(&mut bytes)?;
        if n == 0 {
            break;
        }
        hash.update(&bytes[..n]);
    }
    Ok(crate::finish_digest(hash, name, false))
}

#[cfg(target_family = "wasm")]
fn fingerprint(path: &Path, name: &str) -> Result<String> {
    Ok(crate::digest(&rovar_storage::fs::read(path)?, name, false))
}

impl Fingerprint {
    pub fn stamp(path: &Path) -> Result<(u64, web_time::SystemTime)> {
        let metadata = rovar_storage::fs::metadata(path)?;
        Ok((metadata.len(), metadata.modified()?))
    }

    pub fn is_current(&self, path: &Path) -> bool {
        Self::stamp(path).is_ok_and(|stamp| stamp == self.stamp)
    }
}

#[derive(Clone)]
pub struct Change {
    pub value: Option<ColorStyle>,
    pub name: Option<String>,
}

pub type Changes = std::collections::BTreeMap<String, Change>;

pub fn update(directory: &Path, changes: Changes) -> Result<Palette> {
    let mut palette = read(directory)?;
    if changes.is_empty() {
        return Ok(palette);
    }
    for (id, change) in changes {
        ensure!(uuid::Uuid::parse_str(&id).is_ok(), "Invalid color style ID");
        if let Some(value) = change.value {
            value.validate()?;
            palette.insert(id, value);
        } else {
            palette.remove(&id);
        }
    }
    crate::write_atomic(
        &directory.join("colors.json"),
        &serde_json::to_vec(&palette)?,
    )?;
    Ok(palette)
}

pub fn read(directory: &Path) -> Result<Palette> {
    match rovar_storage::fs::read(directory.join("colors.json")) {
        Ok(bytes) => {
            let palette: Palette = serde_json::from_slice(&bytes)?;
            for (id, style) in &palette {
                ensure!(uuid::Uuid::parse_str(id).is_ok(), "Invalid color style ID");
                style.validate()?;
            }
            Ok(palette)
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Palette::new()),
        Err(error) => Err(error.into()),
    }
}
