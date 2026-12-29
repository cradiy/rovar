mod device;
use super::{Asset, Picture};
use crate::document::Canvas;
use anyhow::{Context as _, Result};
use async_channel::{Receiver, Sender};
use device::Device;
use futures_util::{
    FutureExt as _, StreamExt as _,
    future::{AbortHandle, AbortRegistration, Abortable},
};
use rovar_core::{presentation::MediaCommand, shape::ShapeKind};
use solor::{AsyncContext, Context, DisplayImage, PaintContext, Signal};
use solor_media::PlaybackState;
use solor_platform::WindowHandle;
use std::{collections::HashMap, time::Duration};
use uuid::Uuid;

#[derive(Clone, Copy, Default, PartialEq)]
pub struct Status {
    pub loading: bool,
    pub playing: bool,
    pub position: Duration,
    pub duration: Option<Duration>,
    pub seekable: bool,
    pub muted: bool,
}

enum Request {
    Command(MediaCommand),
    Seek(Duration),
    Save,
    Restore,
}

struct Track {
    key: Uuid,
    asset: Asset,
    tx: Sender<Request>,
    cancel: AbortHandle,
}

impl Drop for Track {
    fn drop(&mut self) {
        self.cancel.abort();
    }
}

struct Open {
    key: Uuid,
    asset: Asset,
    rx: Receiver<Request>,
}

/// One playback scope per editor or presentation. Dropping the last sender
/// cancels the session, including one still waiting for its first frame.
pub struct Playback {
    open: Sender<(Open, AbortRegistration)>,
    output: Output,
    tracks: HashMap<usize, Track>,
}

#[derive(Clone, Copy)]
struct Output {
    frames: Signal<HashMap<Uuid, DisplayImage>>,
    status: Signal<HashMap<Uuid, Status>>,
    error: Signal<String>,
}

pub struct Saved(Vec<(usize, Option<Uuid>)>);

impl Playback {
    pub fn new(cx: &mut Context<'_>, window: WindowHandle, error: Signal<String>) -> Self {
        let output = Output {
            frames: cx.signal(HashMap::new()),
            status: cx.signal(HashMap::new()),
            error,
        };
        let (open, requests) = async_channel::unbounded::<(Open, AbortRegistration)>();
        cx.spawn(move |cx| async move {
            let cx = &cx;
            let window = &window;
            requests
                .for_each_concurrent(None, |(job, cancel)| async move {
                    let key = job.key;
                    let result = Abortable::new(job.run(cx, window, output), cancel).await;
                    if let Ok(Err(error)) = result
                        && !job.rx.is_closed()
                    {
                        let _ = cx.set(output.error, crate::ui::error("media-play-error", error));
                    }
                    job.rx.close();
                    let _ = cx.update_in_place(output.frames, |frames| frames.remove(&key));
                    let _ = cx.update_in_place(output.status, |states| states.remove(&key));
                })
                .await;
            Ok(())
        });
        Self {
            open,
            output,
            tracks: HashMap::new(),
        }
    }

    pub fn separate(&self) -> Self {
        Self {
            open: self.open.clone(),
            output: self.output,
            tracks: HashMap::new(),
        }
    }

    pub fn clear(&mut self) {
        self.tracks.clear();
    }

    pub fn retain(&mut self, editor: &Canvas, visible: impl Fn(usize) -> bool) {
        self.tracks.retain(|id, track| {
            visible(*id)
                && editor
                    .shapes
                    .iter()
                    .any(|s| s.id == *id && s.asset.as_ref() == Some(&track.asset))
        });
    }

    pub fn save(&self, targets: impl Iterator<Item = usize>) -> Saved {
        let mut targets = targets.collect::<Vec<_>>();
        targets.sort_unstable();
        targets.dedup();
        Saved(
            targets
                .into_iter()
                .map(|id| {
                    let key = self.tracks.get(&id).map(|track| {
                        let _ = track.tx.try_send(Request::Save);
                        track.key
                    });
                    (id, key)
                })
                .collect(),
        )
    }

    pub fn restore(&mut self, saved: Saved) {
        for (id, key) in saved.0 {
            if let Some(track) = self.tracks.get(&id)
                && key == Some(track.key)
            {
                let _ = track.tx.try_send(Request::Restore);
            } else {
                self.tracks.remove(&id);
            }
        }
    }

    pub fn editor_command(&mut self, id: usize, asset: &Asset, command: MediaCommand) {
        if command == MediaCommand::Toggle && asset.kind() == ShapeKind::Video {
            for (&other, track) in &self.tracks {
                if other != id && track.asset.kind() == ShapeKind::Video {
                    let _ = track.tx.try_send(Request::Command(MediaCommand::Pause));
                }
            }
        }
        self.command(id, asset, command);
    }

