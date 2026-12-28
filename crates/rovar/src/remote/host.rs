use super::*;

pub(crate) struct Gpui;
pub(crate) type Remote = rovar_sync::Remote<Gpui>;

struct SharedRemote(Entity<Remote>);
impl Global for SharedRemote {}

pub(crate) fn existing(cx: &App) -> Option<Entity<Remote>> {
    cx.try_global::<SharedRemote>()
        .map(|shared| shared.0.clone())
}

pub(crate) trait Shared {
    fn shared(root: &Path, cx: &mut App) -> Entity<Remote>;
}

impl Shared for Remote {
    fn shared(root: &Path, cx: &mut App) -> Entity<Remote> {
        if let Some(shared) = existing(cx) {
            return shared;
        }
        let path = root.join("servers.json");
        let (catalog, error) = match rovar_storage::fs::read(&path) {
            Ok(bytes) => match serde_json::from_slice(&bytes) {
                Ok(catalog) => (catalog, None),
                Err(error) => (
                    Catalog::default(),
                    Some(format!("Cannot read servers.json: {error}")),
                ),
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                (Catalog::default(), None)
            }
            Err(error) => (Catalog::default(), Some(error.to_string())),
        };
        let remote = cx.new(|_| {
            let mut remote = Remote::new(root, catalog);
            remote.error = error;
            remote
        });
        cx.set_global(SharedRemote(remote.clone()));
        remote.update(cx, |remote, cx| remote.recover(cx));
        remote
    }
}

pub(super) struct Worker(pub(super) gpui::BackgroundExecutor);

impl rovar_sync::Worker for Worker {
    fn run<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> Result<T> + Send + 'static,
    ) -> impl Future<Output = Result<T>> + 'static {
        self.0.spawn(async move { work() })
    }
}

impl rovar_sync::Runtime for Gpui {
    type Context<'a> = Context<'a, Remote>;
    type Task<T: 'static> = gpui::Task<T>;

    fn notify(cx: &mut Self::Context<'_>) {
        cx.notify();
    }
    fn worker(cx: &Self::Context<'_>) -> impl rovar_sync::Worker {
        Worker(cx.background_executor().clone())
    }
    fn protected_paths(cx: &mut Self::Context<'_>) -> std::collections::BTreeSet<PathBuf> {
        crate::app::Studio::protected_document_paths(cx)
    }
    fn merger(
        cx: &Self::Context<'_>,
    ) -> impl FnOnce(&[u8], &[u8], &[u8]) -> Result<Vec<u8>> + Send + 'static {
        let text_system = cx.text_system().clone();
        move |base, local, remote| assemble(base, local, remote, &text_system)
    }
    fn task<T: 'static>(
        cx: &mut Self::Context<'_>,
        future: impl Future<Output = T> + 'static,
    ) -> Self::Task<T> {
        cx.spawn(async move |_, _| future.await)
    }
    fn schedule<T: 'static>(
        cx: &mut Self::Context<'_>,
        future: impl Future<Output = T> + 'static,
        publish: impl FnOnce(&mut Remote, &mut Self::Context<'_>, T) + 'static,
    ) {
        cx.spawn(async move |this, cx| {
            let result = future.await;
            let _ = this.update(cx, |this, cx| publish(this, cx, result));
        })
        .detach();
    }
}

pub(super) fn assemble(
    base: &[u8],
    local: &[u8],
    remote: &[u8],
    text_system: &std::sync::Arc<gpui::TextSystem>,
) -> Result<Vec<u8>> {
    rovar_sync::assemble(
        base,
        local,
        remote,
        crate::document::load_snapshot,
        |path, merged| crate::document::save_as(path, &merged.json, &merged.sources(), text_system),
    )
}
