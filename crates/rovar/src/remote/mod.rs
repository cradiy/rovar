mod host;
#[cfg(all(test, not(target_family = "wasm")))]
pub(crate) mod tests;
use anyhow::Result;
use gpui::{App, AppContext, Context, Entity, Global};
pub(crate) use host::{Remote, Shared, existing};
use rovar_client::catalog::Catalog;
pub(crate) use rovar_client::{Client, HttpError, catalog::Connection};
pub(crate) use rovar_sync::write_atomic;
use std::path::{Path, PathBuf};

#[cfg(all(test, not(target_family = "wasm")))]
use {
    base64::{Engine, engine::general_purpose::STANDARD},
    host as merge,
    rovar_api::{Kind, Object, Save, Snapshot},
    rovar_client::catalog::Link,
    rovar_sync::{PendingSave, digest, test_support},
    sha2::{Digest, Sha256},
    std::collections::{BTreeMap, BTreeSet},
};

#[cfg(target_family = "wasm")]
pub(crate) fn browser_url() -> String {
    web_sys::window()
        .unwrap()
        .location()
        .origin()
        .unwrap_or_default()
}
