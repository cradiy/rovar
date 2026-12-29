use super::*;

pub use super::baseline::content;
pub use super::delta::{receive, send};
pub use super::media::{hydrate, prepare as prepare_media};
pub use super::scheduler::CONNECTIONS;
pub use super::upload::prepare as prepare_upload;

pub fn identity() -> Identity {
    Identity {
        server_id: "server".into(),
        user_id: "user".into(),
        username: "Alice".into(),
        api_version: rovar_api::VERSION,
        spaces: vec![rovar_api::Space {
            id: "personal".into(),
            name: "Personal".into(),
            kind: "personal".into(),
            role: "owner".into(),
        }],
        registration: rovar_api::RegistrationPolicy {
            personal: true,
            teams: true,
        },
    }
}

impl<R: Runtime> Remote<R> {
    pub fn catalog(&self) -> &Catalog {
        &self.catalog
    }
    pub fn catalog_mut(&mut self) -> &mut Catalog {
        &mut self.catalog
    }
    pub fn refresh_times(&mut self) -> &mut BTreeMap<String, web_time::Instant> {
        &mut self.refresh_at
    }
    pub fn refresh_scheduled(&self, connection: &str) -> bool {
        self.refresh_at.contains_key(connection)
    }
    pub fn network_idle(&self) -> bool {
        self.scheduler.active.is_empty()
    }
    pub fn has_completions(&self) -> bool {
        !self.scheduler.completed.is_empty()
    }
    pub fn confirm(
        &mut self,
        url: String,
        path: PathBuf,
        object: Object,
        cx: &mut R::Context<'_>,
    ) -> String {
        let id = self.connect(url, identity(), "token".into(), cx).unwrap();
        self.track(
            path.clone(),
            id.clone(),
            object.title.clone(),
            Kind::Document,
            cx,
        );
        let bytes = rovar_storage::fs::read(&path).unwrap();
        let key = self
            .store_baseline(&object, &content(&path, false).unwrap())
            .unwrap();
        let link = self.catalog.links.get_mut(&path).unwrap();
        link.digest = digest(&bytes, &object.title, false);
        link.baseline = Some(key);
        link.object = object;
        link.dirty = false;
        self.persist();
        id
    }
}
