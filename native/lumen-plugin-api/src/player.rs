// The player's hooks (api.ts > the player): where a subtitle on its way comes from, where the choices are kept, and what plays.

use crate::films::Coming;
use crate::{Context, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SubtitleState {
    Ready,
    Partial,
    Pending,
}

/// A subtitle as far as it is ready: the cues so far (WebVTT), whole once `state` is ready; `until` is the film's second the cues reach.
/// The player asks again while it is not ready.
#[derive(Clone, Debug, PartialEq)]
pub struct SubtitleLoad {
    pub state: SubtitleState,
    pub until: f64,
    pub vtt: String,
}

pub trait SubtitleSource: Send + Sync {
    /// `Ok(None)`: not this source's to give (Lumen fetches it from Jellyfin)
    fn load(&self, cx: &Context, item_id: &str, media_source_id: &str, index: u32) -> Result<Option<SubtitleLoad>>;
}

#[derive(Clone, Debug, PartialEq)]
pub struct SubtitleTrack {
    pub index: u32,
    pub lang: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum SubtitleChoice {
    Track(SubtitleTrack),
    Off,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AudioChoice {
    pub lang: String,
    pub index: Option<u32>,
}

/// What is kept for a title (its subtitle and audio) and for a file (its timing, seconds, positive = earlier)
#[derive(Clone, Debug, PartialEq, Default)]
pub struct SavedChoice {
    pub subtitle: Option<SubtitleChoice>,
    pub audio: Option<AudioChoice>,
    pub offset: Option<f64>,
}

pub trait ChoiceStore: Send + Sync {
    /// the subtitle choice of the film or series (`title_id`) and the timing of the file (`file_id`); none: nothing kept there
    fn load(&self, cx: &Context, title_id: &str, file_id: &str) -> Result<Option<SavedChoice>>;
    /// `None`: subtitles off
    fn subtitle(&self, cx: &Context, title_id: &str, track: Option<SubtitleTrack>);
    fn audio(&self, _cx: &Context, _title_id: &str, _choice: Option<AudioChoice>) {}
    /// called on each press; the store decides when to send
    fn offset(&self, cx: &Context, file_id: &str, seconds: f64);
    /// the player closes or the file changes
    fn flush(&self, cx: &Context);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayMode {
    Direct,
    Stream,
    Transcode,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AudioTrack {
    pub index: u32,
    pub label: String,
    pub lang: String,
    pub is_default: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlaySubtitle {
    pub index: u32,
    pub label: String,
    pub lang: String,
    pub is_default: bool,
    pub is_forced: bool,
    /// where the source serves it (given back to `PlaySource::subtitle`)
    pub path: String,
}

/// What the player asks for: a film, a series (the source picks the episode) or an episode, from a second or from where it stopped
#[derive(Clone, Debug, PartialEq, Default)]
pub struct PlayAsk {
    pub id: String,
    pub from: Option<f64>,
    /// what the TV plays as it is (`hevc`, `dv`, `truehd`…)
    pub caps: Vec<(String, bool)>,
    /// bits per second; none on the house's network
    pub max_bitrate: Option<u64>,
}

/// A play the source started
#[derive(Clone, Debug, PartialEq)]
pub struct Play {
    pub play_id: String,
    pub mode: PlayMode,
    pub url: String,
    pub item_id: String,
    pub media_source_id: String,
    pub play_session_id: String,
    /// seconds
    pub start: f64,
    pub runtime: f64,
    pub audio_index: Option<u32>,
    pub audio: Vec<AudioTrack>,
    pub subs: Vec<PlaySubtitle>,
    /// after the last episode here: the one that comes next
    pub coming: Option<Coming>,
}

pub trait PlaySource: Send + Sync {
    fn open(&self, cx: &Context, ask: &PlayAsk) -> Result<Play>;
    /// a subtitle of the play as WebVTT text
    fn subtitle(&self, cx: &Context, play: &Play, path: &str) -> Result<String>;
    /// every 10 s while it plays
    fn progress(&self, cx: &Context, play_id: &str, position: f64, paused: bool) -> Result<()>;
    /// the play ends; `Ok(true)`: watched to the end
    fn stop(&self, cx: &Context, play_id: &str, position: f64) -> Result<bool>;
}
