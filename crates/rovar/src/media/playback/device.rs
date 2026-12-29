use super::{MediaCommand, Status};
use crate::media::Clip;
use anyhow::Result;
use solor::DisplayImage;
use solor_media::{
    AudioPlayer, AudioUpdates, MediaCommand as Control, MediaControls, Playback, PlaybackState,
    VideoPlayer, VideoUpdates,
};
use solor_media_backend::{SystemAudioBackend, SystemVideoBackend};
use solor_platform::WindowHandle;
use std::time::Duration;

pub(super) enum Device {
    Audio(AudioPlayer),
    Video(VideoPlayer),
}

pub(super) enum Updates {
    Audio(AudioUpdates),
    Video(VideoUpdates),
}

impl Updates {
    pub async fn next(&mut self) {
        match self {
            Self::Audio(updates) => {
                updates.next().await;
            }
            Self::Video(updates) => {
                updates.next().await;
            }
        }
    }
}

impl Device {
    pub fn open(window: &WindowHandle, clip: &Clip, audio: bool) -> Result<(Self, Updates)> {
        if audio {
            let player = AudioPlayer::with_backend(SystemAudioBackend)?;
            player.open(clip.0.clone())?;
            let updates = player.subscribe();
            Ok((Self::Audio(player), Updates::Audio(updates)))
        } else {
            let player = VideoPlayer::with_backend(SystemVideoBackend::default())?;
            player.set_output_window(window);
            player.open(clip.0.clone())?;
            let updates = player.subscribe();
            Ok((Self::Video(player), Updates::Video(updates)))
        }
    }

    pub fn snapshot(&self) -> Playback {
        match self {
            Self::Audio(p) => p.playback(),
            Self::Video(p) => MediaControls::playback(p),
        }
    }

    pub fn frame(&self) -> Option<DisplayImage> {
        match self {
            Self::Audio(_) => None,
            Self::Video(p) => p.playback().frame,
        }
    }

    pub async fn position(&self, status: &Playback) -> Duration {
        if status.state == PlaybackState::Ended {
            return status.duration.unwrap_or_default();
        }
        match self {
            Self::Audio(p) if status.state == PlaybackState::Playing => {
                if let Ok(Some(timeline)) = p.timeline().await {
                    return timeline.position;
                }
            }
            Self::Video(p) => {
                if let Some(position) = p.playback().timestamp {
                    return position;
                }
            }
            _ => {}
        }
        status.clock_anchor.unwrap_or_default()
    }

    fn send(&self, command: Control) -> Result<()> {
        match self {
            Self::Audio(p) => p.control(command),
            Self::Video(p) => p.control(command),
        }
    }

    fn mute(&self, muted: bool) -> Result<()> {
        match self {
            Self::Audio(p) => p.set_muted(muted),
            Self::Video(p) => p.set_muted(muted),
        }
    }

    pub fn seek(&self, position: Duration) -> Result<()> {
        match self {
            Self::Audio(p) => p.seek(position),
            Self::Video(p) => p.seek(position),
        }
    }

    pub fn apply(&self, command: MediaCommand, status: &Status) -> Result<()> {
        let clamp = |t: Duration| t.min(status.duration.unwrap_or(Duration::MAX));
        match command {
            MediaCommand::Play => self.send(Control::Play),
            MediaCommand::Pause => self.send(Control::Pause),
            MediaCommand::Toggle => self.send(Control::Toggle),
            MediaCommand::Restart => {
                self.seek(Duration::ZERO)?;
                self.send(Control::Play)
            }
            MediaCommand::SeekBy { seconds } => {
                let step = Duration::from_secs(seconds.unsigned_abs().into());
                self.seek(clamp(if seconds < 0 {
                    status.position.saturating_sub(step)
                } else {
                    status.position.saturating_add(step)
                }))
            }
            MediaCommand::SeekTo { seconds } => {
                self.seek(clamp(Duration::from_secs(seconds.into())))
            }
            MediaCommand::Rate { percent } => self.send(Control::Rate(f64::from(percent) / 100.)),
            MediaCommand::Volume { percent } => {
                self.send(Control::Volume(f32::from(percent) / 100.))
            }
            MediaCommand::Mute => self.mute(true),
            MediaCommand::Unmute => self.mute(false),
        }
    }

    pub fn restore(&self, state: &Playback, position: Duration) -> Result<()> {
        self.send(Control::Volume(state.volume))?;
        self.mute(state.muted)?;
        if state.rate != self.snapshot().rate {
            self.send(Control::Rate(state.rate))?;
        }
        if state.seekable == Some(true) {
            self.seek(position)?;
        }
        self.send(if state.state == PlaybackState::Playing {
            Control::Play
        } else {
            Control::Pause
        })
    }
}
