//! What the player plays and who hears about it: `PlayRequest` (what `App::open_player` takes), `Stream` (what is loaded), and `Sources`,
//! the blocking calls the player makes on its own worker thread. The plugin's hooks come first (`PlaySource`, `SubtitleSource`,
//! `ChoiceStore`); when no plugin gives one, or the plugin fails to open a title, Lumen's own Jellyfin core (`src/jellyfin.rs`, lot F2, which
//! implements the same `PlaySource`) plays it. A play's reports and subtitles go back to whoever opened it. docs/plans/native-films.md, P1/P2.

use super::episodes::{self, About, Episode};
use super::next::{self, Segments};
use crate::plugins::{self, Outcome};
use lumen_plugin_api::{AudioChoice, Context, Episodes, NextUp, Play, PlayAsk, PlaySource, SavedChoice, SubtitleLoad, SubtitleState, SubtitleTrack};
use std::sync::{mpsc, Arc};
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
    /// a play a plugin already started (its `PlaySource::open`)
    Play { play: Play, title: String, title_id: String },
}

impl PlayRequest {
    pub fn title(&self) -> &str {
        match self {
            PlayRequest::Ask { title, .. } | PlayRequest::Play { title, .. } => title,
        }
    }

    /// what the web Lumen is given if this cannot play here (`{"play":{id,ticks}}`)
    pub fn web_id(&self) -> &str {
        match self {
            PlayRequest::Ask { id, .. } => id,
            PlayRequest::Play { play, .. } => &play.item_id,
        }
    }

