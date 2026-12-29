use super::*;
use std::pin::Pin;

type LocalTask<T> = Pin<Box<dyn Future<Output = T>>>;
type Publish = Box<dyn FnOnce(&mut Remote<Queue>, &mut Queue)>;
type Merger = fn(&[u8], &[u8], &[u8]) -> Result<Vec<u8>>;
pub type Job = LocalTask<Publish>;

/// Collect scheduled work during one foreground update. Jobs hold neither a
/// window nor a borrow of the catalog while waiting for I/O.
pub struct Queue {
    protected: BTreeSet<PathBuf>,
    merge: Merger,
    pub jobs: Vec<Job>,
    pub changed: bool,
}

impl Queue {
    pub fn new(protected: BTreeSet<PathBuf>, merge: Merger) -> Self {
        Self {
            protected,
            merge,
            jobs: Vec::new(),
            changed: false,
        }
    }
}

struct Background;

impl Worker for Background {
    fn run<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> Result<T> + Send + 'static,
    ) -> impl Future<Output = Result<T>> + 'static {
        async fn execute<T: Send + 'static>(
            work: impl FnOnce() -> Result<T> + Send + 'static,
        ) -> Result<T> {
            #[cfg(not(target_family = "wasm"))]
            return solor_io::run_blocking_when_ready(work).await?;
            #[cfg(target_family = "wasm")]
            work()
        }
        execute(work)
    }
}

impl Runtime for Queue {
    type Context<'a> = Self;
    type Task<T: 'static> = LocalTask<T>;

    fn notify(cx: &mut Self) {
        cx.changed = true;
    }
    fn worker(_: &Self::Context<'_>) -> impl Worker {
        Background
    }
    fn protected_paths(cx: &mut Self) -> BTreeSet<PathBuf> {
        cx.protected.clone()
    }
    fn merger(
        cx: &Self::Context<'_>,
    ) -> impl FnOnce(&[u8], &[u8], &[u8]) -> Result<Vec<u8>> + Send + 'static {
        cx.merge
    }
    fn task<T: 'static>(_: &mut Self, future: impl Future<Output = T> + 'static) -> Self::Task<T> {
        Box::pin(future)
    }
    fn schedule<T: 'static>(
        cx: &mut Self,
        future: impl Future<Output = T> + 'static,
        publish: impl FnOnce(&mut Remote<Self>, &mut Self, T) + 'static,
    ) {
        cx.jobs.push(Box::pin(async move {
            let result = future.await;
            Box::new(move |remote: &mut Remote<Self>, cx: &mut Self| publish(remote, cx, result))
                as Publish
        }));
    }
}
