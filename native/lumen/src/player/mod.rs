//! The player: one title full screen on the TV's media service, under a window cleared to alpha 0, with the bar, the subtitles and the
//! Subtitles and Audio menus drawn over it; for an episode, the series' episode list, the next-episode card and Skip intro; while a jump
//! is pending, the seek bar's picture over the pill (`trick.rs`); after a play watched to the end, « You finished X » to rate it (over
//! what is under the player once it closes: `films::panels::AfterPlay`). Lots 0, P1, P2, P3 and P4 in docs/plans/native-films.md.
//!
//! `App::open_player(PlayRequest)` opens a title: the plugin's player first, else Lumen's Jellyfin core (`source.rs`), on the player's own
//! worker thread; the subtitle and audio chosen by the web's rules and the kept choices; the reports while it plays; and the web Lumen's
//! `{"play":…}` when it cannot play here. On dev builds `{"view":"player-probe"}` opens it empty, `nctl.mjs play <url> [startMs]` loads an
//! address into it, and `nctl.mjs open <id> [fromS]` opens a title as `open_player` does.

pub mod bar;
pub mod choices;
pub mod episodes;
pub mod fake;
pub mod luna;
pub mod media;
pub mod next;
pub mod report;
pub mod source;
pub mod subs;
pub mod subs_menu;
pub mod trick;
pub mod vtt;

#[cfg(feature = "dev")]
use crate::control::{said, Answer};
use crate::ffi::*;
use crate::home::Key;
use crate::i18n::t;
use crate::{clock, note, ticks, App, APP_ID};
use lumen_plugin_api::{AudioChoice, ItemKind, RatedTitle, SubtitleState, SubtitleTrack};
use media::{Media, MediaSession, StartBy, State};
use report::Reports;
use serde_json::{json, Value};
pub use source::PlayRequest;
use source::{Report, Sources, Stream};
use std::sync::{mpsc, Arc, Mutex};
use subs_menu::{Act, Chosen, Did, Kind};

/// a Left or Right press jumps this far; presses add up and the seek goes once they stop
const JUMP_MS: i64 = 10_000;
const FAST_JUMP_MS: i64 = 30_000;
const JUMP_SETTLE_MS: u32 = 700;
const BAR_MS: u32 = 5000;
const BAR_FADE_MS: u32 = 300;
const KEYS_KEPT: usize = 24;
const UNLOAD_SEND_MS: u64 = 400;
/// a subtitle still on its way (Jellyfin extracting it) is asked for again this often
const SUB_AGAIN_MS: u32 = 5000;

// SDL's scancodes for the media keys, if the TV's remote sends them so (spike step k checks)
const SC_PAUSE: CInt = 72;
const SC_NEXT: CInt = 258;
const SC_PREV: CInt = 259;
const SC_STOP: CInt = 260;
const SC_PLAY: CInt = 261;
const SC_REWIND: CInt = 285;
const SC_FAST_FORWARD: CInt = 286;
type CInt = std::ffi::c_int;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Outcome {
    Stay,
    Exit,
}

/// How the player wants to be left, for `App::player_tick`.
#[derive(Clone, Debug, PartialEq)]
pub enum Leave {
    /// the title ended
    Done,
    /// it cannot play here: the web Lumen is opened with these parameters (`{"play":{"id","ticks"}}`)
    Web(Value),
}

struct Jump {
    delta: i64,
    last: u32,
}

/// Where Up/Down/Left/Right/OK go: the picture (jumps, pause), the bar's buttons, or a menu (and the button it came from).
#[derive(Clone, Copy, Debug, PartialEq)]
enum Zone {
    Picture,
    Buttons(usize),
    Menu(Kind, usize),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Button {
    Pause,
    Subtitles,
    Audio,
    /// the series' episode list (an episode of a series with more than one)
    Episodes,
    /// the episode after this one, now
    Next,
}

type Done = Box<dyn FnOnce(&mut Player, u32) + Send>;
type Job = Box<dyn FnOnce() -> Option<Done> + Send>;

/// The player's calls that wait (the plugin, Jellyfin), one after the other on its own thread, so the reports keep their order. Their
/// answers wait in an inbox until the next tick. Inline in the tests and the shots: a job runs at once.
struct Worker {
    tx: Option<mpsc::Sender<Job>>,
    inbox: Arc<Mutex<Vec<Done>>>,
}

impl Worker {
    fn threaded() -> Worker {
        let (tx, rx) = mpsc::channel::<Job>();
        let inbox: Arc<Mutex<Vec<Done>>> = Arc::default();
        let answers = inbox.clone();
        let spawned = std::thread::Builder::new().name("player".into()).spawn(move || {
            // runs what is left after the player closed (the stop report, the flush), then ends with the channel
            for job in rx {
                if let Some(done) = job() {
                    if let Ok(mut inbox) = answers.lock() {
                        inbox.push(done);
                    }
                    crate::wake();
                }
            }
        });
        match spawned {
            Ok(_) => Worker { tx: Some(tx), inbox },
            Err(why) => {
                note!("player: no worker thread ({}): calls run on the draw thread", why);
                Worker::inline()
            }
        }
    }

    fn inline() -> Worker {
        Worker { tx: None, inbox: Arc::default() }
    }

    fn run(&self, job: Job) {
        let job = match &self.tx {
            Some(tx) => match tx.send(job) {
                Ok(()) => return,
                Err(mpsc::SendError(job)) => job,
            },
            None => job,
        };
        if let Some(done) = job() {
            if let Ok(mut inbox) = self.inbox.lock() {
                inbox.push(done);
            }
        }
    }

    fn take(&self) -> Vec<Done> {
        self.inbox.lock().map(|mut inbox| std::mem::take(&mut *inbox)).unwrap_or_default()
    }
}

pub struct Player {
    session: MediaSession,
    media: Box<dyn Media>,
    title: String,
    probe: bool,
    bar_until: u32,
    bar_pinned: bool,
    jump: Option<Jump>,
    keys: Vec<String>,
    sources: Arc<dyn Sources>,
    worker: Worker,
    window: String,
    request: Option<PlayRequest>,
    opening: bool,
    opened: u32,
    stream: Option<Stream>,
    reports: Reports,
    choices: choices::Local,
    audio: Option<usize>,
    audio_sent: bool,
    sub: Option<usize>,
    cues: Vec<vtt::Cue>,
    sub_asked: u32,
    sub_again_at: Option<u32>,
    offset: f64,
    zone: Zone,
    leave: Option<Leave>,
    /// the stop and the flush were sent for this title
    finished: bool,
    layout: crate::layout::Layout,
    /// the series' episodes and the segments of the title playing (lot P3), once read
    about: Option<episodes::About>,
    about_asked: u32,
    /// the episode list, while it is open
    picker: Option<episodes::Picker>,
    /// the next-episode card was put away (Cancel or Back): this episode plays out and the player closes
    cancelled: bool,
    /// the card's focused button: 0 Play now (Keep watching), 1 Cancel
    card_button: usize,
    /// episodes started one after another by themselves, with no key pressed
    chain: u32,
    /// the episode list's stills and the card's
    images: crate::films::images::Images<crate::gfx::Tex>,
    pictures_coming: bool,
    /// a host shot: the stills are waited for before the frame is kept
    shot: bool,
    /// where a stop watched to the end leaves the title to rate, for the app to ask once the player has closed (lot P4)
    pub finished_to: Arc<Mutex<Option<RatedTitle>>>,
}

fn fake_wanted(uri: &str) -> bool {
    uri.starts_with("fake:") || cfg!(not(feature = "webos"))
}

fn backend(uri: &str) -> Box<dyn Media> {
    if fake_wanted(uri) {
        Box::new(fake::FakeMedia::new())
    } else {
        Box::new(luna::LunaMedia::new())
    }
}

/// "+10s", "-5m", "600000": a relative or absolute time in ms
fn ms_of(word: &str) -> Option<(bool, i64)> {
    let relative = word.starts_with('+') || word.starts_with('-');
    let (number, unit) = match word.trim_start_matches('+').strip_suffix('m') {
        Some(n) => (n.to_string(), 60_000),
        None => match word.trim_start_matches('+').strip_suffix('s') {
            Some(n) => (n.to_string(), 1000),
            None => (word.trim_start_matches('+').to_string(), 1),
        },
    };
    number.parse::<f64>().ok().map(|n| (relative, (n * unit as f64) as i64))
}

/// `play <url> [startMs] [seek|after|option] [hls] [title=Some_name] [{option json}]`
pub struct PlayAsked {
    pub uri: String,
    pub start_ms: u64,
    pub start_by: StartBy,
    pub extra: Value,
    pub title: String,
}

pub fn play_asked(line: &str) -> Result<PlayAsked, String> {
    let (words, json_part) = match line.find('{') {
        Some(at) => (&line[..at], Some(&line[at..])),
        None => (line, None),
    };
    let mut extra = match json_part {
        Some(text) => serde_json::from_str::<Value>(text).map_err(|e| format!("option: {e}"))?,
        None => json!({}),
    };
    let mut words = words.split_whitespace();
    let uri = words.next().ok_or("play <url> [startMs] [seek|after|option] [hls] [title=Name] [{option}]")?.to_string();
    let mut asked = PlayAsked { title: String::new(), uri, start_ms: 0, start_by: StartBy::Seek, extra: Value::Null };
    for word in words {
        if let Some(how) = StartBy::named(word) {
            asked.start_by = how;
        } else if word == "hls" {
            extra["mediaTransportType"] = json!("HLS");
        } else if let Some(title) = word.strip_prefix("title=") {
            asked.title = title.replace('_', " ");
        } else if let Some((_, ms)) = ms_of(word) {
            asked.start_ms = ms.max(0) as u64;
        } else {
            return Err(format!("not understood: {word}"));
        }
    }
    if asked.title.is_empty() {
        asked.title = media::redacted(&asked.uri).split('?').next().unwrap_or("").rsplit('/').find(|p| !p.is_empty()).unwrap_or("").to_string();
    }
    asked.extra = extra;
    Ok(asked)
}

impl Player {
    /// The real player: the plugins and Jellyfin on a worker thread, the choices in the store. The tests get the fakes.
    pub fn new(probe: bool) -> Player {
        if cfg!(test) {
            return Player::with(probe, Arc::new(fake::FakeSources::default()), false);
        }
        let mut player = Player::with(probe, Arc::new(source::Lumen::real()), true);
        player.choices = choices::Local::read();
        player
    }

