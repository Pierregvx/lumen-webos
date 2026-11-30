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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PlayMode {
    #[default]
    Direct,
    Stream,
    Transcode,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct AudioTrack {
    pub index: u32,
    pub label: String,
    pub lang: String,
    pub is_default: bool,
    /// (v2) its place among the file's audio tracks, 0 first: a hint for the pipeline's index when the pipeline names no languages
    pub ordinal: Option<u32>,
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

/// (v2) The intro and the end credits, in seconds into the file
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Segments {
    /// (start, end)
    pub intro: Option<(f64, f64)>,
    /// where the end credits start (the next-episode card shows from there)
    pub credits: Option<f64>,
    pub credits_end: Option<f64>,
}

/// (v2) The episode that comes next, for the next-episode card
#[derive(Clone, Debug, PartialEq, Default)]
pub struct NextUp {
    pub id: String,
    /// « S2 E5 · Fifth »
    pub label: String,
    /// its still, a whole address
    pub still_url: Option<String>,
}

/// (v2) The seek bar's pictures: sheets of `cols` × `rows` pictures of `width` × `height`, one every `interval_ms`; picture i is on sheet
/// i / (cols × rows), at column i % cols and row (i / cols) % rows. Sheet n is at `{sheets}/{n}.jpg`, fetched with `picture_headers`.
/// Lumen Native fetches only single pictures, never a sheet: `{sheets}/{n}.jpg?tile={k}` must give picture k of sheet n alone, at most
/// 320 × 180 (Ciné Pierro's server cuts it out); an answer bigger than 256 KB is taken for a whole sheet and not decoded.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Trickplay {
    pub width: u32,
    pub height: u32,
    pub cols: u32,
    pub rows: u32,
    pub count: u32,
    pub interval_ms: u32,
    /// a whole address, with no trailing slash
    pub sheets: String,
}

/// (v2) A series' episodes, for the player's list
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Episodes {
    /// the episode Play starts (in progress, else the next not watched, else the first)
    pub next: Option<String>,
    pub seasons: Vec<EpisodeSeason>,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct EpisodeSeason {
    pub number: u32,
    /// « Saison 2 », « Épisodes spéciaux »
    pub label: String,
    pub episodes: Vec<EpisodeCard>,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct EpisodeCard {
    pub id: String,
    pub season: u32,
    pub number: Option<u32>,
    pub name: String,
    /// « 3. Name »
    pub label: String,
    pub minutes: Option<u32>,
    pub watched: bool,
    /// 0..1, while in progress
    pub progress: Option<f32>,
    /// a whole address
    pub still_url: Option<String>,
}

/// A play the source started
#[derive(Clone, Debug, PartialEq, Default)]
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
    /// (v2) the film's or the series' name
    pub title: Option<String>,
    /// (v2) an episode's series (for `PlaySource::episodes`)
    pub series_id: Option<String>,
    /// (v2) none: Lumen asks Jellyfin
    pub segments: Option<Segments>,
    /// (v2) the episode after this one
    pub next: Option<NextUp>,
    /// (v2) the seek bar's pictures, once made
    pub trickplay: Option<Trickplay>,
}

pub trait PlaySource: Send + Sync {
    fn open(&self, cx: &Context, ask: &PlayAsk) -> Result<Play>;
    /// a subtitle of the play as WebVTT text
    fn subtitle(&self, cx: &Context, play: &Play, path: &str) -> Result<String>;
    /// every 10 s while it plays
    fn progress(&self, cx: &Context, play_id: &str, position: f64, paused: bool) -> Result<()>;
    /// the play ends; `Ok(true)`: watched to the end
    fn stop(&self, cx: &Context, play_id: &str, position: f64) -> Result<bool>;
    /// (v2) a series' episodes for the player's list (`Play::series_id`); `Ok(None)`: not this source's to give (Lumen asks Jellyfin)
    fn episodes(&self, _cx: &Context, _series_id: &str) -> Result<Option<Episodes>> {
        Ok(None)
    }
}
