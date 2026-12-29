use crate::Client;
use anyhow::{Result, ensure};
use rovar_api::{Identity, Object};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::PathBuf};

mod directory;
pub use directory::Directory;

/// A server account scoped to one workspace; its ID also namespaces local caches.
#[derive(Clone, Serialize, Deserialize)]
pub struct Connection {
    pub id: String,
    pub url: String,
    pub identity: Identity,
    pub space: rovar_api::Space,
    #[serde(skip)]
    pub token: String,
    #[serde(skip)]
    pub authenticated: bool,
    #[serde(skip)]
    pub generation: u64,
}
impl Connection {
    pub fn client(&self) -> Client {
        Client {
            url: self.url.clone(),
            token: self.token.clone(),
        }
    }
    pub fn space_label(&self) -> String {
        if self.space.kind == "personal" {
            rovar_i18n::t("space-personal").into()
        } else {
            self.space.name.clone()
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Link {
    pub connection: String,
    pub object: Object,
    pub dirty: bool,
    pub digest: String,
    #[serde(default)]
    pub baseline: Option<String>,
    pub conflict: bool,
    #[serde(skip)]
    pub error: Option<String>,
}

#[derive(Default, Serialize, Deserialize)]
pub struct Catalog {
    pub servers: BTreeMap<String, String>,
    pub connections: Vec<Connection>,
    pub links: BTreeMap<PathBuf, Link>,
    #[serde(default)]
    pub directories: BTreeMap<String, Directory>,
}

impl Catalog {
    pub fn server_name(&self, url: &str) -> &str {
        self.servers.get(url).map(String::as_str).unwrap_or("Rovar")
    }

    pub fn validate_name(name: &str) -> Result<&str> {
        let name = name.trim();
        ensure!(
            !name.is_empty() && name.chars().count() <= 80,
            "Use a server name of 1–80 characters"
        );
        Ok(name)
    }

    /// Show one account per server, regardless of its team memberships.
    pub fn accounts(&self, url: &str) -> Vec<Connection> {
        let mut accounts = BTreeMap::new();
        for connection in self.connections.iter().filter(|c| c.url == url) {
            let key = (&connection.identity.server_id, &connection.identity.user_id);
            if !accounts.contains_key(&key) || connection.space.kind == "personal" {
                accounts.insert(key, connection.clone());
            }
        }
        let mut accounts = accounts.into_values().collect::<Vec<_>>();
        accounts.sort_by(|a, b| a.identity.username.cmp(&b.identity.username));
        accounts
    }

    pub fn can_remove(&self, url: &str) -> bool {
        self.connections
            .iter()
            .filter(|c| c.url == url)
            .all(|connection| {
                !connection.authenticated
                    && !self
                        .links
                        .values()
                        .any(|link| link.connection == connection.id && link.dirty)
            })
    }
}