    /// `threaded`: the calls wait on the player's thread; else they run at once (the tests and the shots)
    fn with(probe: bool, sources: Arc<dyn Sources>, threaded: bool) -> Player {
        Player {
            session: MediaSession::new(APP_ID),
            media: Box::new(fake::FakeMedia::new()),
            title: String::new(),
            probe,
            bar_until: 0,
            bar_pinned: false,
            jump: None,
            keys: Vec::new(),
            sources,
            worker: if threaded { Worker::threaded() } else { Worker::inline() },
            window: String::new(),
            request: None,
            opening: false,
            opened: 0,
            stream: None,
            reports: Reports::new(),
            choices: choices::Local::in_memory(),
            audio: None,
            audio_sent: false,
            sub: None,
            cues: Vec::new(),
            sub_asked: 0,
            sub_again_at: None,
            offset: 0.0,
            zone: Zone::Picture,
            leave: None,
            finished: false,
            layout: crate::layout::Layout::new(),
            about: None,
            about_asked: 0,
            picker: None,
            cancelled: false,
            card_button: 0,
            chain: 0,
            images: crate::films::images::Images::new(),
            pictures_coming: false,
            shot: false,
            finished_to: Arc::default(),
        }
    }

    // ---------- opening a title ----------

    /// Opens a title: the source is asked on the worker, and the title loads when it answers (`opened`).
    pub fn open(&mut self, request: PlayRequest, window: String, now: u32) {
        self.finish(now);
        self.unload(now);
        self.opened = self.opened.wrapping_add(1);
        let gen = self.opened;
        self.title = request.title().to_string();
        self.window = window;
        self.request = Some(request.clone());
        self.stream = None;
        self.opening = true;
        self.leave = None;
        self.zone = Zone::Picture;
        self.clear_subs();
        self.about = None;
        self.about_asked = self.about_asked.wrapping_add(1);
        self.picker = None;
        self.cancelled = false;
        self.card_button = 0;
        note!("player: open {}", request.web_id());
        let sources = self.sources.clone();
        self.worker.run(Box::new(move || {
            let answer = sources.open(&request);
            Some(Box::new(move |p: &mut Player, now| p.opened(gen, answer, now)))
        }));
        self.show_bar(now);
    }

    fn opened(&mut self, gen: u32, answer: Result<(Stream, Option<lumen_plugin_api::SavedChoice>), String>, now: u32) {
        if gen != self.opened || !self.opening {
            return;
        }
        self.opening = false;
        let (stream, saved) = match answer {
            Ok(opened) => opened,
            Err(why) => {
                note!("player: cannot open here: {}", why);
                self.leave = Some(Leave::Web(self.web_params(now)));
                return;
            }
        };
        if let Some(saved) = &saved {
            self.choices.take_plugin(&stream.title_id, &stream.item_id, saved);
        }
        self.offset = self.choices.offset(&stream.item_id);
        let kept_audio = self.choices.audio(&stream.title_id);
        self.audio = kept_audio.and_then(|lang| stream.audio.iter().position(|a| subs::same_lang(a.lang.as_deref(), Some(&lang)))).or_else(|| stream.first_audio());
        let audio_lang = self.audio.and_then(|i| stream.audio[i].lang.clone());
        let kept = self.choices.subtitle(&stream.title_id);
        self.sub = subs::pick(&stream.subs, audio_lang.as_deref(), kept.as_ref()).and_then(|s| stream.subs.iter().position(|x| x.index == s.index));
        let asked = PlayAsked { uri: stream.url.clone(), start_ms: stream.start_ms, start_by: StartBy::Option, extra: Value::Null, title: self.title.clone() };
        note!("player: {} from {} s, audio {:?}, subtitles {:?}", stream.item_id, stream.start_ms / 1000, audio_lang, self.sub.map(|i| stream.subs[i].index));
        self.stream = Some(stream);
        self.finished = false;
        self.reports = Reports::new();
        self.audio_sent = false;
        let window = self.window.clone();
        self.load(&asked, &window, now);
        self.ask_subtitle(true);
        self.ask_about();
    }

    // ---------- the series around an episode (lot P3) ----------

    /// asks for the series' episodes and the segments, read again for each title so what was watched shows
    fn ask_about(&mut self) {
        let Some(stream) = self.stream.clone() else { return };
        let gen = self.about_asked;
        let sources = self.sources.clone();
        self.worker.run(Box::new(move || {
            let answer = sources.about(&stream);
            Some(Box::new(move |p: &mut Player, _now| {
                if gen != p.about_asked {
                    return;
                }
                match answer {
                    Ok(about) => {
                        note!("player: {} episodes, intro {:?}, credits at {:?}", about.episodes.len(), about.segments.intro, about.segments.outro_start);
                        if let Some(e) = about.find(&p.stream.as_ref().map_or(String::new(), |s| s.item_id.clone())) {
                            p.title = about.title_of(e);
                        }
                        p.about = Some(about);
                    }
                    Err(why) => note!("player: no episodes: {}", why),
                }
            }))
        }));
    }

    fn playing_id(&self) -> &str {
        self.stream.as_ref().map_or("", |s| s.item_id.as_str())
    }

    fn next_episode(&self) -> Option<&episodes::Episode> {
        self.about.as_ref()?.after(self.playing_id())
    }

    /// seconds into the title, and its length (none until known)
    fn times_s(&mut self, now: u32) -> (f64, Option<f64>) {
        let length = self.session.duration().or_else(|| self.stream.as_ref().and_then(|s| s.runtime_ms));
        (self.session.position(now) as f64 / 1000.0, length.filter(|l| *l > 0).map(|l| l as f64 / 1000.0))
    }

    /// when the card shows and the next episode starts
    fn countdown(&mut self, now: u32) -> Option<(f64, f64)> {
        let (_, length) = self.times_s(now);
        Some(next::countdown(length?, self.about.as_ref()?.segments.outro_start))
    }

    /// the next-episode card shows: from the credits (or 15 s before the end) while there is a next episode, it was not put away, and the
    /// episode list is not open (what is picked there wins)
    fn card_shown(&mut self, now: u32) -> bool {
        let running = matches!(self.session.state(), State::Playing | State::Paused) && self.jump.is_none();
        running && self.next_episode().is_some() && !self.cancelled && self.picker.is_none() && self.countdown(now).is_some_and(|(card_at, _)| self.times_s(now).0 >= card_at)
    }

    fn still_there(&self) -> bool {
        self.chain >= next::STILL_THERE_AFTER
    }

    /// Skip intro: while the intro plays, with nothing else open
    fn skip_shown(&mut self, now: u32) -> bool {
        let intro = self.about.as_ref().and_then(|a| a.segments.intro);
        matches!(self.session.state(), State::Playing | State::Paused)
            && self.zone == Zone::Picture
            && self.picker.is_none()
            && self.jump.is_none()
            && !self.card_shown(now)
            && next::in_intro(intro, self.times_s(now).0)
    }

    fn skip_intro(&mut self, now: u32) {
        let Some((_, end)) = self.about.as_ref().and_then(|a| a.segments.intro) else { return };
        note!("player: skip intro to {} s", end);
        self.session.seek_to((end * 1000.0) as u64, now);
        self.flush(now);
        self.poke(now);
    }

    /// Plays another episode of the series from where it was left (`from_s` none) or from the start: the one playing is stopped first
    /// (its stop report goes out with its own position), then the new one opens as any title does.
    fn play_episode(&mut self, id: &str, from_s: Option<f64>, now: u32) {
        let (Some(about), Some(stream)) = (&self.about, &self.stream) else { return };
        let Some(e) = about.find(id) else { return };
        let request = PlayRequest::Ask { id: e.id.clone(), from_s, title: about.title_of(e), title_id: Some(stream.title_id.clone()) };
        let window = self.window.clone();
        self.open(request, window, now);
    }

    /// the next episode, from its start
    fn go_next(&mut self, now: u32) {
        if let Some(id) = self.next_episode().map(|e| e.id.clone()) {
            self.play_episode(&id, Some(0.0), now);
        }
    }

    /// The next episode starts by itself (the countdown ran out, or the episode ended): not after the card was put away, nor once
    /// « Still there? » asks. Answers whether it started.
    fn auto_next(&mut self, now: u32) -> bool {
        if self.next_episode().is_none() || self.cancelled || self.still_there() {
            return false;
        }
        self.chain += 1;
        note!("player: the next episode starts by itself ({} in a row)", self.chain);
        self.go_next(now);
        true
    }

    fn card_press(&mut self, now: u32) {
        if self.card_button == 0 {
            self.chain = 0;
            self.go_next(now);
        } else {
            self.cancelled = true;
        }
    }

    fn pick_episode(&mut self, id: &str, now: u32) {
        self.picker = None;
        self.zone = Zone::Picture;
        if id == self.playing_id() {
            return;
        }
        self.chain = 0;
        self.play_episode(id, None, now);
    }

    /// what the web Lumen is given to play the title there: where it is now, else where it was to start
    fn web_params(&mut self, now: u32) -> Value {
        let id = self.stream.as_ref().map(|s| s.web_id.clone()).or_else(|| self.request.as_ref().map(|r| r.web_id().to_string())).unwrap_or_default();
        let ms = if self.session.first_time_ms().is_some() {
            Some(self.session.position(now))
        } else {
            self.stream.as_ref().map(|s| s.start_ms).or_else(|| self.request.as_ref().and_then(PlayRequest::from_ms))
        };
        json!({"play": {"id": id, "ticks": ms.unwrap_or(0) * 10_000}})
    }

    pub fn take_leave(&mut self) -> Option<Leave> {
        self.leave.take()
    }

    // ---------- subtitles ----------

    fn clear_subs(&mut self) {
        self.cues.clear();
        self.sub_again_at = None;
        self.sub_asked = self.sub_asked.wrapping_add(1);
    }

    /// asks for the chosen subtitle; `fresh`: a new track, so the old cues go now
    fn ask_subtitle(&mut self, fresh: bool) {
        if fresh {
            self.clear_subs();
        }
        self.sub_again_at = None;
        let (Some(stream), Some(i)) = (self.stream.clone(), self.sub) else { return };
        let Some(sub) = stream.subs.get(i).cloned() else { return };
        let gen = self.sub_asked;
        let sources = self.sources.clone();
        self.worker.run(Box::new(move || {
            let answer = sources.subtitle(&stream, &sub);
            Some(Box::new(move |p: &mut Player, now| p.subtitle_arrived(gen, answer, now)))
        }));
    }

