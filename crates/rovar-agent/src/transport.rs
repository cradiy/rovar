use super::protocol::{Error, Request, response};
use anyhow::{Context, ensure};
use futures_channel::mpsc;
use solor_base::Instant;
use solor_io::{DirectoryEntryKind, FileHandle, IoExecutor, LocationHandle, WriteOptions};
use std::{
    io::{BufRead, BufReader, Read, Write},
    path::Path,
    sync::{Arc, mpsc as sync},
    time::Duration,
};

#[cfg(all(test, unix))]
mod tests;
#[cfg(windows)]
mod windows;
#[cfg(unix)]
use std::{
    os::unix::{
        fs::{MetadataExt, PermissionsExt},
        net::{UnixListener, UnixStream},
    },
    path::PathBuf,
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
};
#[cfg(windows)]
pub use windows::connect;
#[cfg(windows)]
pub use windows::{Server, listen};

pub fn directory() -> std::path::PathBuf {
    dirs::home_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join(".rovar/instances")
}

fn register(
    base: &std::path::Path,
    endpoint: &std::path::Path,
) -> anyhow::Result<tempfile::TempDir> {
    if let Err(error) = discover(base) {
        log::warn!("Could not clean up agent instance registrations: {error:#}");
    }
    let parent = base.parent().context("Invalid instance directory")?;
    let name = base
        .file_name()
        .and_then(|name| name.to_str())
        .context("Invalid instance directory")?;
    pollster::block_on(LocationHandle::from_path(parent, IoExecutor::default()).create_dir(name))?;
    let directory = tempfile::Builder::new()
        .prefix("rovar-live-")
        .tempdir_in(base)?;
    #[cfg(unix)]
    std::fs::set_permissions(directory.path(), std::fs::Permissions::from_mode(0o700))?;
    let record = serde_json::json!({
        "pid": std::process::id(),
        "executable": std::env::current_exe()?,
        "endpoint": endpoint,
        "application_version": env!("CARGO_PKG_VERSION"),
        "skill_sha256": rovar_client::skill::fingerprint(),
        "started_at_unix_ms": jiff::Timestamp::now().as_millisecond(),
        "transport": if cfg!(windows) { "named_pipe" } else { "unix_socket" },
    });
    let file = FileHandle::from_path(directory.path().join("session.json"));
    pollster::block_on(async {
        let mut writer = file.open_write(WriteOptions::atomic_replace()).await?;
        writer.write_all(&serde_json::to_vec(&record)?).await?;
        writer.close().await
    })?;
    Ok(directory)
}

