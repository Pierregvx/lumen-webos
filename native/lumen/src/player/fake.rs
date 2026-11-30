//! A stand-in for the TV's media service that plays on a clock, so the player can be tested and pictured on the NAS with no
//! video. `play fake:<minutes>` uses it on the TV too. It answers as spike 5 saw the real one answer.

use super::media::{Command, Event, Media, TICK_MS};
use super::episodes::{About, Episode};
use super::next::Segments;
use super::source::{PlayRequest, Report, Sources, Stream, Sub};
use lumen_plugin_api::{AudioChoice, AudioTrack, Play, PlayMode, PlaySubtitle, SavedChoice, SubtitleLoad, SubtitleState, SubtitleTrack, Trickplay};
use serde_json::json;

pub const LOAD_MS: u32 = 400;
pub const COMPLETED_MS: u32 = 150;
pub const SEEK_MS: u32 = 300;
const DEFAULT_LENGTH_MS: u64 = 118 * 60 * 1000;

struct Clip {
    id: String,
    gen: u32,
    length: u64,
    at: u64,
    since: u32,
    playing: bool,
    next_tick: u32,
}

impl Clip {
    fn position(&self, now: u32) -> u64 {
        let run = if self.playing { (now.wrapping_sub(self.since) as i32).max(0) as u64 } else { 0 };
        (self.at + run).min(self.length)
    }
}

#[derive(Default)]
pub struct FakeMedia {
    due: Vec<(u32, u32, Event)>,
    clip: Option<Clip>,
    made: u32,
    pub unloaded: Vec<String>,
}

/// `fake:<minutes>` gives the length; anything else is two hours
fn length_of(uri: &str) -> u64 {
    uri.strip_prefix("fake:").and_then(|m| m.parse::<u64>().ok()).filter(|m| *m > 0).map_or(DEFAULT_LENGTH_MS, |m| m * 60 * 1000)
}

impl FakeMedia {
    pub fn new() -> FakeMedia {
        FakeMedia::default()
    }

    fn later(&mut self, at: u32, gen: u32, event: Event) {
        self.due.push((at, gen, event));
    }

    fn ours(&mut self, id: &str) -> Option<&mut Clip> {
        self.clip.as_mut().filter(|c| c.id == id)
    }
}

impl Media for FakeMedia {
    fn send(&mut self, gen: u32, command: &Command, now: u32) {
        match command {
            Command::Load { uri, payload } => {
                self.made += 1;
                let id = format!("_Fake_{}", self.made);
                let at = payload["payload"]["option"]["transmission"]["playTime"]["start"].as_u64().unwrap_or(0);
                self.later(now + LOAD_MS, gen, Event::Loaded(Ok(id.clone())));
                self.clip = Some(Clip { id, gen, length: length_of(uri), at, since: now, playing: false, next_tick: now });
            }
            Command::Subscribe(id) => {
                if let Some(clip) = self.ours(id) {
                    let (gen, length, id) = (clip.gen, clip.length, id.clone());
                    let info = json!({"sourceInfo": {"container": "fake", "duration": length, "programInfo": [{"numAudioTracks": 2, "numSubtitleTracks": 0, "audioTrackInfo": [{"language": "en"}, {"language": "fr"}]}]}});
                    self.later(now + COMPLETED_MS, gen, Event::Message(json!({"loadCompleted": {"mediaId": id}})));
                    self.later(now + COMPLETED_MS, gen, Event::Message(info));
                }
            }
            Command::Unsubscribe => self.due.retain(|(_, g, e)| *g != gen || !matches!(e, Event::Message(_))),
            Command::Play(id) => {
                if let Some(clip) = self.ours(id) {
                    clip.at = clip.position(now);
                    clip.since = now;
                    clip.playing = true;
                    clip.next_tick = now + TICK_MS;
                    let gen = clip.gen;
                    self.later(now, gen, Event::Message(json!({"playing": {}})));
                }
            }
            Command::Pause(id) => {
                if let Some(clip) = self.ours(id) {
                    clip.at = clip.position(now);
                    clip.playing = false;
                    let gen = clip.gen;
                    self.later(now, gen, Event::Message(json!({"paused": {}})));
                }
            }
            Command::Seek(id, ms) => {
                if let Some(clip) = self.ours(id) {
                    clip.at = (*ms).min(clip.length);
                    clip.since = now + SEEK_MS;
                    let gen = clip.gen;
                    self.later(now + SEEK_MS, gen, Event::Message(json!({"seekDone": {}})));
                }
            }
            Command::SelectTrack(id, kind, index) => {
                if let Some(clip) = self.ours(id) {
                    let gen = clip.gen;
                    self.later(now, gen, Event::Message(json!({"trackSelected": {"type": kind, "index": index}})));
                }
            }
            Command::Unload(id) => {
                self.unloaded.push(id.clone());
                if self.clip.as_ref().is_some_and(|c| &c.id == id) {
                    self.clip = None;
                }
            }
        }
    }