    pub fn command(&mut self, id: usize, asset: &Asset, command: MediaCommand) {
        if !command.supports(asset.kind()) {
            return;
        }
        if self
            .tracks
            .get(&id)
            .is_none_or(|t| t.asset != *asset || t.tx.is_closed())
        {
            if command == MediaCommand::Pause {
                return;
            }
            let (tx, rx) = async_channel::unbounded();
            let (cancel, registration) = AbortHandle::new_pair();
            let key = Uuid::new_v4();
            if self
                .open
                .try_send((
                    Open {
                        key,
                        asset: asset.clone(),
                        rx,
                    },
                    registration,
                ))
                .is_err()
            {
                return;
            }
            self.tracks.insert(
                id,
                Track {
                    key,
                    asset: asset.clone(),
                    tx,
                    cancel,
                },
            );
        }
        let _ = self.tracks[&id].tx.try_send(Request::Command(command));
    }

    pub fn seek(&self, id: usize, position: Duration) {
        if let Some(track) = self.tracks.get(&id) {
            let _ = track.tx.try_send(Request::Seek(position));
        }
    }

    pub fn status(&self, id: usize) -> Option<(Uuid, Signal<HashMap<Uuid, Status>>)> {
        let track = self.tracks.get(&id).filter(|t| !t.tx.is_closed())?;
        Some((track.key, self.output.status))
    }

    pub fn frame(&self, id: usize, cx: &PaintContext<'_>) -> Result<Option<DisplayImage>> {
        let Some(track) = self.tracks.get(&id) else {
            return Ok(None);
        };
        Ok(cx.read(self.output.frames)?.get(&track.key).cloned())
    }
}

impl Open {
    async fn run(&self, cx: &AsyncContext, window: &WindowHandle, out: Output) -> Result<()> {
        if self.asset.is_pending() {
            let asset = self.asset.clone();
            crate::storage::work(move || asset.ensure_decoded()).await??;
        }
        if self.rx.is_closed() {
            return Ok(());
        }
        let Some(Picture::Media { clip, .. }) = self.asset.content() else {
            self.asset.ensure_decoded()?;
            anyhow::bail!("Missing playback source");
        };
        let audio = self.asset.kind() == ShapeKind::Audio;
        let (device, mut updates) = Device::open(window, clip, audio)?;
        let mut saved = None;
        let mut previous = None;
        let mut frame = None;
        loop {
            let snapshot = device.snapshot();
            if let PlaybackState::Failed(error) = &snapshot.state {
                anyhow::bail!("{error}");
            }
            let image = device.frame();
            if image != frame {
                frame = image;
                cx.update_in_place(out.frames, |frames| {
                    if let Some(image) = &frame {
                        frames.insert(self.key, image.clone());
                    } else {
                        frames.remove(&self.key);
                    }
                })?;
            }
            let ready = !matches!(snapshot.state, PlaybackState::Idle | PlaybackState::Loading);
            let playing = snapshot.state == PlaybackState::Playing;
            let status = Status {
                loading: !ready,
                playing,
                muted: snapshot.muted,
                position: device.position(&snapshot).await,
                duration: snapshot.duration,
                seekable: snapshot.seekable == Some(true),
            };
            if previous != Some(status) {
                previous = Some(status);
                cx.update_in_place(out.status, |states| states.insert(self.key, status))?;
            }
            // Preserve command order during async preparation. Video supplies its
            // own clock via frames; audio only needs a timer while running.
            futures_util::select_biased! {
                request = async {
                    if !ready { futures_util::future::pending::<()>().await }
                    self.rx.recv().await
                }.fuse() => {
                    let Ok(request) = request else { break };
                    if self.rx.is_closed() { break; }
                    match request {
                        Request::Save => saved = Some((snapshot, status.position)),
                        Request::Restore => if let Some((snapshot, position)) = saved.take() {
                            device.restore(&snapshot, position)?;
                        },
                        Request::Seek(position) => device.seek(position)?,
                        Request::Command(command) => device.apply(command, &status)?,
                    }
                }
                _ = updates.next().fuse() => {}
                result = async {
                    if !audio || !playing { futures_util::future::pending::<()>().await }
                    solor_io::sleep(Duration::from_millis(100)).await
                }.fuse() => result.context("Media clock")?,
            }
            if self.rx.is_closed() {
                break;
            }
        }
        Ok(())
    }
}
