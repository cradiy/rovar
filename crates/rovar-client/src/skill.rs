use sha2::{Digest, Sha256};

pub fn bundled() -> String {
    include_str!("../../../skills/rovar-design/SKILL.md")
        .replace("\r\n", "\n")
        .replace("__ROVAR_VERSION__", env!("CARGO_PKG_VERSION"))
}

pub fn fingerprint() -> String {
    hex::encode(Sha256::digest(bundled().as_bytes()))
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    pub installed: bool,
    pub version: Option<String>,
    pub current: bool,
}

impl Status {
    pub fn from_source(source: &str) -> Self {
        let header_source = source.replace("\r\n", "\n");
        let version = header_source
            .strip_prefix("---\n")
            .and_then(|s| s.split_once("\n---"))
            .and_then(|(header, _)| {
                header.lines().find_map(|line| {
                    line.trim()
                        .strip_prefix("rovar-version:")
                        .map(|version| version.trim().trim_matches('"').to_owned())
                })
            });
        Self {
            installed: true,
            version,
            current: source == bundled(),
        }
    }
}