    fn subtitle_arrived(&mut self, gen: u32, answer: Result<lumen_plugin_api::SubtitleLoad, String>, now: u32) {
        if gen != self.sub_asked {
            return;
        }
        match answer {
            Ok(load) => {
                let cues = vtt::parse(&load.vtt);
                if !cues.is_empty() || load.state == SubtitleState::Ready {
                    self.cues = cues;
                }
                if load.state != SubtitleState::Ready {
                    self.sub_again_at = Some(now.wrapping_add(SUB_AGAIN_MS));
                }
            }
            Err(why) => note!("player: subtitle: {}", why),
        }
    }

    // ---------- the choices ----------

    fn chosen(&self) -> Chosen {
        Chosen { sub: self.sub, audio: self.audio, offset: self.offset }
    }

    fn keep(&self, job: impl FnOnce(&dyn Sources) + Send + 'static) {
        let sources = self.sources.clone();
        self.worker.run(Box::new(move || {
            job(&*sources);
            None
        }));
    }

    fn pick(&mut self, act: Act, now: u32) {
        let Some(stream) = self.stream.clone() else { return };
        let title_id = stream.title_id.clone();
        match act {
            Act::Timing => {}
            Act::SubOff => {
                self.sub = None;
                self.clear_subs();
                self.choices.set_subtitle(&title_id, &subs::Kept::Off);
                self.keep(move |s| s.keep_subtitle(&title_id, None));
            }
            Act::Sub(i) => {
                let Some(sub) = stream.subs.get(i) else { return };
                self.sub = Some(i);
                self.ask_subtitle(true);
                self.choices.set_subtitle(&title_id, &subs::Kept::Track { index: sub.index, lang: sub.lang.clone() });
                let track = SubtitleTrack { index: sub.index, lang: sub.lang.clone() };
                self.keep(move |s| s.keep_subtitle(&title_id, Some(track)));
            }
            Act::Audio(i) => {
                let Some(audio) = stream.audio.get(i) else { return };
                self.audio = Some(i);
                self.audio_sent = false;
                self.send_audio();
                if let Some(lang) = audio.lang.clone() {
                    self.choices.set_audio(&title_id, &lang);
                    let choice = AudioChoice { lang, index: Some(audio.index) };
                    self.keep(move |s| s.keep_audio(&title_id, Some(choice)));
                }
            }
        }
        self.show_bar(now);
    }

    fn step_offset(&mut self, by: f64) {
        let Some(item) = self.stream.as_ref().map(|s| s.item_id.clone()) else { return };
        self.offset = subs::stepped(self.offset, by);
        self.choices.set_offset(&item, self.offset);
        let seconds = self.offset;
        self.keep(move |s| s.keep_offset(&item, seconds));
    }

    /// The chosen audio track, found in the pipeline by its language once the pipeline lists its tracks (spike e). With no languages
    /// there, the track's place in the file as the source says it, else in the source's list.
    fn send_audio(&mut self) {
        if self.audio_sent || self.session.media_id().is_none() {
            return;
        }
        let Some(stream) = &self.stream else { return };
        let Some(i) = self.audio else { return };
        let pipeline = self.session.audio_langs();
        let index = match subs::pipeline_audio(&pipeline, &stream.audio, &stream.audio[i]) {
            Some(index) => index,
            // the source's hint of its place in the file (plugin API v2), else its place in the list
            None if !pipeline.is_empty() || self.session.duration().is_some() => stream.audio[i].ordinal.unwrap_or(i as u32),
            None => return,
        };
        if stream.audio.len() < 2 {
            self.audio_sent = true;
            return;
        }
        note!("player: audio {} is the pipeline's {}", stream.audio[i].index, index);
        self.session.select_track("audio", index);
        self.audio_sent = true;
    }

    // ---------- reports ----------

    fn send_report(&mut self, report: Report, now: u32) {
        let Some(stream) = self.stream.clone() else { return };
        let position_s = self.session.position(now) as f64 / 1000.0;
        let paused = *self.session.state() == State::Paused;
        let sources = self.sources.clone();
        let to_rate = if report == Report::Stop { self.rate_target() } else { None };
        let slot = self.finished_to.clone();
        self.worker.run(Box::new(move || {
            match sources.report(&stream, report, position_s, paused) {
                Err(why) => note!("player: {:?} report: {}", report, why),
                Ok(Some(true)) => {
                    note!("player: watched to the end{}", to_rate.as_ref().map_or(String::new(), |t| format!(": {} to rate", t.title)));
                    if let (Some(t), Ok(mut slot)) = (to_rate, slot.lock()) {
                        *slot = Some(t);
                        crate::wake();
                    }
                }
                Ok(_) => {}
            }
            None
        }));
    }

    /// What « You finished X » rates once this title is watched to the end, as the web asks (app/src/lib/ratings.ts toRate): a film, or
    /// a series once its last episode here is (the web asks when none is left unwatched; an episode with another after it asks nothing).
    /// None when the title has no name to show.
    fn rate_target(&self) -> Option<RatedTitle> {
        let stream = self.stream.as_ref()?;
        let play = stream.by.play();
        let about = self.about.as_ref();
        let series_id = play.series_id.clone().or_else(|| about.and_then(|a| a.series_id.clone()));
        if let Some(id) = series_id {
            if self.next_episode().is_some() {
                return None;
            }
            let title = about.map(|a| a.series.clone()).filter(|s| !s.is_empty()).or_else(|| play.title.clone()).filter(|s| !s.is_empty())?;
            return Some(RatedTitle { id, kind: ItemKind::Series, title, year: None });
        }
        let title = play.title.clone().filter(|s| !s.is_empty()).or_else(|| self.request.as_ref().map(|r| r.title().to_string())).filter(|s| !s.is_empty())?;
        Some(RatedTitle { id: stream.title_id.clone(), kind: ItemKind::Movie, title, year: None })
    }

    /// The seek bar's picture of where the pending jump aims (`trick.rs`), once it has come; its neighbours are asked for first, so the
    /// worker (last asked, first fetched) brings the one shown before them.
    fn trick_tile(&mut self, at_ms: u64) -> Option<crate::gfx::Tex> {
        use crate::films::images::Kind as PictureKind;
        let back = self.jump.as_ref()?.delta < 0;
        let t = self.stream.as_ref()?.by.play().trickplay.clone()?;
        let i = trick::index_at(&t, at_ms)?;
        for j in trick::neighbours(&t, i, back) {
            self.images.get(&trick::url_of(&t, j), PictureKind::Tile, trick::TILE_W, trick::TILE_H, 1.0);
        }
        self.images.get(&trick::url_of(&t, i), PictureKind::Tile, trick::TILE_W, trick::TILE_H, 1.0)
    }

    fn poke(&mut self, now: u32) {
        if let Some(report) = self.reports.poke(now) {
            self.send_report(report, now);
        }
    }

    /// The title is left (any way out): one stop report for a play that started, and the choices sent. Before `unload`.
    pub fn finish(&mut self, now: u32) {
        if self.stream.is_none() || self.finished {
            return;
        }
        self.finished = true;
        if let Some(report) = self.reports.stop() {
            self.send_report(report, now);
        }
        self.keep(|s| s.flush());
    }

    fn flush(&mut self, now: u32) {
        for (gen, command) in self.session.take_commands() {
            self.media.send(gen, &command, now);
        }
    }

    /// Loads an address as it is (the probe's `play`, and `opened`).
    pub fn load(&mut self, asked: &PlayAsked, window_id: &str, now: u32) {
        let fake = fake_wanted(&asked.uri);
        if fake != (self.media.name() == "fake") {
            self.session.unload();
            self.flush(now);
            self.media = backend(&asked.uri);
        }
        note!("player: load {} from {} ms ({:?}) on {}", media::redacted(&asked.uri), asked.start_ms, asked.start_by, self.media.name());
        self.title = asked.title.clone();
        self.jump = None;
        self.session.load(&asked.uri, window_id, asked.start_ms, asked.start_by, &asked.extra, now);
        self.flush(now);
        self.show_bar(now);
    }

    pub fn unload(&mut self, now: u32) -> Option<String> {
        let id = self.session.unload();
        self.flush(now);
        id
    }

    /// answers whether anything changed
    pub fn tick(&mut self, now: u32) -> bool {
        let answers = self.worker.take();
        let mut changed = !answers.is_empty();
        for done in answers {
            done(self, now);
        }
        let heard = self.media.heard(now);
        changed |= !heard.is_empty();
        for (gen, event) in heard {
            self.session.heard(gen, event, now);
        }
        self.session.tick(now);
        if let Some(jump) = self.jump.as_ref().filter(|j| now.wrapping_sub(j.last) >= JUMP_SETTLE_MS) {
            let delta = jump.delta;
            self.jump = None;
            self.session.seek_by(delta, now);
            self.show_bar(now);
            self.poke(now);
        }
        if self.sub_again_at.is_some_and(|at| now.wrapping_sub(at) as i32 >= 0) {
            self.ask_subtitle(false);
        }
        if self.stream.is_some() {
            self.send_audio();
            let running = self.session.first_time_ms().is_some() && matches!(self.session.state(), State::Playing | State::Paused);
            if let Some(report) = self.reports.tick(now, running) {
                self.send_report(report, now);
            }
            if self.leave.is_none() && !self.probe {
                if self.card_shown(now) && self.countdown(now).is_some_and(|(_, next_at)| self.times_s(now).0 >= next_at) && self.auto_next(now) {
                    self.flush(now);
                    return true;
                }
                let ended = *self.session.state() == State::Ended;
                if ended && self.auto_next(now) {
                    self.flush(now);
                    return true;
                }
                match self.session.state() {
                    State::Ended => self.leave = Some(Leave::Done),
                    State::Failed(why) => {
                        note!("player: failed here ({}): the web Lumen plays it", why);
                        self.leave = Some(Leave::Web(self.web_params(now)));
                    }
                    _ => {}
                }
            }
        }
        self.flush(now);
        changed
    }