    fn heard(&mut self, now: u32) -> Vec<(u32, Event)> {
        self.due.sort_by_key(|(at, _, _)| *at);
        let ready = self.due.iter().take_while(|(at, _, _)| at.wrapping_sub(now) as i32 <= 0).count();
        let mut out: Vec<(u32, Event)> = self.due.drain(..ready).map(|(_, gen, event)| (gen, event)).collect();
        if let Some(clip) = self.clip.as_mut().filter(|c| c.playing) {
            if clip.next_tick.wrapping_sub(now) as i32 <= 0 {
                while clip.next_tick.wrapping_sub(now) as i32 <= 0 {
                    clip.next_tick += TICK_MS;
                }
                let at = clip.position(now);
                let started = now.wrapping_sub(clip.since) as i32 >= 0;
                out.push((clip.gen, Event::Message(json!({"currentTime": if started { at } else { clip.at }}))));
                if at >= clip.length {
                    clip.playing = false;
                    out.push((clip.gen, Event::Message(json!({"endOfStream": {}}))));
                }
            }
        }
        out
    }

    fn wait_ms(&self, now: u32) -> Option<u32> {
        let due = self.due.iter().map(|(at, _, _)| at.wrapping_sub(now) as i32);
        let tick = self.clip.as_ref().filter(|c| c.playing).map(|c| c.next_tick.wrapping_sub(now) as i32);
        due.chain(tick).min().map(|ms| ms.max(1) as u32)
    }

    fn name(&self) -> &'static str {
        "fake"
    }
}

/// What the shots and the player's tests play: a two-hour film with French and English audio (English first), English subtitles and
/// forced French ones, and a line said around 37:12. Every call is noted.
#[derive(Default)]
pub struct FakeSources {
    pub heard: std::sync::Mutex<Vec<String>>,
    /// `open` fails, as when neither the plugin nor Jellyfin can play the title
    pub refuse: bool,
    /// the stop says the title was watched to the end (lot P4's rating)
    pub finished: bool,
}

pub const FAKE_VTT: &str = "WEBVTT\n\n00:37:08.000 --> 00:37:16.000\n- You should not have come here.\n- I had no choice.\n\n00:37:20.000 --> 00:37:23.000\nThen go.\n";

impl FakeSources {
    fn hear(&self, line: String) {
        if let Ok(mut heard) = self.heard.lock() {
            heard.push(line);
        }
    }

    pub fn heard(&self) -> Vec<String> {
        self.heard.lock().map(|h| h.clone()).unwrap_or_default()
    }
}