    pub fn from_ms(&self) -> Option<u64> {
        match self {
            PlayRequest::Ask { from_s, .. } => from_s.map(|s| (s.max(0.0) * 1000.0) as u64),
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
    /// its place among the file's audio tracks, when the source says (plugin API v2): the pipeline's index when it names no languages
    pub ordinal: Option<u32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Sub {
    pub index: u32,
    pub label: String,
    pub lang: Option<String>,
    pub is_default: bool,
    pub is_forced: bool,
    /// where it is fetched: the path given back to `PlaySource::subtitle`
    pub at: String,
}

/// Who started the play, so the reports and the subtitles go back there.
#[derive(Clone, Debug, PartialEq)]
pub enum By {
    Plugin(Box<Play>),
    /// Lumen's own Jellyfin core
    Core(Box<Play>),
}

impl By {
    pub fn play(&self) -> &Play {
        match self {
            By::Plugin(play) | By::Core(play) => play,
        }
    }
}

/// A title ready to load.
#[derive(Clone, Debug, PartialEq)]
pub struct Stream {
    pub url: String,
    /// the file playing (a Jellyfin item): its timing is kept under this id
    pub item_id: String,
    /// the film or series its subtitle and audio choice is kept for
    pub title_id: String,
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
    /// a play the plugin (`by_plugin`) or the core started
    pub fn of_play(play: Play, by_plugin: bool, title_id: &str, web_id: &str) -> Stream {
        Stream {
            url: play.url.clone(),
            item_id: play.item_id.clone(),
            title_id: if title_id.is_empty() { play.item_id.clone() } else { title_id.to_string() },
            start_ms: (play.start.max(0.0) * 1000.0) as u64,
            runtime_ms: (play.runtime > 0.0).then(|| (play.runtime * 1000.0) as u64),
            audio: play.audio.iter().map(|a| Audio { index: a.index, label: a.label.clone(), lang: lang_of(&a.lang), is_default: a.is_default, ordinal: a.ordinal }).collect(),
            audio_index: play.audio_index,
            subs: play
                .subs
                .iter()
                .map(|s| Sub { index: s.index, label: s.label.clone(), lang: lang_of(&s.lang), is_default: s.is_default, is_forced: s.is_forced, at: s.path.clone() })
                .collect(),
            web_id: if web_id.is_empty() { play.item_id.clone() } else { web_id.to_string() },
            by: if by_plugin { By::Plugin(Box::new(play)) } else { By::Core(Box::new(play)) },
        }
    }

    /// the audio track the source plays first, by its place in `audio`
    pub fn first_audio(&self) -> Option<usize> {
        let by_index = self.audio_index.and_then(|i| self.audio.iter().position(|a| a.index == i));
        by_index.or_else(|| self.audio.iter().position(|a| a.is_default)).or(if self.audio.is_empty() { None } else { Some(0) })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Report {
    Start,
    Progress,
    Stop,
}

/// The blocking calls the player makes, on its worker thread. `Lumen` is the real one; the shots and tests have `fake::FakeSources`.
pub trait Sources: Send + Sync {
    /// the stream, and the choices kept for it by the plugin (none: no plugin keeps them, or it has nothing)
    fn open(&self, ask: &PlayRequest) -> Result<(Stream, Option<SavedChoice>), String>;
    fn subtitle(&self, stream: &Stream, sub: &Sub) -> Result<SubtitleLoad, String>;
    /// `Ok(Some(true))`: a stop the source says was watched to the end
    fn report(&self, stream: &Stream, report: Report, position_s: f64, paused: bool) -> Result<Option<bool>, String>;
    fn keep_subtitle(&self, title_id: &str, track: Option<SubtitleTrack>);
    fn keep_audio(&self, title_id: &str, choice: Option<AudioChoice>);
    fn keep_offset(&self, file_id: &str, seconds: f64);
    fn flush(&self);
    /// what is around the title playing: its series' episodes and its segments (lot P3); read from Jellyfin, since the plugin API gives
    /// neither yet. Empty when Jellyfin has nothing or Lumen is not signed in to it.
    fn about(&self, stream: &Stream) -> Result<About, String>;
}

/// The plugin side of the player's calls. `None`: no active plugin gives that hook. `Some(Err)`: it refused or failed.
pub trait PluginCalls: Send + Sync {
    fn open(&self, ask: PlayAsk) -> Option<Result<Play, String>>;
    /// a subtitle still on its way (`SubtitleSource`); `Some(Ok(None))`: not the plugin's to give
    fn live_subtitle(&self, item_id: String, media_source_id: String, index: u32) -> Option<Result<Option<SubtitleLoad>, String>>;
    fn subtitle(&self, play: Play, path: String) -> Option<Result<String, String>>;
    fn progress(&self, play_id: String, position_s: f64, paused: bool) -> Option<Result<(), String>>;
    fn stop(&self, play_id: String, position_s: f64) -> Option<Result<bool, String>>;
    fn choices(&self, title_id: String, file_id: String) -> Option<Result<Option<SavedChoice>, String>>;
    fn keep(&self, keep: Keep);
    /// a series' episodes (`PlaySource::episodes`, plugin API v2); `Some(Ok(None))`: not the plugin's to give
    fn episodes(&self, series_id: String) -> Option<Result<Option<Episodes>, String>>;
}

/// A choice sent to the plugin's `ChoiceStore`, which decides when to save it.
#[derive(Clone, Debug, PartialEq)]
pub enum Keep {
    Subtitle(String, Option<SubtitleTrack>),
    Audio(String, Option<AudioChoice>),
    Offset(String, f64),
    Flush,
}

/// A call into the plugin registry, waited for here (on the player's worker, never on the draw thread). None: no plugin gives that hook.
fn waited<T: Send + 'static>(start: impl FnOnce(Box<dyn FnOnce(Outcome<T>) + Send>) -> bool) -> Option<Result<T, String>> {
    let (tx, rx) = mpsc::channel();
    let asked = start(Box::new(move |outcome| {
        let _ = tx.send(outcome);
    }));
    if !asked {
        return None;
    }
    // the registry cuts a call after 20 s and answers Failed, so this always comes back
    Some(match rx.recv_timeout(Duration::from_secs(30)).unwrap_or_else(|_| Outcome::Failed("no answer".into())) {
        Outcome::Done(v) => Ok(v),
        Outcome::Refused(why) => Err(why.message),
        Outcome::Failed(why) => Err(why),
    })
}

/// The plugins as the registry runs them: guarded, cut after 20 s, set aside after three failures.
struct Registered;

impl PluginCalls for Registered {
    fn open(&self, ask: PlayAsk) -> Option<Result<Play, String>> {
        let r = plugins::registry()?;
        waited(|then| r.player("player.open", move |p, cx| p.open(cx, &ask), then))
    }
    fn live_subtitle(&self, item: String, source: String, index: u32) -> Option<Result<Option<SubtitleLoad>, String>> {
        let r = plugins::registry()?;
        waited(|then| r.subtitles("player.subtitle", move |s, cx| s.load(cx, &item, &source, index), then))
    }
    fn subtitle(&self, play: Play, path: String) -> Option<Result<String, String>> {
        let r = plugins::registry()?;
        waited(|then| r.player("player.subtitle", move |p, cx| p.subtitle(cx, &play, &path), then))
    }
    fn progress(&self, id: String, position_s: f64, paused: bool) -> Option<Result<(), String>> {
        let r = plugins::registry()?;
        waited(|then| r.player("player.progress", move |p, cx| p.progress(cx, &id, position_s, paused), then))
    }
    fn stop(&self, id: String, position_s: f64) -> Option<Result<bool, String>> {
        let r = plugins::registry()?;
        waited(|then| r.player("player.stop", move |p, cx| p.stop(cx, &id, position_s), then))
    }
    fn choices(&self, title_id: String, file_id: String) -> Option<Result<Option<SavedChoice>, String>> {
        let r = plugins::registry()?;
        waited(|then| r.choices("player.choices", move |s, cx| s.load(cx, &title_id, &file_id), then))
    }
    fn episodes(&self, series_id: String) -> Option<Result<Option<Episodes>, String>> {
        let r = plugins::registry()?;
        waited(|then| r.player("player.episodes", move |p, cx| p.episodes(cx, &series_id), then))
    }
    fn keep(&self, keep: Keep) {
        let Some(r) = plugins::registry() else { return };
        r.choices(
            "player.keep",
            move |s, cx| {
                match keep {
                    Keep::Subtitle(title, track) => s.subtitle(cx, &title, track),
                    Keep::Audio(title, choice) => s.audio(cx, &title, choice),
                    Keep::Offset(file, seconds) => s.offset(cx, &file, seconds),
                    Keep::Flush => s.flush(cx),
                }
                Ok(())
            },
            |_| (),
        );
    }
}

/// Lumen's Jellyfin core as a `PlaySource` the player holds.
struct Core;

impl PlaySource for Core {
    fn open(&self, cx: &Context, ask: &PlayAsk) -> lumen_plugin_api::Result<Play> {
        crate::jellyfin::core().open(cx, ask)
    }
    fn subtitle(&self, cx: &Context, play: &Play, path: &str) -> lumen_plugin_api::Result<String> {
        crate::jellyfin::core().subtitle(cx, play, path)
    }
    fn progress(&self, cx: &Context, play_id: &str, position: f64, paused: bool) -> lumen_plugin_api::Result<()> {
        crate::jellyfin::core().progress(cx, play_id, position, paused)
    }
    fn stop(&self, cx: &Context, play_id: &str, position: f64) -> lumen_plugin_api::Result<bool> {
        crate::jellyfin::core().stop(cx, play_id, position)
    }
}

/// The plugin first (when one gives the hook), then the Jellyfin core.
pub struct Lumen {
    plugin: Box<dyn PluginCalls>,
    core: Arc<dyn PlaySource>,
    core_cx: Context,
}

fn noted<T>(what: &str, answer: Option<Result<T, String>>) -> Option<T> {
    match answer? {
        Ok(v) => Some(v),
        Err(why) => {
            crate::note!("player: plugin {}: {}", what, why);
            None
        }
    }
}

impl Lumen {
    /// the plugins as the registry runs them, then `src/jellyfin.rs`
    pub fn real() -> Lumen {
        Lumen { plugin: Box::new(Registered), core: Arc::new(Core), core_cx: crate::jellyfin::context() }
    }

    #[cfg(test)]
    pub fn with(plugin: Box<dyn PluginCalls>, core: Arc<dyn PlaySource>, core_cx: Context) -> Lumen {
        Lumen { plugin, core, core_cx }
    }

    fn ask(id: &str, from_s: Option<f64>) -> PlayAsk {
        PlayAsk { id: id.to_string(), from: from_s, caps: CAPS.iter().map(|(k, v)| (k.to_string(), *v)).collect(), max_bitrate: None }
    }
}

impl Sources for Lumen {
    fn open(&self, request: &PlayRequest) -> Result<(Stream, Option<SavedChoice>), String> {
        let stream = match request {
            PlayRequest::Play { play, title_id, .. } => Stream::of_play(play.clone(), true, title_id, &play.item_id),
            PlayRequest::Ask { id, from_s, title_id, .. } => {
                let title_id = title_id.as_deref().unwrap_or(id);
                match noted("open", self.plugin.open(Lumen::ask(id, *from_s))) {
                    Some(play) => Stream::of_play(play, true, title_id, id),
                    None => {
                        let play = self.core.open(&self.core_cx, &Lumen::ask(id, *from_s)).map_err(|e| e.message)?;
                        Stream::of_play(play, false, title_id, id)
                    }
                }
            }
        };
        let saved = noted("choices", self.plugin.choices(stream.title_id.clone(), stream.item_id.clone())).flatten();
        Ok((stream, saved))
    }

    fn subtitle(&self, stream: &Stream, sub: &Sub) -> Result<SubtitleLoad, String> {
        let play = stream.by.play();
        if let Some(load) = noted("live subtitle", self.plugin.live_subtitle(play.item_id.clone(), play.media_source_id.clone(), sub.index)).flatten() {
            return Ok(load);
        }
        let vtt = match &stream.by {
            By::Plugin(play) => self.plugin.subtitle((**play).clone(), sub.at.clone()).unwrap_or_else(|| Err("no plugin plays it any more".into()))?,
            By::Core(play) => self.core.subtitle(&self.core_cx, play, &sub.at).map_err(|e| e.message)?,
        };
        Ok(SubtitleLoad { state: SubtitleState::Ready, until: 0.0, vtt })
    }

    fn report(&self, stream: &Stream, report: Report, position_s: f64, paused: bool) -> Result<Option<bool>, String> {
        let play_id = stream.by.play().play_id.clone();
        let gone = || Err::<Option<bool>, String>("no plugin plays it any more".into());
        match (&stream.by, report) {
            // the open was the start: the source heard it then
            (_, Report::Start) => Ok(None),
            (By::Plugin(_), Report::Progress) => self.plugin.progress(play_id, position_s, paused).map_or_else(gone, |r| r.map(|_| None)),
            (By::Plugin(_), Report::Stop) => self.plugin.stop(play_id, position_s).map_or_else(gone, |r| r.map(Some)),
            (By::Core(_), Report::Progress) => self.core.progress(&self.core_cx, &play_id, position_s, paused).map(|_| None).map_err(|e| e.message),
            (By::Core(_), Report::Stop) => self.core.stop(&self.core_cx, &play_id, position_s).map(Some).map_err(|e| e.message),
        }
    }

    fn keep_subtitle(&self, title_id: &str, track: Option<SubtitleTrack>) {
        self.plugin.keep(Keep::Subtitle(title_id.to_string(), track));
    }

    fn keep_audio(&self, title_id: &str, choice: Option<AudioChoice>) {
        self.plugin.keep(Keep::Audio(title_id.to_string(), choice));
    }

    fn keep_offset(&self, file_id: &str, seconds: f64) {
        self.plugin.keep(Keep::Offset(file_id.to_string(), seconds));
    }

    fn flush(&self) {
        self.plugin.keep(Keep::Flush);
    }

    fn about(&self, stream: &Stream) -> Result<About, String> {
        use crate::jellyfin::{self, Picture};
        let cx = &self.core_cx;
        // a plugin's play may say it all (plugin API v2): its segments, the next episode, the series' episodes
        let given = match &stream.by {
            By::Plugin(play) => Some(&**play),
            By::Core(_) => None,
        };
        let given_segments = given.and_then(|p| p.segments).map(|s| Segments { intro: s.intro, outro_start: s.credits });
        let next_up = given.and_then(|p| p.next.as_ref()).map(next_up_of);
        if let Some(play) = given {
            match &play.series_id {
                Some(series_id) => {
                    if let Some(list) = noted("episodes", self.plugin.episodes(series_id.clone())).flatten() {
                        let segments = given_segments.unwrap_or_else(|| jellyfin::media_segments(cx, &stream.item_id).map(|v| next::segments_of(&v)).unwrap_or_default());
                        return Ok(About { series: play.title.clone().unwrap_or_default(), series_id: Some(series_id.clone()), episodes: episodes_of(&list), segments, next_up });
                    }
                }
                // a film the plugin knows the segments of
                None if given_segments.is_some() => return Ok(About { segments: given_segments.unwrap_or_default(), next_up, ..About::default() }),
                None => {}
            }
        }
        let segments = given_segments.unwrap_or_else(|| jellyfin::media_segments(cx, &stream.item_id).map(|v| next::segments_of(&v)).unwrap_or_default());
        let item = jellyfin::item(cx, &stream.item_id).map_err(|e| e.message)?;
        let Some(series_id) = item.as_ref().and_then(|it| it.series_id.clone()).filter(|_| item.as_ref().is_some_and(|it| it.kind == lumen_plugin_api::ItemKind::Episode)) else {
            return Ok(About { segments, next_up, ..About::default() });
        };
        let signed = crate::jellyfin::sign_in();
        let seasons = jellyfin::episodes(cx, &series_id).map_err(|e| e.message)?;
        let episodes = seasons
            .into_iter()
            .flat_map(|s| s.episodes)
            .map(|e| Episode {
                still: signed.as_ref().and_then(|j| jellyfin::picture_url(j, &e, Picture::Still, episodes::CARD_W as u32, episodes::STILL_H as u32)),
                season: e.season.unwrap_or(0),
                number: e.episode,
                name: e.name.clone().unwrap_or_else(|| e.title.clone()),
                label: e.subtitle.clone().unwrap_or_else(|| e.title.clone()),
                minutes: e.minutes,
                played: e.played,
                progress: e.progress,
                id: e.id,
            })
            .collect();
        Ok(About { series: item.map(|it| it.title).unwrap_or_default(), series_id: Some(series_id), episodes, segments, next_up })
    }
}

/// A plugin's list as the player's: seasons in order, specials (season 0) left out unless there is nothing else; the bar's « S2 E4 · Name »
pub fn episodes_of(list: &Episodes) -> Vec<Episode> {
    let regular = list.seasons.iter().any(|s| s.number > 0 && !s.episodes.is_empty());
    list.seasons
        .iter()
        .filter(|s| !regular || s.number > 0)
        .flat_map(|s| &s.episodes)
        .map(|e| Episode {
            id: e.id.clone(),
            season: e.season,
            number: e.number,
            name: e.name.clone(),
            label: match e.number {
                Some(n) => format!("S{} E{n} · {}", e.season, e.name),
                None => e.name.clone(),
            },
            minutes: e.minutes,
            played: e.watched,
            progress: e.progress,
            still: e.still_url.clone(),
        })
        .collect()
}

fn next_up_of(n: &NextUp) -> Episode {
    Episode { id: n.id.clone(), name: n.label.clone(), label: n.label.clone(), still: n.still_url.clone(), ..Episode::default() }
}

/// One plugin called directly, with no registry (tests).
#[cfg(test)]
pub struct Direct {
    pub plugin: Arc<dyn lumen_plugin_api::LumenPlugin>,
    pub cx: Context,
}

#[cfg(test)]
impl PluginCalls for Direct {
    fn open(&self, ask: PlayAsk) -> Option<Result<Play, String>> {
        Some(self.plugin.player()?.open(&self.cx, &ask).map_err(|e| e.message))
    }
    fn live_subtitle(&self, item: String, source: String, index: u32) -> Option<Result<Option<SubtitleLoad>, String>> {
        Some(self.plugin.subtitles()?.load(&self.cx, &item, &source, index).map_err(|e| e.message))
    }
    fn subtitle(&self, play: Play, path: String) -> Option<Result<String, String>> {
        Some(self.plugin.player()?.subtitle(&self.cx, &play, &path).map_err(|e| e.message))
    }
    fn progress(&self, id: String, position_s: f64, paused: bool) -> Option<Result<(), String>> {
        Some(self.plugin.player()?.progress(&self.cx, &id, position_s, paused).map_err(|e| e.message))
    }
    fn stop(&self, id: String, position_s: f64) -> Option<Result<bool, String>> {
        Some(self.plugin.player()?.stop(&self.cx, &id, position_s).map_err(|e| e.message))
    }
    fn choices(&self, title_id: String, file_id: String) -> Option<Result<Option<SavedChoice>, String>> {
        Some(self.plugin.choices()?.load(&self.cx, &title_id, &file_id).map_err(|e| e.message))
    }
    fn episodes(&self, series_id: String) -> Option<Result<Option<Episodes>, String>> {
        Some(self.plugin.player()?.episodes(&self.cx, &series_id).map_err(|e| e.message))
    }
    fn keep(&self, keep: Keep) {
        let Some(store) = self.plugin.choices() else { return };
        match keep {
            Keep::Subtitle(title, track) => store.subtitle(&self.cx, &title, track),
            Keep::Audio(title, choice) => store.audio(&self.cx, &title, choice),
            Keep::Offset(file, seconds) => store.offset(&self.cx, &file, seconds),
            Keep::Flush => store.flush(&self.cx),
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use lumen_plugin_api::testing::FakeHost;
    use lumen_plugin_api::{AudioTrack, ChoiceStore, LumenPlugin, PlayMode, PlaySubtitle, PluginError, SubtitleChoice, SubtitleSource};
    use std::sync::Mutex;

    pub fn play(id: &str) -> Play {
        Play {
            play_id: format!("{id}-play"),
            mode: PlayMode::Direct,
            url: "fake:55".into(),
            item_id: "e1".into(),
            media_source_id: "ms1".into(),
            play_session_id: "ps1".into(),
            start: 600.5,
            runtime: 3300.0,
            audio_index: Some(3),
            audio: vec![
                AudioTrack { index: 2, label: "Français E-AC3 5.1".into(), lang: "fre".into(), is_default: true, ordinal: None },
                AudioTrack { index: 3, label: "English E-AC3 5.1".into(), lang: "eng".into(), is_default: false, ordinal: None },
            ],
            subs: vec![PlaySubtitle { index: 5, label: "English".into(), lang: "eng".into(), is_default: false, is_forced: false, path: "/subs/5.vtt".into() }],
            ..Play::default()
        }
    }

    /// A plugin or a Jellyfin that says what it was asked. `opens`: whether it opens titles; `live`: its SubtitleSource gives cues.
    #[derive(Default)]
    pub struct Fake {
        pub name: &'static str,
        pub opens: bool,
        pub plays: bool,
        pub live: bool,
        pub keeps: bool,
        pub heard: Mutex<Vec<String>>,
    }

    impl Fake {
        pub fn heard(&self) -> Vec<String> {
            self.heard.lock().unwrap().clone()
        }
        fn hear(&self, what: String) {
            self.heard.lock().unwrap().push(what);
        }
    }

    impl PlaySource for Fake {
        fn open(&self, _cx: &Context, ask: &PlayAsk) -> lumen_plugin_api::Result<Play> {
            self.hear(format!("open {} {:?}", ask.id, ask.from));
            if self.opens { Ok(play(self.name)) } else { Err(PluginError::new(format!("{} cannot", self.name))) }
        }
        fn subtitle(&self, _cx: &Context, _play: &Play, path: &str) -> lumen_plugin_api::Result<String> {
            self.hear(format!("subtitle {path}"));
            Ok(format!("WEBVTT\n\n00:01.000 --> 00:02.000\n{}\n", self.name))
        }
        fn progress(&self, _cx: &Context, play_id: &str, position: f64, paused: bool) -> lumen_plugin_api::Result<()> {
            self.hear(format!("progress {play_id} {position} {paused}"));
            Ok(())
        }
        fn stop(&self, _cx: &Context, play_id: &str, position: f64) -> lumen_plugin_api::Result<bool> {
            self.hear(format!("stop {play_id} {position}"));
            Ok(position > 3000.0)
        }
    }

    impl SubtitleSource for Fake {
        fn load(&self, _cx: &Context, item: &str, _source: &str, index: u32) -> lumen_plugin_api::Result<Option<SubtitleLoad>> {
            self.hear(format!("live {item} {index}"));
            Ok(Some(SubtitleLoad { state: SubtitleState::Partial, until: 60.0, vtt: "WEBVTT\n\n00:01.000 --> 00:02.000\nlive\n".into() }))
        }
    }

    impl ChoiceStore for Fake {
        fn load(&self, _cx: &Context, title_id: &str, file_id: &str) -> lumen_plugin_api::Result<Option<SavedChoice>> {
            self.hear(format!("choices {title_id} {file_id}"));
            Ok(Some(SavedChoice { subtitle: Some(SubtitleChoice::Off), audio: None, offset: Some(0.5) }))
        }
        fn subtitle(&self, _cx: &Context, title_id: &str, track: Option<SubtitleTrack>) {
            self.hear(format!("keep subtitle {title_id} {:?}", track.map(|t| t.index)));
        }
        fn offset(&self, _cx: &Context, file_id: &str, seconds: f64) {
            self.hear(format!("keep offset {file_id} {seconds}"));
        }
        fn flush(&self, _cx: &Context) {
            self.hear("flush".into());
        }
    }

    impl LumenPlugin for Fake {
        fn id(&self) -> &'static str {
            "fake"
        }
        fn name(&self) -> &'static str {
            "Fake"
        }
        fn description(&self) -> &'static str {
            ""
        }
        fn player(&self) -> Option<&dyn PlaySource> {
            self.plays.then_some(self as &dyn PlaySource)
        }
        fn subtitles(&self) -> Option<&dyn SubtitleSource> {
            self.live.then_some(self as &dyn SubtitleSource)
        }
        fn choices(&self) -> Option<&dyn ChoiceStore> {
            self.keeps.then_some(self as &dyn ChoiceStore)
        }
    }

    /// Lumen with a fake plugin and a fake Jellyfin core
    pub fn lumen(plugin: Arc<Fake>, jellyfin: Arc<Fake>) -> Lumen {
        let host = FakeHost::new();
        Lumen::with(Box::new(Direct { plugin, cx: host.context("fake") }), jellyfin, host.context("jellyfin"))
    }

    fn ask(id: &str) -> PlayRequest {
        PlayRequest::Ask { id: id.into(), from_s: None, title: "T".into(), title_id: Some("series1".into()) }
    }

    #[test]
    fn a_plugins_play_becomes_a_stream_in_ms_with_its_tracks() {
        let s = Stream::of_play(play("p"), true, "series1", "e1");
        assert_eq!((s.start_ms, s.runtime_ms), (600_500, Some(3_300_000)));
        assert_eq!(s.first_audio().map(|i| s.audio[i].lang.as_deref()), Some(Some("eng")));
        assert_eq!(s.subs[0].at, "/subs/5.vtt");
        assert_eq!((s.title_id.as_str(), s.web_id.as_str()), ("series1", "e1"));
        assert!(matches!(s.by, By::Plugin(_)));
        let mut none = s.clone();
        none.audio_index = None;
        assert_eq!(none.first_audio(), Some(0), "the file's default");
        none.audio.clear();
        assert_eq!(none.first_audio(), None);
    }

    #[test]
    fn a_request_says_what_the_web_lumen_gets_if_it_cannot_play_here() {
        let ask = PlayRequest::Ask { id: "e9".into(), from_s: Some(12.5), title: "Ep".into(), title_id: None };
        assert_eq!((ask.web_id(), ask.from_ms(), ask.title()), ("e9", Some(12_500), "Ep"));
        let given = PlayRequest::Play { play: play("p"), title: "T".into(), title_id: "s".into() };
        assert_eq!((given.web_id(), given.from_ms()), ("e1", Some(600_500)));
    }

    #[test]
    fn the_plugin_opens_first_and_its_play_hears_the_reports() {
        let (plugin, jf) = (Arc::new(Fake { name: "plugin", opens: true, plays: true, keeps: true, ..Fake::default() }), Arc::new(Fake { name: "jf", opens: true, ..Fake::default() }));
        let l = lumen(plugin.clone(), jf.clone());
        let (stream, saved) = l.open(&ask("x1")).unwrap();
        assert!(matches!(stream.by, By::Plugin(_)));
        assert_eq!(saved.and_then(|s| s.offset), Some(0.5));
        assert_eq!(l.report(&stream, Report::Start, 600.0, false), Ok(None));
        l.report(&stream, Report::Progress, 610.0, true).unwrap();
        assert_eq!(l.report(&stream, Report::Stop, 3200.0, false), Ok(Some(true)));
        assert_eq!(plugin.heard(), ["open x1 None", "choices series1 e1", "progress plugin-play 610 true", "stop plugin-play 3200"]);
        assert!(jf.heard().is_empty(), "Jellyfin is not asked");
    }

    #[test]
    fn when_the_plugin_cannot_open_jellyfin_plays_it_and_hears_its_reports() {
        let (plugin, jf) = (Arc::new(Fake { name: "plugin", opens: false, plays: true, ..Fake::default() }), Arc::new(Fake { name: "jf", opens: true, ..Fake::default() }));
        let l = lumen(plugin.clone(), jf.clone());
        let (stream, saved) = l.open(&ask("x1")).unwrap();
        assert!(matches!(stream.by, By::Core(_)));
        assert_eq!(saved, None, "no plugin keeps choices");
        l.report(&stream, Report::Progress, 1.0, false).unwrap();
        l.report(&stream, Report::Stop, 2.0, false).unwrap();
        assert_eq!(plugin.heard(), ["open x1 None"]);
        assert_eq!(jf.heard(), ["open x1 None", "progress jf-play 1 false", "stop jf-play 2"]);
    }

    #[test]
    fn with_no_plugin_jellyfin_plays_and_when_neither_can_it_is_an_error() {
        let none = Arc::new(Fake::default());
        let jf = Arc::new(Fake { name: "jf", opens: true, ..Fake::default() });
        assert!(matches!(lumen(none.clone(), jf).open(&ask("x")).unwrap().0.by, By::Core(_)));
        let closed = Arc::new(Fake { name: "jf", ..Fake::default() });
        assert_eq!(lumen(none, closed).open(&ask("x")).map(|_| ()), Err("jf cannot".into()));
    }

    #[test]
    fn a_subtitle_comes_from_the_plugins_live_source_first_then_from_whoever_plays() {
        let jf = Arc::new(Fake { name: "jf", opens: true, ..Fake::default() });
        let live = Arc::new(Fake { name: "plugin", live: true, ..Fake::default() });
        let l = lumen(live.clone(), jf.clone());
        let (stream, _) = l.open(&ask("x")).unwrap();
        let got = l.subtitle(&stream, &stream.subs[0]).unwrap();
        assert_eq!((got.state, got.until), (SubtitleState::Partial, 60.0));
        assert_eq!(live.heard(), ["live e1 5"]);
        let l = lumen(Arc::new(Fake::default()), jf.clone());
        let got = l.subtitle(&stream, &stream.subs[0]).unwrap();
        assert_eq!(got.state, SubtitleState::Ready);
        assert!(got.vtt.contains("jf"));
        assert_eq!(jf.heard().last().map(String::as_str), Some("subtitle /subs/5.vtt"));
    }

    #[test]
    fn choices_made_go_to_the_plugins_store() {
        let plugin = Arc::new(Fake { name: "plugin", keeps: true, ..Fake::default() });
        let l = lumen(plugin.clone(), Arc::new(Fake::default()));
        l.keep_subtitle("s", Some(SubtitleTrack { index: 4, lang: None }));
        l.keep_offset("e", -0.25);
        l.flush();
        assert_eq!(plugin.heard(), ["keep subtitle s Some(4)", "keep offset e -0.25", "flush"]);
    }
}