    fn show_bar(&mut self, now: u32) {
        self.bar_until = now.wrapping_add(BAR_MS);
    }

    fn bar_alpha(&self, now: u32) -> f32 {
        if self.picker.is_some() {
            return 0.0;
        }
        let held = self.bar_pinned || self.jump.is_some() || self.zone != Zone::Picture || !matches!(self.session.state(), State::Playing);
        if held {
            return 1.0;
        }
        let past = now.wrapping_sub(self.bar_until) as i32;
        if past <= 0 {
            1.0
        } else {
            (1.0 - past as f32 / BAR_FADE_MS as f32).max(0.0)
        }
    }

    pub fn state(&self) -> &State {
        self.session.state()
    }

    fn jump_by(&mut self, delta: i64, now: u32) {
        let jump = self.jump.get_or_insert(Jump { delta: 0, last: now });
        jump.delta += delta;
        jump.last = now;
        self.show_bar(now);
    }

    /// the bar's buttons: Pause, then Subtitles and Audio once a title is open (Audio with two tracks or more)
    fn buttons(&self) -> Vec<Button> {
        let mut buttons = vec![Button::Pause];
        if let Some(stream) = &self.stream {
            buttons.push(Button::Subtitles);
            if stream.audio.len() > 1 {
                buttons.push(Button::Audio);
            }
            if self.about.as_ref().is_some_and(|a| a.has_list() && a.find(&stream.item_id).is_some()) {
                buttons.push(Button::Episodes);
            }
            if self.next_episode().is_some() {
                buttons.push(Button::Next);
            }
        }
        buttons
    }

    fn toggle(&mut self, now: u32) {
        self.session.toggle(now);
        self.flush(now);
        self.poke(now);
    }

    pub fn key(&mut self, key: Key, now: u32) -> Outcome {
        self.show_bar(now);
        if let (Some(mut picker), Some(about)) = (self.picker, self.about.as_ref()) {
            self.chain = 0;
            match picker.key(about, key) {
                episodes::Did::Nothing => self.picker = Some(picker),
                episodes::Did::Close => self.picker = None,
                episodes::Did::Play(id) => self.pick_episode(&id, now),
            }
            return Outcome::Stay;
        }
        if self.card_shown(now) && !matches!(self.zone, Zone::Menu(..)) {
            // keys on the card do not count as « still there »: only its own Keep watching / Play now does
            match key {
                Key::Back => self.cancelled = true,
                Key::Left => self.card_button = 0,
                Key::Right => self.card_button = 1,
                Key::Ok => self.card_press(now),
                _ => {}
            }
            return Outcome::Stay;
        }
        self.chain = 0;
        match self.zone {
            Zone::Menu(kind, mut at) => {
                let Some(stream) = &self.stream else {
                    self.zone = Zone::Picture;
                    return Outcome::Stay;
                };
                let rows = subs_menu::rows(kind, stream, &self.chosen());
                let did = subs_menu::key(&rows, &mut at, key);
                let from = self.buttons().iter().position(|b| *b == if kind == Kind::Audio { Button::Audio } else { Button::Subtitles }).unwrap_or(0);
                self.zone = Zone::Menu(kind, at);
                match did {
                    Did::Nothing => {}
                    Did::Step(by) => self.step_offset(by),
                    Did::Pick(act) => {
                        self.pick(act, now);
                        self.zone = Zone::Buttons(from);
                    }
                    Did::Close => self.zone = Zone::Buttons(from),
                }
            }
            Zone::Buttons(at) => {
                let buttons = self.buttons();
                let at = at.min(buttons.len() - 1);
                match key {
                    Key::Back | Key::Up => self.zone = Zone::Picture,
                    Key::Left => self.zone = Zone::Buttons(at.saturating_sub(1)),
                    Key::Right => self.zone = Zone::Buttons((at + 1).min(buttons.len() - 1)),
                    Key::Ok => match buttons[at] {
                        Button::Pause => self.toggle(now),
                        Button::Episodes => {
                            if let Some(about) = &self.about {
                                self.picker = Some(episodes::Picker::open(about, self.playing_id()));
                            }
                        }
                        Button::Next => self.go_next(now),
                        Button::Subtitles | Button::Audio => {
                            let kind = if buttons[at] == Button::Audio { Kind::Audio } else { Kind::Subtitles };
                            if let Some(stream) = &self.stream {
                                let rows = subs_menu::rows(kind, stream, &self.chosen());
                                self.zone = Zone::Menu(kind, subs_menu::opening_row(&rows));
                            }
                        }
                    },
                    Key::Down | Key::Digit(_) => {}
                }
            }
            Zone::Picture => match key {
                Key::Back => return Outcome::Exit,
                Key::Ok if self.skip_shown(now) => self.skip_intro(now),
                Key::Ok => self.toggle(now),
                Key::Left => self.jump_by(-JUMP_MS, now),
                Key::Right => self.jump_by(JUMP_MS, now),
                Key::Down if self.stream.is_some() => self.zone = Zone::Buttons(0),
                Key::Up | Key::Down | Key::Digit(_) => {}
            },
        }
        Outcome::Stay
    }

    /// A key SDL gave no Lumen key for. Every one is noted (spike step k); the media keys act if their scancodes are SDL's own.
    pub fn media_key(&mut self, sym: i32, scancode: CInt, now: u32) -> Option<Outcome> {
        let acts = match scancode {
            SC_PLAY => Some("play"),
            SC_PAUSE => Some("pause"),
            SC_STOP => Some("stop"),
            SC_FAST_FORWARD => Some("fast forward"),
            SC_REWIND => Some("rewind"),
            SC_NEXT | SC_PREV => Some("ignored"),
            _ => None,
        };
        let heard = format!("sym {sym} scancode {scancode}: {}", acts.unwrap_or("not a known key"));
        note!("player: key {}", heard);
        self.keys.push(heard);
        if self.keys.len() > KEYS_KEPT {
            self.keys.remove(0);
        }
        let acts = acts?;
        self.chain = 0;
        match acts {
            "play" => {
                self.session.play(now);
                self.poke(now);
            }
            "pause" => {
                self.session.pause(now);
                self.poke(now);
            }
            "stop" => return Some(Outcome::Exit),
            "fast forward" => self.jump_by(FAST_JUMP_MS, now),
            "rewind" => self.jump_by(-FAST_JUMP_MS, now),
            _ => {}
        }
        self.flush(now);
        self.show_bar(now);
        Some(Outcome::Stay)
    }

    fn shown_position(&mut self, now: u32) -> u64 {
        let at = self.session.position(now);
        match &self.jump {
            Some(jump) => {
                let at = (self.session.target(now) as i64 + jump.delta).max(0) as u64;
                self.session.duration().map_or(at, |d| at.min(d))
            }
            None => at,
        }
    }

    pub fn moving(&self, now: u32) -> bool {
        let fading = !self.bar_pinned && (now.wrapping_sub(self.bar_until) as i32) > 0 && self.bar_alpha(now) > 0.0;
        fading || self.pictures_coming || self.opening || matches!(self.session.state(), State::Loading | State::Loaded) || self.session.buffering()
    }

    pub fn wait_ms(&self, now: u32) -> Option<u32> {
        let mut waits = vec![self.media.wait_ms(now), self.session.wait_ms(now), self.reports.wait_ms(now)];
        if let Some(at) = self.sub_again_at {
            waits.push(Some((at.wrapping_sub(now) as i32).max(1) as u32));
        }
        if !self.cues.is_empty() && matches!(self.session.state(), State::Playing) {
            // a cue comes or goes: look again soon
            waits.push(Some(100));
        }
        if let Some(jump) = &self.jump {
            waits.push(Some(JUMP_SETTLE_MS.saturating_sub(now.wrapping_sub(jump.last)).max(1)));
        }
        if self.bar_alpha(now) > 0.0 && matches!(self.session.state(), State::Playing) {
            // the time on the bar changes each second, and the bar fades once its time is up
            let until_hide = (self.bar_until.wrapping_sub(now) as i32).max(1) as u32;
            waits.push(Some(until_hide.min(250)));
        }
        waits.into_iter().flatten().min()
    }

    fn probe_line(&mut self, now: u32) -> String {
        let secs = |ms: Option<u32>| ms.map_or("—".to_string(), |ms| format!("{:.1} s", ms as f32 / 1000.0).replace('.', ","));
        let info = self.session.info(now);
        let last_seek = info["seek_ms"].as_array().and_then(|l| l.last()).and_then(Value::as_u64).map(|ms| format!(" · dernier saut {ms} ms")).unwrap_or_default();
        let failed = match self.session.state() {
            State::Failed(why) => format!(" · {why}"),
            _ => String::new(),
        };
        format!(
            "Sonde lecteur · {} · {} · {} · premier temps {}{}{}",
            self.session.state().name(),
            self.media.name(),
            self.session.media_id().unwrap_or("pas de pipeline"),
            secs(self.session.first_time_ms()),
            last_seek,
            failed
        )
    }

    pub fn draw(&mut self, d: &mut crate::draw::Draw, now: u32, unix_now: u64) {
        let position = self.shown_position(now);
        let duration = self.session.duration();
        let state = self.session.state().clone();
        let ends = match (&state, duration) {
            (State::Playing | State::Paused, Some(length)) => Some(bar::ends_text(&clock::local(unix_now + length.saturating_sub(position) / 1000), crate::i18n::french())),
            _ => None,
        };
        let focused = match self.zone {
            Zone::Picture => None,
            Zone::Buttons(at) => Some(at),
            Zone::Menu(kind, _) => self.buttons().iter().position(|b| *b == if kind == Kind::Audio { Button::Audio } else { Button::Subtitles }),
        };
        let stream = self.stream.as_ref();
        let buttons: Vec<String> = self
            .buttons()
            .iter()
            .map(|b| match b {
                Button::Pause if state == State::Paused => t("Play").to_string(),
                Button::Pause => t("Pause").to_string(),
                Button::Subtitles => format!("{} · {}", t("Subtitles"), subs::sub_short(stream.and_then(|s| self.sub.and_then(|i| s.subs.get(i))))),
                Button::Audio => format!("{} · {}", t("Audio"), subs::audio_short(stream.and_then(|s| self.audio.and_then(|i| s.audio.get(i))))),
                Button::Episodes => t("Episodes").to_string(),
                Button::Next => format!("{} ›", t("Next episode")),
            })
            .collect();
        let probe = self.probe.then(|| self.probe_line(now));
        let failed = match &state {
            State::Failed(why) => Some(why.as_str()),
            _ => None,
        };
        let tile = self.trick_tile(position);
        let view = bar::View {
            title: &self.title,
            position_ms: position,
            duration_ms: duration,
            ends,
            bar: self.bar_alpha(now),
            paused: state == State::Paused,
            loading: self.opening || matches!(state, State::Loading | State::Loaded) || self.session.buffering(),
            failed,
            jump: self.jump.as_ref().map(|j| bar::jump_text(j.delta)),
            probe,
            fake_picture: self.media.name() == "fake",
            buttons: &buttons,
            focused,
            tile,
        };
        let shown = view.bar;
        bar::draw(d, &view, now);
        if let Some(text) = subs::cue_text(&self.cues, position, self.offset) {
            let shown = shown.clamp(0.0, 1.0);
            let baseline = subs::SUB_LOW_BASE + (bar::ABOVE_BAR - subs::SUB_LOW_BASE) * shown;
            let text = text.to_string();
            subs::draw(d, &mut self.layout, &text, baseline, 1.0);
        }
        if let (Zone::Menu(kind, at), Some(stream)) = (self.zone, &self.stream) {
            let rows = subs_menu::rows(kind, stream, &self.chosen());
            subs_menu::draw(d, kind, &rows, at);
        }
        self.draw_episodes(d, now);
    }

