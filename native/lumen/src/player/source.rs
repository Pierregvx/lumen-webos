//! What the player plays and who hears about it: `PlayRequest` (what `App::open_player` takes), `Stream` (what is loaded), and `Sources`,
//! the blocking calls the player makes on its own threads: the plugin's `PlaySource`, `SubtitleSource` and `ChoiceStore` first, else
//! Jellyfin. Jellyfin is reached through `JellyfinPlay`, which `src/jellyfin.rs` (lot F2) gives with `set_jellyfin`; until then a title
//! no plugin plays falls back to the web Lumen. docs/plans/native-films.md, P1 and P2.

use crate::plugins::{self, Outcome};
use lumen_plugin_api::{AudioChoice, Play, PlayAsk, SavedChoice, SubtitleLoad, SubtitleState, SubtitleTrack};
use std::sync::{mpsc, Arc, OnceLock};
use std::time::Duration;

/// What the TV's media service plays as it is (docs/research/films-series-spikes.md, the spike of 2026-11-30): sent to the plugin's
/// `/play`, so the server picks direct play for them. (verify: Dolby Vision mode, spike i)
pub const CAPS: [(&str, bool); 10] =
    [("h264", true), ("hevc", true), ("av1", true), ("hdr10", true), ("dv", true), ("truehd", true), ("dts", true), ("eac3", true), ("ac3", true), ("mkv", true)];

/// What to play.
#[derive(Clone, Debug, PartialEq)]
pub enum PlayRequest {
    /// a film, a series (the source picks the episode) or an episode, by its Jellyfin id: the plugin's player opens it, else Jellyfin.
    /// `from_s`: a second to start at; none: where it was left. `title_id`: the film or series the subtitle choice is kept for.
    Ask { id: String, from_s: Option<f64>, title: String, title_id: Option<String> },
    /// the same, straight to Jellyfin
    Jellyfin { id: String, from_s: Option<f64>, title: String, title_id: Option<String> },
    /// a play a plugin already started (its `PlaySource::open`)
    Play { play: Play, title: String, title_id: String },
}

impl PlayRequest {
    pub fn title(&self) -> &str {
        match self {
            PlayRequest::Ask { title, .. } | PlayRequest::Jellyfin { title, .. } | PlayRequest::Play { title, .. } => title,
        }
    }

    /// what the web Lumen is given if this cannot play here (`{"play":{id,ticks}}`)
    pub fn web_id(&self) -> &str {
        match self {
            PlayRequest::Ask { id, .. } | PlayRequest::Jellyfin { id, .. } => id,
            PlayRequest::Play { play, .. } => &play.item_id,
        }
    }