impl Sources for FakeSources {
    fn open(&self, ask: &PlayRequest) -> Result<(Stream, Option<SavedChoice>), String> {
        self.hear(format!("open {}", ask.web_id()));
        if self.refuse {
            return Err("nobody plays it".into());
        }
        let track = |index, label: &str, lang: &str, is_default| AudioTrack { index, label: label.into(), lang: lang.into(), is_default, ordinal: None };
        let sub = |index, label: &str, lang: &str, is_forced| PlaySubtitle { index, label: label.into(), lang: lang.into(), is_default: false, is_forced, path: format!("/subs/{index}.vtt") };
        // an episode of the fake series (`ep…`) is 52 minutes long
        let episode = ask.web_id().starts_with("ep");
        let play = Play {
            play_id: "fake-play".into(),
            mode: PlayMode::Direct,
            url: if episode { format!("fake:{EPISODE_MINUTES}") } else { "fake:118".into() },
            item_id: ask.web_id().to_string(),
            media_source_id: "fake-source".into(),
            play_session_id: String::new(),
            start: ask.from_ms().map_or(0.0, |ms| ms as f64 / 1000.0),
            runtime: play_minutes(episode) as f64 * 60.0,
            audio_index: None,
            audio: vec![track(1, "English · Dolby Atmos", "eng", true), track(2, "Français · E-AC3 5.1", "fre", false)],
            subs: vec![sub(3, "English", "eng", false), sub(4, "Français (forcés)", "fre", true), sub(5, "Français", "fre", false)],
            // the seek bar's pictures (lot P4): sheets of 10 × 10, one picture every 10 s; the shots' fixtures have sheet 2 (37:00 to 53:40)
            trickplay: Some(Trickplay { width: 320, height: 180, cols: 10, rows: 10, count: (play_minutes(episode) * 6) as u32, interval_ms: 10_000, sheets: format!("{}/trickplay", fixtures_dir()) }),
            ..Play::default()
        };
        let title_id = match ask {
            PlayRequest::Ask { title_id: Some(t), .. } => t.clone(),
            _ => String::new(),
        };
        Ok((Stream::of_play(play, false, &title_id, ask.web_id()), None))
    }

    fn subtitle(&self, _stream: &Stream, sub: &Sub) -> Result<SubtitleLoad, String> {
        self.hear(format!("subtitle {}", sub.index));
        Ok(SubtitleLoad { state: SubtitleState::Ready, until: 0.0, vtt: FAKE_VTT.into() })
    }

    fn report(&self, _stream: &Stream, report: Report, position_s: f64, paused: bool) -> Result<Option<bool>, String> {
        self.hear(format!("{report:?} {} {paused}", position_s.round()));
        Ok((report == Report::Stop).then_some(self.finished))
    }

    fn keep_subtitle(&self, title_id: &str, track: Option<SubtitleTrack>) {
        self.hear(format!("keep subtitle {title_id} {:?}", track.map(|t| t.index)));
    }

    fn keep_audio(&self, title_id: &str, choice: Option<AudioChoice>) {
        self.hear(format!("keep audio {title_id} {:?}", choice.map(|c| c.lang)));
    }

    fn keep_offset(&self, file_id: &str, seconds: f64) {
        self.hear(format!("keep offset {file_id} {seconds}"));
    }

    fn flush(&self) {
        self.hear("flush".into());
    }

    fn about(&self, stream: &Stream) -> Result<About, String> {
        self.hear(format!("about {}", stream.item_id));
        if stream.item_id.starts_with("ep") {
            Ok(fake_series())
        } else {
            Ok(About::default())
        }
    }
}

/// the fake series' episodes are this long
pub const EPISODE_MINUTES: u64 = 52;

fn play_minutes(episode: bool) -> u64 {
    if episode { EPISODE_MINUTES } else { 118 }
}

fn fixtures_dir() -> String {
    std::env::var("LUMEN_FIXTURES").unwrap_or_else(|_| "fixtures".into())
}