    /// the episode list, the next-episode card or Skip intro, over the rest
    fn draw_episodes(&mut self, d: &mut crate::draw::Draw, now: u32) {
        use crate::films::images::Kind as PictureKind;
        let card = self.card_shown(now);
        let skip = self.skip_shown(now);
        let playing = self.playing_id().to_string();
        let next_at = self.countdown(now).map_or(0.0, |(_, n)| n);
        let seconds = next::seconds_left(next_at, self.times_s(now).0);
        let still_there = self.still_there();
        let Some(about) = &self.about else { return };
        let images = &mut self.images;
        if let Some(picker) = &self.picker {
            let mut still = |url: &str| images.get(url, PictureKind::Still, episodes::CARD_W, episodes::STILL_H, 1.06);
            episodes::draw(d, &mut self.layout, about, picker, &playing, &mut still);
        } else if card {
            let Some(next_ep) = about.after(&playing) else { return };
            let still = next_ep.still.as_deref().and_then(|url| images.get(url, PictureKind::Still, next::CARD_STILL_W, next::STILL_H, 1.0));
            let title = next_ep.label.clone();
            let view = next::Card { still_there, seconds, title: &title, still, focused: self.card_button };
            next::draw_card(d, &view);
        } else if skip {
            next::draw_skip(d);
        }
    }

    #[cfg_attr(not(feature = "dev"), allow(dead_code))]
    pub fn info(&mut self, now: u32) -> Value {
        let mut info = self.session.info(now);
        info["media"] = json!(self.media.name());
        info["title"] = json!(self.title);
        info["keys"] = json!(self.keys);
        if let Some(stream) = &self.stream {
            info["item"] = json!(stream.item_id);
            info["by"] = json!(if matches!(stream.by, source::By::Plugin(_)) { "plugin" } else { "jellyfin" });
            info["audio"] = json!(self.audio.and_then(|i| stream.audio.get(i)).map(|a| a.index));
            info["pipeline_audio"] = json!(self.session.audio_langs());
            info["subtitle"] = json!(self.sub.and_then(|i| stream.subs.get(i)).map(|s| s.index));
            info["cues"] = json!(self.cues.len());
            info["offset"] = json!(self.offset);
        }
        if let Some(about) = &self.about {
            info["episodes"] = json!(about.episodes.len());
            info["next"] = json!(self.next_episode().map(|e| e.id.clone()));
            info["intro"] = json!(about.segments.intro);
            info["credits"] = json!(about.segments.outro_start);
            info["chain"] = json!(self.chain);
            info["card"] = json!(self.card_shown(now));
            info["picker"] = json!(self.picker.is_some());
        }
        info["opening"] = json!(self.opening);
        info
    }
}

impl App {
    #[cfg(feature = "webos")]
    fn full_screen_video_window(&mut self) -> String {
        let id = unsafe { lumen_export_video_window(self.window) };
        if id.is_null() {
            return String::new();
        }
        let id = unsafe { std::ffi::CStr::from_ptr(id) }.to_string_lossy().into_owned();
        let (w, h) = (self.draw.gfx.screen_w, self.draw.gfx.screen_h);
        if !id.is_empty() && unsafe { lumen_place_video(w, w * 9 / 16, 0, 0, w, h) } == 1 {
            note!("player: video placed full screen, {}x{}", w, h);
        }
        self.placed_video = None;
        id
    }

    #[cfg(not(feature = "webos"))]
    fn full_screen_video_window(&mut self) -> String {
        String::new()
    }

    fn ensure_player(&mut self, probe: bool) {
        if self.player.is_none() {
            self.close_preview_now();
            let mut player = Player::new(probe);
            player.finished_to = self.after_play.slot.clone();
            self.player = Some(player);
            self.draw.see_through = true;
            self.placed_video = None;
            note!("player: open{}", if probe { " (probe)" } else { "" });
        }
        self.redraw = true;
    }

    pub fn open_player_probe(&mut self) {
        self.ensure_player(true);
    }

    /// Opens a title in the player, full screen: the plugin's player first, else Jellyfin. When it cannot play here (no source plays it,
    /// the window cannot carry video, the pipeline fails), the web Lumen plays it instead. Opened by films/route.rs (lot I1): the Resume
    /// row, native Films' Play, the `{"play"}` launch, when Play in says Lumen Native.
    pub fn open_player(&mut self, request: PlayRequest) {
        self.ensure_player(false);
        let window = self.full_screen_video_window();
        if cfg!(feature = "webos") && window.is_empty() {
            note!("player: the window could not be exported for video");
            self.close_player();
            let ms = request.from_ms().unwrap_or(0);
            return self.play_on_web(json!({"play": {"id": request.web_id(), "ticks": ms * 10_000}}));
        }
        let now = ticks();
        if let Some(player) = self.player.as_mut() {
            player.probe = false;
            player.open(request, window, now);
        }
    }

    /// the web Lumen plays the title (`{"play":{id,ticks}}`, app/src/lib/launchParams.ts)
    fn play_on_web(&mut self, params: Value) {
        note!("player: the web Lumen plays {}", params["play"]["id"]);
        crate::bus::call(crate::LAUNCH, json!({"id": crate::films::WEB_LUMEN, "params": params}), 6000, move |reply| {
            if let Err(why) = reply {
                note!("player: the web Lumen: {}", why);
                crate::toast(t("Lumen did not open").to_string(), true);
            }
        });
    }

    pub fn player_load(&mut self, asked: &PlayAsked) -> Result<Value, String> {
        self.ensure_player(cfg!(feature = "dev"));
        let window = if fake_wanted(&asked.uri) { String::new() } else { self.full_screen_video_window() };
        if !fake_wanted(&asked.uri) && window.is_empty() {
            return Err("the window could not be exported for video".into());
        }
        let now = ticks();
        let Some(player) = self.player.as_mut() else { return Err("no player".into()) };
        player.finish(now);
        player.stream = None;
        player.opening = false;
        player.clear_subs();
        player.load(asked, &window, now);
        Ok(json!({"gen": player.session.gen(), "media": player.media.name(), "window": window, "start_ms": asked.start_ms, "start_by": format!("{:?}", asked.start_by)}))
    }

    /// Closes the player and unloads its title. Answers the pipeline let go, if there was one.
    pub fn close_player(&mut self) -> Option<String> {
        let mut player = self.player.take()?;
        let now = ticks();
        player.images.let_go_all(&mut self.draw.gfx);
        player.finish(now);
        let id = player.unload(now);
        note!("player: closed{}", id.as_ref().map_or(String::new(), |id| format!(", {id} unloaded")));
        self.draw.see_through = false;
        self.placed_video = None;
        self.redraw = true;
        id
    }

    /// at quit: the unload must reach the bus thread before the process goes
    pub fn close_player_now(&mut self) {
        if self.close_player().is_some() {
            std::thread::sleep(std::time::Duration::from_millis(UNLOAD_SEND_MS));
        }
    }

    pub fn player_key(&mut self, key: Key) {
        let Some(player) = self.player.as_mut() else { return };
        self.redraw = true;
        if player.key(key, ticks()) == Outcome::Exit {
            self.close_player();
            self.films_back();
        }
    }

    /// a key with no Lumen key: the player's if it is open
    pub fn player_media_key(&mut self, sym: i32, scancode: std::ffi::c_int) -> bool {
        let Some(player) = self.player.as_mut() else { return false };
        self.redraw = true;
        if player.media_key(sym, scancode, ticks()) == Some(Outcome::Exit) {
            self.close_player();
            self.films_back();
        }
        true
    }

    pub fn player_tick(&mut self, now: u32) {
        let Some(player) = self.player.as_mut() else { return self.after_play_tick() };
        if player.tick(now) {
            self.redraw = true;
        }
        let leave = player.take_leave();
        self.touched_at = now;
        match leave {
            Some(Leave::Done) => {
                self.close_player();
                self.films_back();
            }
            Some(Leave::Web(params)) => {
                self.close_player();
                self.play_on_web(params);
            }
            None => {}
        }
    }

    pub fn player_wait_ms(&self, now: u32) -> Option<u32> {
        self.player.as_ref()?.wait_ms(now)
    }

    pub fn player_moving(&self, now: u32) -> Option<bool> {
        Some(self.player.as_ref()?.moving(now) || self.home.toast_showing(now))
    }

