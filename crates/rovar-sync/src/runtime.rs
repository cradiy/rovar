use super::{BTreeSet, PathBuf, Remote, Result};

/// Blocking archive and journal operations run away from the UI thread.
pub trait Worker: 'static {
    fn run<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> Result<T> + Send + 'static,
    ) -> impl Future<Output = Result<T>> + 'static;
}

/// Each host owns one sync service for all its windows. Network tasks return
/// to its foreground queue before publishing changes to the shared catalog.
pub trait Runtime: Sized + 'static {
    type Context<'a>;
    type Task<T: 'static>: Future<Output = T> + 'static;

    fn notify(cx: &mut Self::Context<'_>);
    fn worker(cx: &Self::Context<'_>) -> impl Worker;
    fn protected_paths(cx: &mut Self::Context<'_>) -> BTreeSet<PathBuf>;
    fn merger(
        cx: &Self::Context<'_>,
    ) -> impl FnOnce(&[u8], &[u8], &[u8]) -> Result<Vec<u8>> + Send + 'static;
    fn task<T: 'static>(
        cx: &mut Self::Context<'_>,
        future: impl Future<Output = T> + 'static,
    ) -> Self::Task<T>;
    fn schedule<T: 'static>(
        cx: &mut Self::Context<'_>,
        future: impl Future<Output = T> + 'static,
        publish: impl FnOnce(&mut Remote<Self>, &mut Self::Context<'_>, T) + 'static,
    );
}