/// « Severance »: season 1 of nine episodes (the first two watched, the third half way), season 2 of four; ids `ep<season><n>`. Its
/// intro runs from 1:00 to 2:30, its credits start at 50:30. The stills are the films fixtures' pictures (the shots).
pub fn fake_series() -> About {
    let dir = fixtures_dir();
    let names = ["Good News About Hell", "Half Loop", "In Perpetuity", "The You You Are", "The Grim Barbarity of Optics and Design", "Hide and Seek", "Defiant Jazz", "What's for Dinner?", "The We We Are"];
    let ep = |season: u32, n: u32| {
        let name = if season == 1 { names[(n - 1) as usize].to_string() } else { format!("Chapter {n}") };
        Episode {
            id: format!("ep{season}{n}"),
            season,
            number: Some(n),
            label: format!("S{season} E{n} · {name}"),
            name,
            minutes: Some(EPISODE_MINUTES as u32 - n % 3),
            played: season == 1 && n < 3,
            progress: (season == 1 && n == 3).then_some(0.45),
            still: Some(if n % 3 == 0 { format!("{dir}/films/backdrop.jpg") } else { format!("{dir}/films/poster-{}.jpg", ["a", "b", "c", "d", "e", "f", "g", "h"][(n as usize + season as usize) % 8]) }),
        }
    };
    let mut episodes: Vec<Episode> = (1..=9).map(|n| ep(1, n)).collect();
    episodes.extend((1..=4).map(|n| ep(2, n)));
    About { series: "Severance".into(), series_id: Some("severance".into()), episodes, segments: Segments { intro: Some((60.0, 150.0)), outro_start: Some(EPISODE_MINUTES as f64 * 60.0 - 90.0) }, next_up: None }
}

#[cfg(test)]
mod tests {
    use super::super::media::{MediaSession, StartBy, State};
    use super::*;
    use serde_json::Value;

    fn run(s: &mut MediaSession, m: &mut FakeMedia, from: u32, to: u32) {
        let mut now = from;
        while now <= to {
            for (gen, c) in s.take_commands() {
                m.send(gen, &c, now);
            }
            for (gen, e) in m.heard(now) {
                s.heard(gen, e, now);
            }
            s.tick(now);
            now += 20;
        }
    }

    #[test]
    fn a_title_loads_starts_at_its_resume_point_and_runs_on_the_clock() {
        let (mut s, mut m) = (MediaSession::new("app"), FakeMedia::new());
        s.load("fake:120", "", 2_232_000, StartBy::Seek, &Value::Null, 0);
        run(&mut s, &mut m, 0, 1500);
        assert_eq!(s.state(), &State::Playing);
        assert_eq!(s.duration(), Some(120 * 60 * 1000));
        let at = s.position(1500);
        assert!((2_232_000..2_233_000).contains(&at), "{at}");
        run(&mut s, &mut m, 1520, 11_500);
        let at = s.position(11_500);
        assert!((2_241_500..2_243_000).contains(&at), "{at}");
    }

    #[test]
    fn unloading_lets_the_fake_pipeline_go_and_a_new_load_gets_a_new_one() {
        let (mut s, mut m) = (MediaSession::new("app"), FakeMedia::new());
        s.load("fake:10", "", 0, StartBy::Seek, &Value::Null, 0);
        run(&mut s, &mut m, 0, 1000);
        s.load("fake:20", "", 0, StartBy::Seek, &Value::Null, 1000);
        run(&mut s, &mut m, 1000, 2000);
        assert_eq!(m.unloaded, vec!["_Fake_1".to_string()]);
        assert_eq!(s.media_id(), Some("_Fake_2"));
        s.unload();
        run(&mut s, &mut m, 2000, 2100);
        assert_eq!(m.unloaded.len(), 2);
    }

    #[test]
    fn a_short_clip_reaches_its_end() {
        let (mut s, mut m) = (MediaSession::new("app"), FakeMedia::new());
        s.load("fake:1", "", 55_000, StartBy::Seek, &Value::Null, 0);
        run(&mut s, &mut m, 0, 8000);
        assert_eq!(s.state(), &State::Ended);
    }
}