    pub fn draw_player(&mut self, now: u32) {
        let unix_now = if self.home.unix_now > 0 { self.home.unix_now } else { clock::unix_now() };
        let began = std::time::Instant::now();
        loop {
            self.draw.pictures.next_frame();
            self.draw.gfx.into_screen();
            unsafe {
                glClearColor(0.0, 0.0, 0.0, 0.0);
                glClear(GL_COLOR_BUFFER_BIT);
                glEnable(GL_BLEND);
                glBlendFuncSeparate(GL_ONE, GL_ONE_MINUS_SRC_ALPHA, GL_ONE, GL_ONE_MINUS_SRC_ALPHA);
            }
            if let Some(player) = self.player.as_mut() {
                player.draw(&mut self.draw, now, unix_now);
            }
            self.home.toast_over(&mut self.draw, now);
            // the stills the worker has ready go to the GPU after the frame
            let Some(player) = self.player.as_mut() else { return };
            let was_coming = player.pictures_coming;
            let held = player.images.count();
            player.pictures_coming = player.images.frame_done(&mut self.draw.gfx);
            // a host shot waits for the stills, then draws once more with them (also one that came within this frame)
            let came = player.images.count() != held;
            if !(player.shot && (player.pictures_coming || was_coming || came)) || began.elapsed() > std::time::Duration::from_secs(3) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(30));
        }
    }

    /// `host-shot.sh <out.png> player [probe] [down right ok…]`: a fake title 37 minutes in with its English subtitles on, the bar up
    /// (the probe: the address alone, no subtitles); `player right right right` shows the seek bar's picture over the pill
    /// (fixtures/trickplay/2.jpg stands for the server's tile)
    pub fn open_player_for_shot(&mut self, probe: bool) {
        self.ensure_player(probe);
        self.player = Some(Player::with(probe, Arc::new(fake::FakeSources::default()), false));
        let Some(player) = self.player.as_mut() else { return };
        player.shot = !probe;
        let title = "Dune : Deuxième partie";
        if probe {
            let asked = PlayAsked { uri: "fake:118".into(), start_ms: 2_232_000, start_by: StartBy::Seek, extra: Value::Null, title: title.into() };
            player.load(&asked, "", 0);
        } else {
            player.open(PlayRequest::Ask { id: "0123456789abcdef0123456789abcdef".into(), from_s: Some(2232.0), title: title.into(), title_id: None }, String::new(), 0);
        }
        for now in (0..=1500).step_by(20) {
            player.tick(now);
        }
        player.bar_pinned = true;
    }

    /// `host-shot.sh <out.png> player-rate`: the fake film's last seconds watched to the end; the player closes and « You finished » asks
    /// over what is under it (the home)
    pub fn open_rate_for_shot(&mut self) {
        self.ensure_player(false);
        let mut player = Player::with(false, Arc::new(fake::FakeSources { finished: true, ..Default::default() }), false);
        player.finished_to = self.after_play.slot.clone();
        player.open(PlayRequest::Ask { id: "0123456789abcdef0123456789abcdef".into(), from_s: Some(118.0 * 60.0 - 3.0), title: "Dune : Deuxième partie".into(), title_id: None }, String::new(), 0);
        self.player = Some(player);
        for now in (0..=8000).step_by(20) {
            self.player_tick(now);
        }
    }

    /// `host-shot.sh <out.png> player-episode|player-intro|player-next|player-still [keys…]`: an episode of the fake series (FakeSources,
    /// « Severance » S1 E3) 20 minutes in, in its intro, at its credits with the next-episode card, or there after three episodes in a row
    /// (« Still there? »)
    pub fn open_episode_for_shot(&mut self, scene: &str) {
        self.ensure_player(false);
        self.player = Some(Player::with(false, Arc::new(fake::FakeSources::default()), false));
        let Some(player) = self.player.as_mut() else { return };
        player.shot = true;
        let credits = fake::EPISODE_MINUTES as f64 * 60.0 - 90.0;
        let from_s = match scene {
            "player-intro" => 70.0,
            "player-next" | "player-still" => credits + 3.0,
            _ => 1200.0,
        };
        if scene == "player-still" {
            player.chain = next::STILL_THERE_AFTER;
        }
        player.open(PlayRequest::Ask { id: "ep13".into(), from_s: Some(from_s), title: "Severance".into(), title_id: Some("severance".into()) }, String::new(), 0);
        for now in (0..=1500).step_by(20) {
            player.tick(now);
        }
        player.bar_pinned = scene == "player-episode";
    }