fn remove_stale_registration(path: &std::path::Path) -> bool {
    match std::fs::remove_dir_all(path) {
        Ok(()) => {
            log::debug!("Removed stale agent instance {}", path.display());
            true
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
        Err(error) => {
            log::warn!(
                "Could not remove stale agent instance {}: {error}",
                path.display()
            );
            false
        }
    }
}

pub const MAX_REQUEST_BYTES: usize = 24 * 1024 * 1024;
#[derive(Clone)]
pub struct Pending {
    pub request: Arc<Request>,
    pub deadline: Instant,
    pub reply: sync::SyncSender<serde_json::Value>,
}

impl Pending {
    pub fn check_deadline(&self) -> super::protocol::Result<()> {
        if Instant::now() >= self.deadline {
            return Err(Error::new("BUSY", "Request expired before execution"));
        }
        Ok(())
    }
}

#[cfg(unix)]
pub struct Server {
    pub stop: Arc<AtomicBool>,
    // Closing the peer wakes the listener even if no clients ever connected.
    _shutdown: UnixStream,
    path: PathBuf,
    inode: u64,
    _directory: tempfile::TempDir,
    _registration: tempfile::TempDir,
}
#[cfg(unix)]
impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if std::fs::symlink_metadata(&self.path).is_ok_and(|m| m.ino() == self.inode) {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

#[cfg(unix)]
pub fn listen(base: &Path) -> anyhow::Result<(Server, mpsc::Receiver<Pending>)> {
    let directory = tempfile::Builder::new()
        .prefix("rovar-live-")
        .tempdir_in(dirs::runtime_dir().unwrap_or_else(std::env::temp_dir))?;
    std::fs::set_permissions(directory.path(), std::fs::Permissions::from_mode(0o700))?;
    let path = directory.path().join("editor.sock");
    // Never unlink an existing path: it may belong to another running editor.
    let listener = UnixListener::bind(&path)?;
    let (shutdown, wake) = UnixStream::pair()?;
    let guard = Server {
        stop: Arc::new(AtomicBool::new(false)),
        _shutdown: shutdown,
        inode: std::fs::symlink_metadata(&path)?.ino(),
        _registration: register(base, &path)?,
        path,
        _directory: directory,
    };
    std::fs::set_permissions(&guard.path, std::fs::Permissions::from_mode(0o600))?;
    listener.set_nonblocking(true)?;
    let stop = guard.stop.clone();
    let (sender, receiver) = mpsc::channel(8);
    let connections = Arc::new(AtomicUsize::new(0));
    std::thread::Builder::new()
        .name("rovar-agent".into())
        .spawn(move || {
            use rustix::event::{PollFd, PollFlags, poll};
            let mut fds = [
                PollFd::new(&listener, PollFlags::IN),
                PollFd::new(&wake, PollFlags::IN),
            ];
            while !stop.load(Ordering::Acquire) && !sender.is_closed() {
                match poll(&mut fds, None) {
                    Err(rustix::io::Errno::INTR) => continue,
                    Err(error) => {
                        log::warn!("Could not wait for agent connections: {error}");
                        break;
                    }
                    Ok(_) if !fds[1].revents().is_empty() => break,
                    Ok(_) => {}
                }
                match listener.accept() {
                    Ok((stream, _)) => {
                        if connections.load(Ordering::Acquire) >= 8 {
                            continue;
                        }
                        connections.fetch_add(1, Ordering::AcqRel);
                        let count = connections.clone();
                        let sender = sender.clone();
                        let spawned = std::thread::Builder::new()
                            .name("rovar-agent-client".into())
                            .spawn(move || {
                                // macOS inherits the listener's nonblocking flag.
                                // Each worker uses blocking I/O with timeouts.
                                if stream.set_nonblocking(false).is_ok()
                                    && stream
                                        .set_read_timeout(Some(Duration::from_secs(10)))
                                        .is_ok()
                                    && stream
                                        .set_write_timeout(Some(Duration::from_secs(10)))
                                        .is_ok()
                                {
                                    let _ = serve(stream, sender);
                                }
                                count.fetch_sub(1, Ordering::AcqRel);
                            });
                        if spawned.is_err() {
                            connections.fetch_sub(1, Ordering::AcqRel);
                        }
                    }
                    Err(e)
                        if matches!(
                            e.kind(),
                            std::io::ErrorKind::WouldBlock | std::io::ErrorKind::Interrupted
                        ) =>
                    {
                        continue;
                    }
                    Err(_) => break,
                }
            }
        })?;
    Ok((guard, receiver))
}

pub fn discover(base: &Path) -> anyhow::Result<serde_json::Value> {
    let mut sessions = Vec::new();
    let mut removed = 0;
    let root = LocationHandle::from_path(base, IoExecutor::default());
    let entries = match pollster::block_on(root.read_dir("")) {
        Ok(entries) => entries,
        Err(error)
            if error
                .downcast_ref::<std::io::Error>()
                .is_some_and(|error| error.kind() == std::io::ErrorKind::NotFound) =>
        {
            return Ok(serde_json::json!([]));
        }
        Err(error) => return Err(error),
    };
    for entry in entries {
        if entry.kind != DirectoryEntryKind::Directory
            || !entry.name.to_string_lossy().starts_with("rovar-live-")
        {
            continue;
        }
        let path = base.join(entry.name);
        #[cfg(unix)]
        if !std::fs::symlink_metadata(&path).is_ok_and(|m| m.is_dir() && m.mode() & 0o077 == 0) {
            continue;
        }
        let record = pollster::block_on(
            FileHandle::from_path(path.join("session.json")).read_limited(16 * 1024),
        )
        .ok()
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok());
        if let Some(record) = record
            && record["pid"].as_u64().is_some()
            && let Some(endpoint) = record["endpoint"].as_str()
        {
            match connect(Path::new(endpoint)) {
                Ok(_) => sessions.push(record),
                Err(error)
                    if error.downcast_ref::<std::io::Error>().is_some_and(|error| {
                        matches!(
                            error.kind(),
                            std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused
                        )
                    }) =>
                {
                    removed += usize::from(remove_stale_registration(&path));
                }
                Err(_) => {}
            }
        }
    }
    if removed > 0 {
        log::info!("Cleaned up {removed} stale agent instance registrations");
    }
    sessions.sort_by(|a, b| a["endpoint"].as_str().cmp(&b["endpoint"].as_str()));
    Ok(serde_json::json!(sessions))
}

pub(crate) fn read_line(reader: &mut impl BufRead) -> anyhow::Result<Option<Vec<u8>>> {
    let mut bytes = Vec::new();
    let length = reader
        .take((MAX_REQUEST_BYTES + 1) as u64)
        .read_until(b'\n', &mut bytes)?;
    if length == 0 {
        return Ok(None);
    }
    ensure!(length <= MAX_REQUEST_BYTES, "Request exceeds 24 MiB");
    ensure!(
        bytes.last() == Some(&b'\n'),
        "Request must end with a newline"
    );
    bytes.pop();
    Ok(Some(bytes))
}

#[cfg(unix)]
pub fn connect(path: &Path) -> anyhow::Result<UnixStream> {
    let stream = UnixStream::connect(path)?;
    stream.set_read_timeout(Some(Duration::from_secs(60)))?;
    stream.set_write_timeout(Some(Duration::from_secs(10)))?;
    Ok(stream)
}

fn serve(mut stream: impl Read + Write, mut sender: mpsc::Sender<Pending>) -> anyhow::Result<()> {
    let line = read_line(&mut BufReader::new(&mut stream))?.context("Empty request")?;
    let value = match serde_json::from_slice::<Request>(&line) {
        Err(error) => serde_json::json!({"request_id":null,"error":{
            "code":"INVALID_ARGUMENT","message":error.to_string()}}),
        Ok(request) => {
            let request = Arc::new(request);
            let (reply, receive) = sync::sync_channel(1);
            if sender
                .try_send(Pending {
                    request: request.clone(),
                    deadline: Instant::now() + Duration::from_secs(45),
                    reply,
                })
                .is_err()
            {
                response(
                    &request,
                    Err(Error::new("BUSY", "Editor request queue is unavailable")),
                )
            } else {
                receive
                    .recv_timeout(Duration::from_secs(50))
                    .unwrap_or_else(|_| {
                        response(
                            &request,
                            Err(Error::new(
                                "TIMEOUT",
                                "Outcome unknown; retry the identical request_id and body",
                            )),
                        )
                    })
            }
        }
    };
    let mut bytes = serde_json::to_vec(&value)?;
    bytes.push(b'\n');
    stream.write_all(&bytes)?;
    Ok(())
}