    pub fn from_ms(&self) -> Option<u64> {
        match self {
            PlayRequest::Ask { from_s, .. } | PlayRequest::Jellyfin { from_s, .. } => from_s.map(|s| (s.max(0.0) * 1000.0) as u64),
            PlayRequest::Play { play, .. } => Some((play.start.max(0.0) * 1000.0) as u64),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Audio {
    /// the source's index (Jellyfin's stream index), not the pipeline's: the pipeline orders tracks its own way (spike e)
    pub index: u32,
    pub label: String,
    pub lang: Option<String>,
    pub is_default: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Sub {
    pub index: u32,
    pub label: String,
    pub lang: Option<String>,
    pub is_default: bool,
    pub is_forced: bool,
    /// where it is fetched: the plugin's path for `PlaySource::subtitle`, or Jellyfin's WebVTT address
    pub at: String,
}

/// Who started the play, so the reports and the subtitles go back there.
#[derive(Clone, Debug, PartialEq)]
pub enum By {
    Plugin(Box<Play>),
    Jellyfin,
}

/// A title ready to load.
#[derive(Clone, Debug, PartialEq)]
pub struct Stream {
    pub url: String,
    /// the file playing (a Jellyfin item)
    pub item_id: String,
    pub media_source_id: String,
    pub play_session_id: String,
    /// the film or series its subtitle and audio choice is kept for
    pub title_id: String,
    /// the episode's name, when the source knows it better than the request
    pub title: Option<String>,
    pub start_ms: u64,
    pub runtime_ms: Option<u64>,
    pub audio: Vec<Audio>,
    /// the audio track the source plays first (its saved choice, else the file's default)
    pub audio_index: Option<u32>,
    pub subs: Vec<Sub>,
    pub by: By,
    /// what the web Lumen is given if this cannot play here
    pub web_id: String,
}

fn lang_of(lang: &str) -> Option<String> {
    let lang = lang.trim();
    (!lang.is_empty()).then(|| lang.to_string())
}

impl Stream {
    /// a play a plugin started
    pub fn of_play(play: Play, title_id: &str, web_id: &str) -> Stream {
        Stream {
            url: play.url.clone(),
            item_id: play.item_id.clone(),
            media_source_id: play.media_source_id.clone(),
            play_session_id: play.play_session_id.clone(),
            title_id: title_id.to_string(),
            title: None,
            start_ms: (play.start.max(0.0) * 1000.0) as u64,
            runtime_ms: (play.runtime > 0.0).then(|| (play.runtime * 1000.0) as u64),
            audio: play.audio.iter().map(|a| Audio { index: a.index, label: a.label.clone(), lang: lang_of(&a.lang), is_default: a.is_default }).collect(),
            audio_index: play.audio_index,
            subs: play
                .subs
                .iter()
                .map(|s| Sub { index: s.index, label: s.label.clone(), lang: lang_of(&s.lang), is_default: s.is_default, is_forced: s.is_forced, at: s.path.clone() })
                .collect(),
            web_id: web_id.to_string(),
            by: By::Plugin(Box::new(play)),
        }
    }

    /// the audio track the source plays first
    pub fn first_audio(&self) -> Option<&Audio> {
        let by_index = self.audio_index.and_then(|i| self.audio.iter().find(|a| a.index == i));
        by_index.or_else(|| self.audio.iter().find(|a| a.is_default)).or_else(|| self.audio.first())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Report {
    Start,
    Progress,
    Stop,
}

/// Jellyfin for the player, given by `src/jellyfin.rs` (lot F2). All calls block; the player makes them on its own threads.
pub trait JellyfinPlay: Send + Sync {
    /// `PlaybackInfo` of an item (a series: its episode in progress, else the next), its static stream
    /// (`/Videos/<id>/stream?static=true&mediaSourceId=…&ApiKey=…`: Jellyfin 12 wants `ApiKey`, spike f), its text subtitles with their
    /// WebVTT address, its audio tracks, and where it was left (UserData) unless `from_s` says where to start.
    fn open(&self, id: &str, from_s: Option<f64>) -> Result<Stream, String>;
    /// a subtitle's WebVTT text (`sub.at`)
    fn subtitle(&self, stream: &Stream, sub: &Sub) -> Result<String, String>;
    /// `/Sessions/Playing`, `/Sessions/Playing/Progress`, `/Sessions/Playing/Stopped`
    fn report(&self, stream: &Stream, report: Report, position_s: f64, paused: bool) -> Result<(), String>;
}

static JELLYFIN: OnceLock<Arc<dyn JellyfinPlay>> = OnceLock::new();

/// Called once by `src/jellyfin.rs` when it is built in.
#[allow(dead_code)]
pub fn set_jellyfin(jellyfin: Arc<dyn JellyfinPlay>) {
    let _ = JELLYFIN.set(jellyfin);
}

fn jellyfin() -> Result<&'static Arc<dyn JellyfinPlay>, String> {
    JELLYFIN.get().ok_or_else(|| "Jellyfin is not built in yet".to_string())
}

/// The blocking calls the player makes, on its own threads. `Lumen` is the real one; the tests have their own.
pub trait Sources: Send + Sync {
    fn open(&self, ask: &PlayRequest) -> Result<Stream, String>;
    fn subtitle(&self, stream: &Stream, sub: &Sub) -> Result<SubtitleLoad, String>;
    /// `Ok(Some(true))`: a stop the source says was watched to the end
    fn report(&self, stream: &Stream, report: Report, position_s: f64, paused: bool) -> Result<Option<bool>, String>;
    /// the plugin's kept choice; none: no plugin keeps them, or it has nothing
    fn choices(&self, title_id: &str, file_id: &str) -> Option<SavedChoice>;
    fn keep_subtitle(&self, title_id: &str, track: Option<SubtitleTrack>);
    fn keep_audio(&self, title_id: &str, choice: Option<AudioChoice>);
    fn keep_offset(&self, file_id: &str, seconds: f64);
    fn flush(&self);
}

/// a call into the plugin registry, waited for here (never on the draw thread); none: no plugin gives that hook
fn waited<T: Send + 'static>(start: impl FnOnce(Box<dyn FnOnce(Outcome<T>) + Send>) -> bool) -> Option<Outcome<T>> {
    let (tx, rx) = mpsc::channel();
    let asked = start(Box::new(move |outcome| {
        let _ = tx.send(outcome);
    }));
    if !asked {
        return None;
    }
    // the registry cuts a call after 20 s and answers Failed, so this always comes back
    Some(rx.recv_timeout(Duration::from_secs(30)).unwrap_or_else(|_| Outcome::Failed("no answer".into())))
}

fn said<T>(what: &str, outcome: Option<Outcome<T>>) -> Option<T> {
    match outcome? {
        Outcome::Done(v) => Some(v),
        Outcome::Refused(why) => {
            crate::note!("player: {}: the plugin says {}", what, why.message);
            None
        }
        Outcome::Failed(why) => {
            crate::note!("player: {}: {}", what, why);
            None
        }
    }
}

fn plugin_play(stream: &Stream) -> Option<Play> {
    match &stream.by {
        By::Plugin(play) => Some((**play).clone()),
        By::Jellyfin => None,
    }
}

/// The plugin first (when one gives the hook), then Jellyfin.
pub struct Lumen;

impl Lumen {
    fn open_by_plugin(&self, id: &str, from_s: Option<f64>, title_id: &str) -> Option<Stream> {
        let registry = plugins::registry()?;
        let ask = PlayAsk { id: id.to_string(), from: from_s, caps: CAPS.iter().map(|(k, v)| (k.to_string(), *v)).collect(), max_bitrate: None };
        let play = said("open", waited(|then| registry.player("player.open", move |p, cx| p.open(cx, &ask), then)))?;
        Some(Stream::of_play(play, title_id, id))
    }
}

impl Sources for Lumen {
    fn open(&self, ask: &PlayRequest) -> Result<Stream, String> {
        match ask {
            PlayRequest::Play { play, title_id, .. } => Ok(Stream::of_play(play.clone(), title_id, &play.item_id)),
            PlayRequest::Ask { id, from_s, title_id, .. } => {
                let title_id = title_id.as_deref().unwrap_or(id);
                if let Some(stream) = self.open_by_plugin(id, *from_s, title_id) {
                    return Ok(stream);
                }
                jellyfin_open(id, *from_s, title_id)
            }
            PlayRequest::Jellyfin { id, from_s, title_id, .. } => jellyfin_open(id, *from_s, title_id.as_deref().unwrap_or(id)),
        }
    }

    fn subtitle(&self, stream: &Stream, sub: &Sub) -> Result<SubtitleLoad, String> {
        if let Some(registry) = plugins::registry() {
            let (item, source, index) = (stream.item_id.clone(), stream.media_source_id.clone(), sub.index);
            let live = waited(|then| registry.subtitles("player.subtitle", move |s, cx| s.load(cx, &item, &source, index), then));
            if let Some(Some(load)) = said("subtitle", live) {
                return Ok(load);
            }
            if let Some(play) = plugin_play(stream) {
                let path = sub.at.clone();
                let vtt = said("subtitle", waited(|then| registry.player("player.subtitle", move |p, cx| p.subtitle(cx, &play, &path), then)));
                return vtt.map(|vtt| SubtitleLoad { state: SubtitleState::Ready, until: 0.0, vtt }).ok_or_else(|| "the plugin gave no subtitle".into());
            }
        }
        let vtt = jellyfin()?.subtitle(stream, sub)?;
        Ok(SubtitleLoad { state: SubtitleState::Ready, until: 0.0, vtt })
    }

    fn report(&self, stream: &Stream, report: Report, position_s: f64, paused: bool) -> Result<Option<bool>, String> {
        let Some(play) = plugin_play(stream) else {
            return jellyfin()?.report(stream, report, position_s, paused).map(|_| None);
        };
        let registry = plugins::registry().ok_or("no plugins")?;
        let id = play.play_id.clone();
        match report {
            // the plugin's open was its start
            Report::Start => Ok(None),
            Report::Progress => said("progress", waited(|then| registry.player("player.progress", move |p, cx| p.progress(cx, &id, position_s, paused), then)))
                .map(|_| None)
                .ok_or_else(|| "no progress".into()),
            Report::Stop => said("stop", waited(|then| registry.player("player.stop", move |p, cx| p.stop(cx, &id, position_s), then)))
                .map(Some)
                .ok_or_else(|| "no stop".into()),
        }
    }

    fn choices(&self, title_id: &str, file_id: &str) -> Option<SavedChoice> {
        let registry = plugins::registry()?;
        let (title_id, file_id) = (title_id.to_string(), file_id.to_string());
        said("choices", waited(|then| registry.choices("player.choices", move |s, cx| s.load(cx, &title_id, &file_id), then)))?
    }

    fn keep_subtitle(&self, title_id: &str, track: Option<SubtitleTrack>) {
        let Some(registry) = plugins::registry() else { return };
        let title_id = title_id.to_string();
        registry.choices("player.keep_subtitle", move |s, cx| Ok(s.subtitle(cx, &title_id, track)), |_| ());
    }

    fn keep_audio(&self, title_id: &str, choice: Option<AudioChoice>) {
        let Some(registry) = plugins::registry() else { return };
        let title_id = title_id.to_string();
        registry.choices("player.keep_audio", move |s, cx| Ok(s.audio(cx, &title_id, choice)), |_| ());
    }

    fn keep_offset(&self, file_id: &str, seconds: f64) {
        let Some(registry) = plugins::registry() else { return };
        let file_id = file_id.to_string();
        registry.choices("player.keep_offset", move |s, cx| Ok(s.offset(cx, &file_id, seconds)), |_| ());
    }

    fn flush(&self) {
        let Some(registry) = plugins::registry() else { return };
        registry.choices("player.flush", |s, cx| Ok(s.flush(cx)), |_| ());
    }
}

fn jellyfin_open(id: &str, from_s: Option<f64>, title_id: &str) -> Result<Stream, String> {
    let mut stream = jellyfin()?.open(id, from_s)?;
    if stream.title_id.is_empty() {
        stream.title_id = title_id.to_string();
    }
    if stream.web_id.is_empty() {
        stream.web_id = id.to_string();
    }
    Ok(stream)
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_plugin_api::{AudioTrack, PlayMode, PlaySubtitle};

    pub fn play() -> Play {
        Play {
            play_id: "p1".into(),
            mode: PlayMode::Direct,
            url: "http://jf.example/Videos/e1/stream?static=true".into(),
            item_id: "e1".into(),
            media_source_id: "ms1".into(),
            play_session_id: "ps1".into(),
            start: 600.5,
            runtime: 3300.0,
            audio_index: Some(3),
            audio: vec![
                AudioTrack { index: 2, label: "Français E-AC3 5.1".into(), lang: "fre".into(), is_default: true },
                AudioTrack { index: 3, label: "English E-AC3 5.1".into(), lang: "eng".into(), is_default: false },
            ],
            subs: vec![PlaySubtitle { index: 5, label: "English".into(), lang: "eng".into(), is_default: false, is_forced: false, path: "/subs/5.vtt".into() }],
            coming: None,
        }
    }

    #[test]
    fn a_plugins_play_becomes_a_stream_in_ms_with_its_tracks() {
        let s = Stream::of_play(play(), "series1", "e1");
        assert_eq!((s.start_ms, s.runtime_ms), (600_500, Some(3_300_000)));
        assert_eq!(s.first_audio().map(|a| a.lang.as_deref()), Some(Some("eng")));
        assert_eq!(s.subs[0].at, "/subs/5.vtt");
        assert_eq!((s.title_id.as_str(), s.web_id.as_str()), ("series1", "e1"));
        assert!(matches!(s.by, By::Plugin(_)));
        let mut none = s.clone();
        none.audio_index = None;
        assert_eq!(none.first_audio().map(|a| a.index), Some(2));
    }

    #[test]
    fn a_request_says_what_the_web_lumen_gets_if_it_cannot_play_here() {
        let ask = PlayRequest::Ask { id: "e9".into(), from_s: Some(12.5), title: "Ep".into(), title_id: None };
        assert_eq!((ask.web_id(), ask.from_ms(), ask.title()), ("e9", Some(12_500), "Ep"));
        let given = PlayRequest::Play { play: play(), title: "T".into(), title_id: "s".into() };
        assert_eq!((given.web_id(), given.from_ms()), ("e1", Some(600_500)));
    }

    #[test]
    fn without_a_plugin_or_jellyfin_a_title_cannot_open_here() {
        let ask = PlayRequest::Jellyfin { id: "e9".into(), from_s: None, title: "Ep".into(), title_id: None };
        assert!(Lumen.open(&ask).is_err());
    }
}