    #[cfg(feature = "dev")]
    /// the control channel's player verbs (dev builds): play, seek, audio, text, pause, resume, state, unload, media
    pub fn player_control(&mut self, verb: &str, line: &str, answer: Answer) {
        let rest = line.split_once(' ').map_or("", |(_, rest)| rest).trim();
        let now = ticks();
        self.redraw = true;
        match verb {
            "play" => said(&answer, match play_asked(rest).and_then(|asked| self.player_load(&asked)) {
                Ok(v) => v,
                Err(why) => json!({"error": why}),
            }),
            "unload" => said(&answer, json!({"unloaded": self.close_player()})),
            // `open <jellyfin id> [fromS]`: as the Films screens will (lot I1)
            "open" => {
                let mut words = rest.split_whitespace();
                let Some(id) = words.next().filter(|id| id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric())) else {
                    return said(&answer, json!({"error": "open <id> [fromS]"}));
                };
                let from_s = words.next().and_then(|s| s.parse::<f64>().ok());
                self.open_player(PlayRequest::Ask { id: id.to_string(), from_s, title: id.to_string(), title_id: None });
                said(&answer, json!({"opening": id}));
            }
            "media" => self.media_call(rest, answer),
            _ => {
                let Some(player) = self.player.as_mut() else { return said(&answer, json!({"error": "the player is not open: play <url> first"})) };
                let done = match verb {
                    "seek" => match ms_of(rest) {
                        Some((true, delta)) => Ok(player.session.seek_by(delta, now)),
                        Some((false, at)) => Ok(player.session.seek_to(at.max(0) as u64, now)),
                        None => Err("seek <ms> | +<ms> | -<ms> (or 10s, 5m)"),
                    },
                    "audio" | "text" => match rest.parse::<u32>() {
                        Ok(index) => Ok(player.session.select_track(if verb == "audio" { "audio" } else { "text" }, index)),
                        Err(_) => Err("audio <index> | text <index>"),
                    },
                    "pause" => Ok(player.session.pause(now)),
                    "resume" => Ok(player.session.play(now)),
                    _ => Ok(()),
                };
                player.flush(now);
                player.show_bar(now);
                let mut info = player.info(now);
                info["rss_kb"] = json!(crate::util::status_kb("VmRSS"));
                info["picture_kb"] = json!(self.draw.pictures.bytes() / 1024);
                if let Err(why) = done {
                    info["error"] = json!(why);
                }
                said(&answer, info);
            }
        }
    }

    #[cfg(feature = "dev")]
    /// `media <method> [json]`: any call of `com.webos.media` on the media handle, with the current `mediaId` filled in
    fn media_call(&mut self, rest: &str, answer: Answer) {
        let (method, payload) = rest.split_once(' ').unwrap_or((rest, "{}"));
        let mut payload = match serde_json::from_str::<Value>(payload) {
            Ok(v) => v,
            Err(e) => return said(&answer, json!({"error": e.to_string()})),
        };
        if let (Some(fields), Some(id)) = (payload.as_object_mut(), self.player.as_ref().and_then(|p| p.session.media_id())) {
            fields.entry("mediaId").or_insert(json!(id));
        }
        if method.is_empty() || !method.chars().all(|c| c.is_ascii_alphanumeric() || c == '/') {
            return said(&answer, json!({"error": "media <method> [json]"}));
        }
        let began = std::time::Instant::now();
        crate::bus::call_on(crate::bus::Handle::Media, &format!("{}/{method}", luna::SERVICE), payload, 8000, move |reply| {
            let ms = began.elapsed().as_millis() as u64;
            said(&answer, match reply {
                Ok(reply) => json!({"ms": ms, "reply": reply}),
                Err(why) => json!({"ms": ms, "error": why}),
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_play_verb_reads_a_start_a_way_to_start_hls_a_title_and_options() {
        let asked = play_asked(r#"http://h/Videos/1/stream?static=true&api_key=k 10m after hls title=Le_Film {"bufferCtrl":true}"#).unwrap();
        assert_eq!(asked.start_ms, 600_000);
        assert_eq!(asked.start_by, StartBy::After);
        assert_eq!(asked.extra, json!({"mediaTransportType": "HLS", "bufferCtrl": true}));
        assert_eq!(asked.title, "Le Film");
        let plain = play_asked("http://h/Videos/abc/stream?static=true&api_key=k 2232000").unwrap();
        assert_eq!((plain.start_ms, plain.start_by, plain.title.as_str()), (2_232_000, StartBy::Seek, "stream"));
        assert!(play_asked("").is_err());
        assert!(play_asked("u wobble").is_err());
    }

    #[test]
    fn times_for_seek_read_in_ms_seconds_or_minutes_and_a_sign_makes_them_relative() {
        assert_eq!(ms_of("600000"), Some((false, 600_000)));
        assert_eq!(ms_of("+10s"), Some((true, 10_000)));
        assert_eq!(ms_of("-5m"), Some((true, -300_000)));
        assert_eq!(ms_of("x"), None);
    }

    #[test]
    fn left_and_right_add_up_into_one_seek_once_the_presses_stop() {
        let mut p = Player::new(false);
        let asked = PlayAsked { uri: "fake:60".into(), start_ms: 600_000, start_by: StartBy::Seek, extra: Value::Null, title: "t".into() };
        p.load(&asked, "", 0);
        for now in (0..=1500).step_by(20) {
            p.tick(now);
        }
        p.key(Key::Right, 2000);
        p.key(Key::Right, 2200);
        p.key(Key::Right, 2400);
        p.tick(2400 + JUMP_SETTLE_MS - 1);
        assert!(p.jump.is_some());
        let shown = p.shown_position(2400 + JUMP_SETTLE_MS - 1);
        assert!((632_000..634_000).contains(&shown), "{shown}");
        p.tick(2400 + JUMP_SETTLE_MS);
        assert!(p.jump.is_none());
        assert_eq!(p.session.target(3100), p.session.info(3100)["seeking_to"].as_u64().unwrap());
        for now in (3120..=4000).step_by(20) {
            p.tick(now);
        }
        let at = p.session.position(4000);
        assert!((631_000..634_000).contains(&at), "{at}");
    }

    #[test]
    fn back_leaves_and_the_title_is_unloaded() {
        let mut p = Player::new(false);
        let asked = PlayAsked { uri: "fake:60".into(), start_ms: 0, start_by: StartBy::Seek, extra: Value::Null, title: "t".into() };
        p.load(&asked, "", 0);
        for now in (0..=1000).step_by(20) {
            p.tick(now);
        }
        assert_eq!(p.key(Key::Back, 1100), Outcome::Exit);
        assert_eq!(p.unload(1100), Some("_Fake_1".into()));
        assert_eq!(*p.state(), State::Idle);
    }

    #[test]
    fn media_keys_pause_play_jump_and_stop_and_every_key_is_noted() {
        let mut p = Player::new(false);
        let asked = PlayAsked { uri: "fake:60".into(), start_ms: 0, start_by: StartBy::Seek, extra: Value::Null, title: "t".into() };
        p.load(&asked, "", 0);
        for now in (0..=1000).step_by(20) {
            p.tick(now);
        }
        assert_eq!(p.media_key(0x4000_0048, SC_PAUSE, 1100), Some(Outcome::Stay));
        assert_eq!(*p.state(), State::Paused);
        p.media_key(0, SC_PLAY, 1200);
        assert_eq!(*p.state(), State::Playing);
        assert_eq!(p.media_key(0, SC_STOP, 1300), Some(Outcome::Exit));
        assert_eq!(p.media_key(1234, 999, 1300), None);
        assert_eq!(p.keys.len(), 4);
    }

    fn run(p: &mut Player, from: u32, to: u32) {
        let mut now = from;
        while now <= to {
            p.tick(now);
            now += 20;
        }
    }

    fn opened(from_s: Option<f64>) -> (Player, Arc<fake::FakeSources>) {
        let sources = Arc::new(fake::FakeSources::default());
        let mut p = Player::with(false, sources.clone(), false);
        p.open(PlayRequest::Ask { id: "0123456789abcdef0123456789abcdef".into(), from_s, title: "Film".into(), title_id: Some("film1".into()) }, String::new(), 0);
        run(&mut p, 0, 1500);
        (p, sources)
    }

    fn heard_track(p: &mut Player) -> Option<u64> {
        p.session.info(0)["heard"]["trackSelected"]["index"].as_u64()
    }

    #[test]
    fn a_title_opens_at_its_place_with_english_subtitles_on_its_english_audio() {
        let (mut p, sources) = opened(Some(2232.0));
        assert_eq!(*p.state(), State::Playing);
        let at = p.session.position(1500);
        assert!((2_232_000..2_234_000).contains(&at), "{at}");
        let stream = p.stream.clone().unwrap();
        assert_eq!(p.audio.map(|i| stream.audio[i].index), Some(1), "the default track, English");
        assert_eq!(p.sub.map(|i| stream.subs[i].index), Some(3), "English subtitles on English audio");
        assert_eq!(subs::cue_text(&p.cues, at, p.offset), Some("- You should not have come here.\n- I had no choice."));
        assert_eq!(heard_track(&mut p), Some(0), "English is the pipeline's first track");
        assert_eq!(sources.heard()[..2], ["open 0123456789abcdef0123456789abcdef".to_string(), "subtitle 3".into()]);
    }

    #[test]
    fn reports_a_start_every_ten_seconds_after_a_pause_and_one_stop_with_the_choices_sent() {
        let (mut p, sources) = opened(Some(600.0));
        run(&mut p, 1520, 12_000);
        p.key(Key::Ok, 12_000);
        run(&mut p, 12_020, 12_500);
        p.finish(12_500);
        p.finish(12_600);
        let reports: Vec<String> = sources.heard().into_iter().filter(|h| !h.starts_with("subtitle") && !h.starts_with("open") && !h.starts_with("about")).collect();
        assert_eq!(reports.len(), 5, "{reports:?}");
        assert!(reports[0].starts_with("Start 60"));
        assert!(reports[1].starts_with("Progress 61") && reports[1].ends_with("false"), "{reports:?}");
        assert!(reports[2].starts_with("Progress") && reports[2].ends_with("true"), "the pause is heard at once: {reports:?}");
        assert!(reports[3].starts_with("Stop"));
        assert_eq!(reports[4], "flush");
    }

    #[test]
    fn when_nothing_plays_it_here_the_web_lumen_gets_it_from_the_same_place() {
        let sources = Arc::new(fake::FakeSources { refuse: true, ..Default::default() });
        let mut p = Player::with(false, sources, false);
        p.open(PlayRequest::Ask { id: "0123456789abcdef0123456789abcdef".into(), from_s: Some(90.0), title: "F".into(), title_id: None }, String::new(), 0);
        p.tick(20);
        assert_eq!(p.take_leave(), Some(Leave::Web(json!({"play": {"id": "0123456789abcdef0123456789abcdef", "ticks": 900_000_000u64}}))));
    }

    #[test]
    fn a_pipeline_that_fails_mid_play_hands_the_title_to_the_web_lumen_where_it_was() {
        let (mut p, _) = opened(Some(600.0));
        let gen = p.session.gen();
        let id = p.session.media_id().unwrap().to_string();
        p.session.heard(gen, media::Event::Message(json!({"error": {"mediaId": id, "errorCode": 7}})), 1600);
        p.tick(1620);
        let Some(Leave::Web(params)) = p.take_leave() else { panic!("no hand-over") };
        let ticks = params["play"]["ticks"].as_u64().unwrap();
        assert!((6_000_000_000..6_020_000_000).contains(&ticks), "{ticks}");
    }

    #[test]
    fn the_end_leaves_the_player() {
        let sources = Arc::new(fake::FakeSources::default());
        let mut p = Player::with(false, sources, false);
        p.open(PlayRequest::Ask { id: "0123456789abcdef0123456789abcdef".into(), from_s: Some(118.0 * 60.0 - 3.0), title: "F".into(), title_id: None }, String::new(), 0);
        run(&mut p, 0, 8000);
        assert_eq!(p.take_leave(), Some(Leave::Done));
    }

    #[test]
    fn down_reaches_the_buttons_and_the_subtitle_menu_turns_them_off_and_the_choice_is_kept() {
        let (mut p, sources) = opened(Some(2232.0));
        assert_eq!(p.key(Key::Down, 1600), Outcome::Stay);
        assert_eq!(p.zone, Zone::Buttons(0));
        p.key(Key::Right, 1620);
        p.key(Key::Ok, 1640);
        assert_eq!(p.zone, Zone::Menu(Kind::Subtitles, 2), "opens on the English track");
        p.key(Key::Up, 1660);
        p.key(Key::Ok, 1680);
        assert_eq!((p.sub, p.cues.len(), p.zone), (None, 0, Zone::Buttons(1)));
        assert_eq!(p.choices.subtitle("film1"), Some(subs::Kept::Off));
        assert!(sources.heard().contains(&"keep subtitle film1 None".to_string()));
        assert_eq!(p.key(Key::Back, 1700), Outcome::Stay, "Back leaves the buttons first");
        assert_eq!(p.zone, Zone::Picture);
        assert_eq!(p.key(Key::Back, 1720), Outcome::Exit);
        // the same film again: subtitles stay off
        p.open(PlayRequest::Ask { id: "0123456789abcdef0123456789abcdef".into(), from_s: None, title: "Film".into(), title_id: Some("film1".into()) }, String::new(), 2000);
        p.tick(2020);
        assert_eq!(p.sub, None);
    }

    #[test]
    fn the_timing_row_moves_the_cues_and_is_kept_for_the_file() {
        let (mut p, sources) = opened(Some(2232.0));
        p.key(Key::Down, 1600);
        p.key(Key::Right, 1620);
        p.key(Key::Ok, 1640);
        for _ in 0..3 {
            p.key(Key::Up, 1660);
        }
        p.key(Key::Right, 1680);
        p.key(Key::Right, 1700);
        assert_eq!(p.offset, 0.5);
        assert_eq!(p.choices.offset("0123456789abcdef0123456789abcdef"), 0.5);
        assert!(sources.heard().contains(&"keep offset 0123456789abcdef0123456789abcdef 0.5".to_string()));
        assert_eq!(subs::cue_text(&p.cues, 2_227_600, p.offset).map(|t| &t[..5]), Some("- You"), "shown half a second earlier");
    }

    #[test]
    fn the_audio_menu_switches_by_language_in_the_pipelines_order_and_keeps_it() {
        let (mut p, sources) = opened(Some(600.0));
        p.key(Key::Down, 1600);
        p.key(Key::Right, 1620);
        p.key(Key::Right, 1640);
        p.key(Key::Ok, 1660);
        assert_eq!(p.zone, Zone::Menu(Kind::Audio, 0));
        p.key(Key::Down, 1680);
        p.key(Key::Ok, 1700);
        run(&mut p, 1720, 1800);
        assert_eq!(heard_track(&mut p), Some(1), "French is the pipeline's second track");
        assert_eq!(p.choices.audio("film1").as_deref(), Some("fre"));
        assert!(sources.heard().contains(&"keep audio film1 Some(\"fre\")".to_string()));
    }

    #[test]
    fn a_subtitle_still_on_its_way_is_asked_for_again() {
        let (mut p, _) = opened(Some(600.0));
        let gen = p.sub_asked;
        p.subtitle_arrived(gen, Ok(lumen_plugin_api::SubtitleLoad { state: SubtitleState::Partial, until: 30.0, vtt: "WEBVTT\n\n00:01.000 --> 00:02.000\nx\n".into() }), 2000);
        assert_eq!((p.cues.len(), p.sub_again_at), (1, Some(2000 + SUB_AGAIN_MS)));
        p.subtitle_arrived(gen.wrapping_sub(1), Ok(lumen_plugin_api::SubtitleLoad { state: SubtitleState::Ready, until: 0.0, vtt: String::new() }), 2100);
        assert_eq!(p.cues.len(), 1, "an older answer is not taken");
        p.tick(2000 + SUB_AGAIN_MS);
        p.tick(2020 + SUB_AGAIN_MS);
        assert_eq!(p.sub_again_at, None);
        assert_eq!(p.cues.len(), 2, "the whole file came");
    }

    // ---------- lot P3: the series around an episode ----------

    const CREDITS_S: f64 = fake::EPISODE_MINUTES as f64 * 60.0 - 90.0;

    fn episode(from_s: f64) -> (Player, Arc<fake::FakeSources>) {
        let sources = Arc::new(fake::FakeSources::default());
        let mut p = Player::with(false, sources.clone(), false);
        p.open(PlayRequest::Ask { id: "ep13".into(), from_s: Some(from_s), title: "Severance".into(), title_id: Some("severance".into()) }, String::new(), 0);
        run(&mut p, 0, 1500);
        (p, sources)
    }

    fn reports_and_opens(sources: &fake::FakeSources) -> Vec<String> {
        sources.heard().into_iter().filter(|h| h.starts_with("open") || h.starts_with("Stop")).map(|h| if h.starts_with("Stop") { "Stop".to_string() } else { h }).collect()
    }

    #[test]
    fn an_episode_gets_its_series_title_and_the_episodes_and_next_buttons_a_film_does_not() {
        let (p, sources) = episode(1200.0);
        assert_eq!(p.title, "Severance · S1 E3 · In Perpetuity");
        assert_eq!(p.buttons(), [Button::Pause, Button::Subtitles, Button::Audio, Button::Episodes, Button::Next]);
        assert!(sources.heard().contains(&"about ep13".to_string()));
        let (film, _) = opened(Some(600.0));
        assert_eq!(film.buttons(), [Button::Pause, Button::Subtitles, Button::Audio]);
    }

    #[test]
    fn the_episode_list_opens_on_the_episode_playing_and_ok_plays_another_from_where_it_was_left_after_stopping_this_one() {
        let (mut p, sources) = episode(1200.0);
        p.key(Key::Down, 1600);
        for _ in 0..3 {
            p.key(Key::Right, 1610);
        }
        p.key(Key::Ok, 1620);
        assert_eq!(p.picker.map(|k| (k.season, k.at)), Some((1, 2)), "on S1 E3");
        assert_eq!(p.bar_alpha(1620), 0.0, "the bar goes while the list is open");
        p.key(Key::Right, 1640);
        p.key(Key::Ok, 1660);
        assert!(p.picker.is_none());
        assert_eq!(p.request, Some(PlayRequest::Ask { id: "ep14".into(), from_s: None, title: "Severance · S1 E4 · The You You Are".into(), title_id: Some("severance".into()) }));
        assert_eq!(reports_and_opens(&sources), ["open ep13", "Stop", "open ep14"], "the stop goes out before the next opens");
        run(&mut p, 1680, 3000);
        assert_eq!(p.stream.as_ref().map(|s| s.item_id.as_str()), Some("ep14"));
        assert_eq!(p.title, "Severance · S1 E4 · The You You Are");
    }

    #[test]
    fn back_closes_the_list_and_picking_the_episode_playing_changes_nothing() {
        let (mut p, sources) = episode(1200.0);
        p.picker = p.about.as_ref().map(|a| episodes::Picker::open(a, "ep13"));
        p.key(Key::Back, 1600);
        assert!(p.picker.is_none());
        assert_eq!(p.key(Key::Back, 1620), Outcome::Exit);
        p.picker = p.about.as_ref().map(|a| episodes::Picker::open(a, "ep13"));
        p.key(Key::Ok, 1640);
        assert_eq!(reports_and_opens(&sources), ["open ep13"]);
    }

    #[test]
    fn the_card_shows_at_the_credits_counts_down_and_the_next_episode_starts_by_itself_from_its_start() {
        let (mut p, sources) = episode(CREDITS_S - 2.0);
        assert!(!p.card_shown(1500));
        run(&mut p, 1520, 3000);
        assert!(p.card_shown(3000));
        let (t, _) = p.times_s(3000);
        assert!((6..=8).contains(&next::seconds_left(CREDITS_S + 8.0, t)), "{t}");
        run(&mut p, 3020, 11_000);
        assert_eq!(reports_and_opens(&sources), ["open ep13", "Stop", "open ep14"]);
        assert_eq!(p.request.as_ref().and_then(PlayRequest::from_ms), Some(0), "from its start");
        assert_eq!(p.chain, 1);
        assert!(p.take_leave().is_none());
    }

    #[test]
    fn back_puts_the_card_away_and_the_episode_plays_out_then_the_player_closes() {
        let (mut p, sources) = episode(CREDITS_S + 1.0);
        assert!(p.card_shown(1500));
        assert_eq!(p.key(Key::Back, 1500), Outcome::Stay);
        assert!(p.cancelled && !p.card_shown(1520));
        run(&mut p, 1520, 100_000);
        assert_eq!(p.take_leave(), Some(Leave::Done));
        assert_eq!(reports_and_opens(&sources), ["open ep13"]);
    }

    #[test]
    fn play_now_on_the_card_plays_the_next_and_starts_a_new_count() {
        let (mut p, sources) = episode(CREDITS_S + 1.0);
        p.chain = 2;
        p.key(Key::Ok, 1500);
        assert_eq!(p.chain, 0);
        assert_eq!(reports_and_opens(&sources).last().map(String::as_str), Some("open ep14"));
    }

    #[test]
    fn after_three_episodes_in_a_row_still_there_asks_and_nothing_starts_by_itself() {
        let (mut p, sources) = episode(CREDITS_S + 1.0);
        p.chain = next::STILL_THERE_AFTER;
        assert!(p.card_shown(1500) && p.still_there());
        p.key(Key::Right, 1500);
        assert_eq!((p.card_button, p.chain), (1, next::STILL_THERE_AFTER), "keys on the card are not an answer");
        run(&mut p, 1520, 100_000);
        assert_eq!(p.take_leave(), Some(Leave::Done), "the episode ends and the player closes");
        assert_eq!(reports_and_opens(&sources), ["open ep13"]);
    }

    #[test]
    fn keep_watching_answers_still_there() {
        let (mut p, sources) = episode(CREDITS_S + 1.0);
        p.chain = next::STILL_THERE_AFTER;
        p.key(Key::Ok, 1500);
        assert_eq!(p.chain, 0);
        assert_eq!(reports_and_opens(&sources).last().map(String::as_str), Some("open ep14"));
    }

    #[test]
    fn any_other_key_is_someone_there() {
        let (mut p, _) = episode(1200.0);
        p.chain = 2;
        p.key(Key::Down, 1600);
        assert_eq!(p.chain, 0);
    }

    #[test]
    fn skip_intro_shows_in_the_intro_and_ok_jumps_to_its_end() {
        let (mut p, _) = episode(70.0);
        assert!(p.skip_shown(1500));
        p.key(Key::Ok, 1500);
        assert_eq!(*p.state(), State::Playing, "OK skipped, it did not pause");
        run(&mut p, 1520, 2500);
        let (t, _) = p.times_s(2500);
        assert!((150.0..152.0).contains(&t), "{t}");
        assert!(!p.skip_shown(2500));
        p.key(Key::Ok, 2520);
        assert_eq!(*p.state(), State::Paused, "past the intro OK pauses");
    }

    #[test]
    fn a_pending_jump_asks_for_the_picture_it_aims_at_and_its_neighbours_first() {
        let (mut p, _) = opened(Some(2232.0));
        p.images = crate::films::images::Images::without_worker();
        let here = p.session.position(1500);
        assert!(p.trick_tile(here).is_none() && p.images.waiting().is_empty(), "no jump, no picture");
        p.key(Key::Right, 1500);
        p.key(Key::Right, 1600);
        p.key(Key::Right, 1700);
        let at = p.shown_position(1700);
        assert!((2_262_000..2_265_000).contains(&at), "{at}");
        assert!(p.trick_tile(at).is_none(), "not there yet");
        let dir = std::env::var("LUMEN_FIXTURES").unwrap_or_else(|_| "fixtures".into());
        let url = |k: u32| format!("{dir}/trickplay/2.jpg?tile={k}");
        assert_eq!(p.images.waiting(), vec![url(27), url(25), url(29), url(26)], "the one shown asked last, so the worker brings it first");
        p.trick_tile(at);
        assert_eq!(p.images.waiting().len(), 4, "each asked once");
    }

    fn finished_film(watched: bool) -> Player {
        let sources = Arc::new(fake::FakeSources { finished: watched, ..Default::default() });
        let mut p = Player::with(false, sources, false);
        p.open(PlayRequest::Ask { id: "0123456789abcdef0123456789abcdef".into(), from_s: Some(118.0 * 60.0 - 3.0), title: "Dune".into(), title_id: None }, String::new(), 0);
        run(&mut p, 0, 8000);
        assert_eq!(p.take_leave(), Some(Leave::Done));
        p.finish(8000);
        p
    }

    #[test]
    fn a_film_watched_to_the_end_is_left_to_rate_one_stopped_before_is_not() {
        let p = finished_film(true);
        let left = p.finished_to.lock().unwrap().clone().unwrap();
        assert_eq!((left.id.as_str(), left.kind, left.title.as_str()), ("0123456789abcdef0123456789abcdef", ItemKind::Movie, "Dune"));
        assert!(finished_film(false).finished_to.lock().unwrap().is_none());
    }

    #[test]
    fn a_series_is_left_to_rate_after_its_last_episode_not_after_one_with_another_after_it() {
        let sources = Arc::new(fake::FakeSources { finished: true, ..Default::default() });
        let mut p = Player::with(false, sources.clone(), false);
        p.open(PlayRequest::Ask { id: "ep13".into(), from_s: Some(1200.0), title: "S".into(), title_id: None }, String::new(), 0);
        run(&mut p, 0, 1500);
        p.finish(1500);
        assert!(p.finished_to.lock().unwrap().is_none(), "S1 E3 has S1 E4 after it");
        let mut p = Player::with(false, sources, false);
        p.open(PlayRequest::Ask { id: "ep24".into(), from_s: Some(CREDITS_S + 1.0), title: "S".into(), title_id: None }, String::new(), 0);
        run(&mut p, 0, 1500);
        p.finish(1500);
        let left = p.finished_to.lock().unwrap().clone().unwrap();
        assert_eq!((left.id.as_str(), left.kind, left.title.as_str()), ("severance", ItemKind::Series, "Severance"));
    }

    #[test]
    fn the_last_episode_has_no_card_and_ends_the_player() {
        let sources = Arc::new(fake::FakeSources::default());
        let mut p = Player::with(false, sources, false);
        p.open(PlayRequest::Ask { id: "ep24".into(), from_s: Some(CREDITS_S + 1.0), title: "S".into(), title_id: None }, String::new(), 0);
        run(&mut p, 0, 1500);
        assert!(p.next_episode().is_none() && !p.card_shown(1500));
        assert!(!p.buttons().contains(&Button::Next));
        run(&mut p, 1520, 100_000);
        assert_eq!(p.take_leave(), Some(Leave::Done));
    }
}
