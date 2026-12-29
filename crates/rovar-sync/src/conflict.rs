use super::*;

/// Keep embedded media readable while the editor or clipboard uses the snapshot.
pub struct SnapshotFile(pub PathBuf);

impl Drop for SnapshotFile {
    fn drop(&mut self) {
        let _ = rovar_storage::fs::remove_file(&self.0);
    }
}

pub async fn review(connection: &Connection, id: &str) -> Result<Snapshot> {
    let client = connection.client();
    let identity: Identity = client.json("GET", "session", None).await?;
    ensure!(
        identity.server_id == connection.identity.server_id
            && identity.user_id == connection.identity.user_id,
        "{}",
        rovar_i18n::t("comparison-account-changed")
    );
    let snapshot: Snapshot = client
        .json(
            "GET",
            &format!("spaces/{}/objects/{id}", connection.space.id),
            None,
        )
        .await?;
    ensure!(
        !snapshot.object.deleted
            && snapshot.object.id == id
            && snapshot.object.kind == Kind::Document,
        "Document is unavailable"
    );
    Ok(snapshot)
}

impl<R: Runtime> Remote<R> {
    /// Resolve against the snapshot the user reviewed, never an unseen revision.
    /// Local changes remain dirty and go through the normal guarded upload.
    pub fn resolve_conflict(
        &mut self,
        path: &Path,
        reviewed: &Object,
        server: Option<PathBuf>,
        cx: &mut R::Context<'_>,
    ) -> Result<R::Task<Result<()>>> {
        ensure!(!self.path_busy(path), "Sync is busy; try again");
        ensure!(
            !self.recover_incoming(cx, |_, _, _| {}),
            "Sync recovery is pending; try again"
        );
        let previous = self
            .catalog
            .links
            .get(path)
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("Document is no longer linked"))?;
        ensure!(previous.conflict, "This conflict has already been resolved");
        ensure!(
            previous.object.id == reviewed.id
                && previous.object.kind == reviewed.kind
                && reviewed.revision >= previous.object.revision
                && !reviewed.deleted,
            "The compared document has changed"
        );
        let connection = self
            .connection(&previous.connection)
            .filter(|c| c.authenticated)
            .ok_or_else(|| anyhow::anyhow!("Server account changed; reopen the comparison"))?;
        let generation = connection.generation;
        let local_generation = self.local_changes.get(path).copied().unwrap_or_default();
        let root = self.root.clone();
        let path = path.to_owned();
        let task = {
            let path = path.clone();
            let previous = previous.clone();
            let reviewed = reviewed.clone();
            R::worker(cx)
                .run(move || cache::prepare_resolution(&root, path, previous, reviewed, server))
        };
        self.busy = true;
        // The worker outlives a dropped completion task so closing a window
        // cannot strand the shared busy flag.
        let (sender, receiver) = futures_channel::oneshot::channel();
        R::schedule(cx, task, move |this, cx, prepared| {
            this.busy = false;
            let result = (|| {
                ensure!(
                    this.connection(&previous.connection)
                        .is_some_and(|c| c.authenticated && c.generation == generation),
                    "Server account changed; reopen the comparison"
                );
                ensure!(
                    this.local_changes.get(&path).copied().unwrap_or_default() == local_generation
                        && this.catalog.links.get(&path).is_some_and(|current| {
                            current.connection == previous.connection
                                && current.object.id == previous.object.id
                                && current.object.revision == previous.object.revision
                                && current.object.title == previous.object.title
                                && current.object.deleted == previous.object.deleted
                                && current.baseline == previous.baseline
                                && current.conflict
                        }),
                    "Local document changed while resolving; try again"
                );
                this.install_resolution(prepared?)
            })();
            R::notify(cx);
            this.publish_completed(cx);
            let _ = sender.send(result);
        });
        R::notify(cx);
        Ok(R::task(cx, async move { receiver.await? }))
    }
}
