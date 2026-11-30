//! One title on the TV's media service (`com.webos.media`, uMediaServer), as a state machine with no I/O of its own: calls go out
//! as `Command`s and answers come back as `Event`s, tagged with the load they belong to, so an answer to an older load is never
//! taken for the current one. docs/plans/native-films.md, section 1.

use serde_json::{json, Map, Value};

/// the media service sends the time about this often while playing (spike 5)
pub const TICK_MS: u32 = 200;
/// between ticks the shown time runs on the local clock, but never more than this past the last tick, so a stall shows as a stop
const MAX_RUN_MS: u32 = 1000;
/// a tick this far behind the shown time is a real jump back (a seek from elsewhere), not a late tick
const BACK_JUMP_MS: u64 = 1000;
/// while a seek is out, a tick this close to its target ends it, in case `seekDone` never comes
const SEEK_NEAR_MS: u64 = 2000;
/// a seek, or the wait for `seekDone` before the first play, gives up after this long
const SEEK_GIVE_UP_MS: u32 = 3000;
/// after `seekDone`, ticks far from the target are left over from before the seek, for this long
const SETTLE_MS: u32 = 1000;
const SETTLE_FAR_MS: u64 = 3000;
/// some pipelines may send `loadCompleted` before the subscription is in place: play anyway after this long
const LOAD_COMPLETED_WAIT_MS: u32 = 2000;
const SEEKS_KEPT: usize = 20;

/// How the start position is reached (spike step b tries all three).
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum StartBy {
    /// `seek` once `loadCompleted` comes, then `play` once `seekDone` comes: no flash of the start
    Seek,
    /// `play`, then `seek` on the first tick
    After,
    /// `option.transmission.playTime.start` in the load itself
    Option,
}

impl StartBy {
    pub fn named(name: &str) -> Option<StartBy> {
        Some(match name {
            "seek" => StartBy::Seek,
            "after" => StartBy::After,
            "option" => StartBy::Option,
            _ => return None,
        })
    }
}

#[derive(Clone, PartialEq, Debug)]
pub enum State {
    Idle,
    Loading,
    Loaded,
    Playing,
    Paused,
    Ended,
    Failed(String),
}

impl State {
    pub fn name(&self) -> &'static str {
        match self {
            State::Idle => "idle",
            State::Loading => "loading",
            State::Loaded => "loaded",
            State::Playing => "playing",
            State::Paused => "paused",
            State::Ended => "ended",
            State::Failed(_) => "failed",
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
#[cfg_attr(not(feature = "dev"), allow(dead_code))]
pub enum Command {
    Load { uri: String, payload: Value },
    Subscribe(String),
    /// ends the subscription of the load it is tagged with
    Unsubscribe,
    Play(String),
    Pause(String),
    Seek(String, u64),
    SelectTrack(String, &'static str, u32),
    Unload(String),
}

impl Command {
    /// the media service's method and its payload
    pub fn call(&self) -> Option<(&'static str, Value)> {
        Some(match self {
            Command::Load { payload, .. } => ("load", payload.clone()),
            Command::Subscribe(id) => ("subscribe", json!({"mediaId": id})),
            Command::Unsubscribe => return None,
            Command::Play(id) => ("play", json!({"mediaId": id})),
            Command::Pause(id) => ("pause", json!({"mediaId": id})),
            Command::Seek(id, ms) => ("seek", json!({"mediaId": id, "position": ms})),
            Command::SelectTrack(id, kind, index) => ("selectTrack", json!({"mediaId": id, "type": kind, "index": index})),
            Command::Unload(id) => ("unload", json!({"mediaId": id})),
        })
    }
}

#[derive(Clone, PartialEq, Debug)]
pub enum Event {
    /// the answer to `load`: the pipeline's `mediaId`
    Loaded(Result<String, String>),
    /// one message of the subscription
    Message(Value),
    /// the answer to any other call, by its method name
    Answered(&'static str, Result<(), String>),
}

/// Where commands go: the TV's media service (`luna.rs`) or a stand-in that plays on a clock (`fake.rs`).
pub trait Media {
    fn send(&mut self, gen: u32, command: &Command, now: u32);
    fn heard(&mut self, now: u32) -> Vec<(u32, Event)>;
    fn wait_ms(&self, _now: u32) -> Option<u32> {
        None
    }
    fn name(&self) -> &'static str;
}

pub struct MediaSession {
    app_id: String,
    gen: u32,
    state: State,
    media_id: Option<String>,
    uri: String,
    start_ms: u64,
    start_by: StartBy,
    out: Vec<(u32, Command)>,
    reported: u64,
    heard_at: u32,
    shown: u64,
    ticked: bool,
    seeking: Option<(u64, u32)>,
    settle: Option<(u64, u32)>,
    play_after_seek: bool,
    seek_after_play: Option<u64>,
    duration: Option<u64>,
    audio_tracks: Option<u64>,
    text_tracks: Option<u64>,
    buffering: bool,
    load_sent_at: u32,
    load_answered_at: Option<u32>,
    load_completed_ms: Option<u32>,
    first_time_ms: Option<u32>,
    seek_ms: Vec<u32>,
    last: Map<String, Value>,
    last_error: Option<String>,
}

/// a URL as it may be shown or logged: the value of any key or token in it is left out
pub fn redacted(uri: &str) -> String {
    let mut out = String::with_capacity(uri.len());
    for (i, part) in uri.split('&').enumerate() {
        if i > 0 {
            out.push('&');
        }
        let secret = ["api_key=", "apikey=", "token=", "x-emby-token="].iter().any(|k| part.to_ascii_lowercase().rsplit(['?', '&']).next().is_some_and(|p| p.starts_with(k)));
        match part.find('=').filter(|_| secret) {
            Some(eq) => {
                out.push_str(&part[..=eq]);
                out.push('…');
            }
            None => out.push_str(part),
        }
    }
    out
}

fn number(v: &Value) -> Option<u64> {
    v.as_u64().or_else(|| v.as_f64().filter(|f| *f >= 0.0).map(|f| f as u64))
}

impl MediaSession {
    pub fn new(app_id: &str) -> MediaSession {
        MediaSession {
            app_id: app_id.to_string(),
            gen: 0,
            state: State::Idle,
            media_id: None,
            uri: String::new(),
            start_ms: 0,
            start_by: StartBy::Seek,
            out: Vec::new(),
            reported: 0,
            heard_at: 0,
            shown: 0,
            ticked: false,
            seeking: None,
            settle: None,
            play_after_seek: false,
            seek_after_play: None,
            duration: None,
            audio_tracks: None,
            text_tracks: None,
            buffering: false,
            load_sent_at: 0,
            load_answered_at: None,
            load_completed_ms: None,
            first_time_ms: None,
            seek_ms: Vec::new(),
            last: Map::new(),
            last_error: None,
        }
    }

    pub fn gen(&self) -> u32 {
        self.gen
    }

    pub fn state(&self) -> &State {
        &self.state
    }

    pub fn media_id(&self) -> Option<&str> {
        self.media_id.as_deref()
    }

    pub fn duration(&self) -> Option<u64> {
        self.duration
    }

    pub fn buffering(&self) -> bool {
        self.buffering
    }

    /// the pipeline's audio tracks in its own order, by language when it names them (`sourceInfo` > `programInfo` > `audioTrackInfo`)
    pub fn audio_langs(&self) -> Vec<Option<String>> {
        let tracks = self.last.get("sourceInfo").and_then(|i| i["programInfo"][0]["audioTrackInfo"].as_array().cloned()).unwrap_or_default();
        tracks.iter().map(|t| t["language"].as_str().map(str::trim).filter(|l| !l.is_empty()).map(String::from)).collect()
    }

    pub fn first_time_ms(&self) -> Option<u32> {
        self.first_time_ms
    }

    pub fn take_commands(&mut self) -> Vec<(u32, Command)> {
        std::mem::take(&mut self.out)
    }

    /// Loads a title, unloading whatever was loaded before. `extra` is merged into the load's `option` (for example
    /// `{"mediaTransportType":"HLS"}`).
    pub fn load(&mut self, uri: &str, window_id: &str, start_ms: u64, start_by: StartBy, extra: &Value, now: u32) {
        self.unload();
        let mut option = json!({"appId": self.app_id, "windowId": window_id});
        if let (Some(option), Some(extra)) = (option.as_object_mut(), extra.as_object()) {
            for (k, v) in extra {
                option.insert(k.clone(), v.clone());
            }
        }
        if start_by == StartBy::Option && start_ms > 0 {
            option["transmission"] = json!({"playTime": {"start": start_ms}});
        }
        let payload = json!({"uri": uri, "type": "media", "payload": {"option": option}});
        self.out.push((self.gen, Command::Load { uri: uri.to_string(), payload }));
        self.state = State::Loading;
        self.uri = uri.to_string();
        self.start_ms = start_ms;
        self.start_by = start_by;
        self.reported = start_ms;
        self.shown = start_ms;
        self.heard_at = now;
        self.ticked = false;
        self.seeking = None;
        self.settle = None;
        self.play_after_seek = false;
        self.seek_after_play = None;
        self.duration = None;
        self.audio_tracks = None;
        self.text_tracks = None;
        self.buffering = false;
        self.load_sent_at = now;
        self.load_answered_at = None;
        self.load_completed_ms = None;
        self.first_time_ms = None;
        self.seek_ms.clear();
        self.last = Map::new();
        self.last_error = None;
    }

    /// Lets go of the pipeline. Every way out of the player comes here: the pipeline outlives the app until `unload` (spike 5).
    /// Answers to anything sent before are ignored from now on.
    pub fn unload(&mut self) -> Option<String> {
        let id = self.media_id.take();
        if let Some(id) = &id {
            self.out.push((self.gen, Command::Unsubscribe));
            self.out.push((self.gen, Command::Unload(id.clone())));
        }
        self.gen = self.gen.wrapping_add(1);
        self.state = State::Idle;
        self.seeking = None;
        self.play_after_seek = false;
        id
    }

    pub fn heard(&mut self, gen: u32, event: Event, now: u32) {
        if let Event::Loaded(Ok(id)) = &event {
            if gen != self.gen || self.state != State::Loading || self.media_id.is_some() {
                // a load answered after the player moved on: its pipeline would be left behind
                self.out.push((gen, Command::Unload(id.clone())));
                return;
            }
        }
        if gen != self.gen {
            return;
        }
        match event {
            Event::Loaded(Ok(id)) => {
                self.out.push((gen, Command::Subscribe(id.clone())));
                self.media_id = Some(id);
                self.load_answered_at = Some(now);
            }
            Event::Loaded(Err(why)) => {
                if self.state == State::Loading {
                    self.state = State::Failed(why.clone());
                }
                self.last_error = Some(format!("load: {why}"));
            }
            Event::Message(message) => self.message(&message, now),
            Event::Answered(what, Err(why)) => {
                self.last_error = Some(format!("{what}: {why}"));
                if what == "seek" {
                    self.seek_ended(now, false);
                }
                if what == "subscribe" && self.state == State::Loading {
                    self.loaded(now);
                }
            }
            Event::Answered(_, Ok(())) => {}
        }
    }

    fn message(&mut self, message: &Value, now: u32) {
        let Some(fields) = message.as_object() else { return };
        let from = |body: &Value| body.get("mediaId").or_else(|| message.get("mediaId")).and_then(Value::as_str).map(String::from);
        for (key, body) in fields {
            if matches!(key.as_str(), "returnValue" | "subscribed" | "mediaId") {
                continue;
            }
            if from(body).is_some_and(|id| Some(id.as_str()) != self.media_id.as_deref()) {
                continue;
            }
            if key != "currentTime" {
                self.last.insert(key.clone(), body.clone());
            }
            match key.as_str() {
                "loadCompleted" => self.loaded(now),
                "currentTime" => {
                    if let Some(t) = number(body).or_else(|| body.get("currentTime").and_then(number)) {
                        self.time(t, now);
                    }
                }
                "playing" if matches!(self.state, State::Loaded | State::Paused) => {
                    self.state = State::Playing;
                    self.heard_at = now;
                    self.reported = self.shown;
                }
                "paused" if self.state == State::Playing => {
                    self.shown = self.position(now);
                    self.state = State::Paused;
                }
                "seekDone" => self.seek_ended(now, true),
                "endOfStream" => {
                    self.state = State::Ended;
                    if let Some(d) = self.duration {
                        self.shown = d;
                    }
                }
                "error" => {
                    let why = body["errorText"].as_str().map(String::from).or_else(|| body["errorCode"].as_i64().map(|c| format!("error {c}"))).unwrap_or_else(|| body.to_string());
                    self.last_error = Some(why.clone());
                    self.state = State::Failed(why);
                }
                "sourceInfo" => self.source_info(body),
                "bufferingStart" => self.buffering = true,
                "bufferingEnd" => self.buffering = false,
                _ => {}
            }
        }
    }

    fn source_info(&mut self, info: &Value) {
        let program = &info["programInfo"][0];
        self.duration = info.get("duration").and_then(number).or_else(|| program.get("duration").and_then(number)).filter(|d| *d > 0).or(self.duration);
        let count = |n: &str, list: &str| program.get(n).and_then(number).or_else(|| program[list].as_array().map(|l| l.len() as u64));
        self.audio_tracks = count("numAudioTracks", "audioTrackInfo").or(self.audio_tracks);
        self.text_tracks = count("numSubtitleTracks", "subtitleTrackInfo").or(self.text_tracks);
    }

    fn loaded(&mut self, now: u32) {
        if self.state != State::Loading || self.media_id.is_none() {
            return;
        }
        self.state = State::Loaded;
        self.load_completed_ms = Some(now.wrapping_sub(self.load_sent_at));
        match self.start_by {
            StartBy::Seek if self.start_ms > 0 => {
                self.play_after_seek = true;
                self.send_seek(self.start_ms, now);
            }
            StartBy::After if self.start_ms > 0 => {
                self.seek_after_play = Some(self.start_ms);
                self.play(now);
            }
            _ => self.play(now),
        }
    }

    fn time(&mut self, t: u64, now: u32) {
        if self.first_time_ms.is_none() && t > 0 && self.media_id.is_some() {
            self.first_time_ms = Some(now.wrapping_sub(self.load_sent_at));
        }
        if let Some(start) = self.seek_after_play.take() {
            return self.send_seek(start, now);
        }
        if let Some((target, _)) = self.seeking {
            if self.state != State::Playing || t.abs_diff(target) > SEEK_NEAR_MS {
                return;
            }
            self.seek_ended(now, true);
        }
        if let Some((target, at)) = self.settle {
            if now.wrapping_sub(at) >= SETTLE_MS {
                self.settle = None;
            } else if t.abs_diff(target) > SETTLE_FAR_MS {
                return;
            }
        }
        self.reported = t;
        self.heard_at = now;
        self.ticked = true;
        if t + BACK_JUMP_MS < self.shown || (self.state != State::Playing && t > self.shown) {
            self.shown = t;
        }
    }

    fn send_seek(&mut self, ms: u64, now: u32) {
        let Some(id) = self.media_id.clone() else { return };
        let ms = self.duration.map_or(ms, |d| ms.min(d.saturating_sub(1000)));
        self.out.push((self.gen, Command::Seek(id, ms)));
        self.seeking = Some((ms, now));
        self.settle = None;
        self.reported = ms;
        self.shown = ms;
        self.heard_at = now;
    }

    fn seek_ended(&mut self, now: u32, done: bool) {
        let Some((target, at)) = self.seeking.take() else { return };
        if done {
            self.seek_ms.push(now.wrapping_sub(at));
            if self.seek_ms.len() > SEEKS_KEPT {
                self.seek_ms.remove(0);
            }
        }
        self.reported = target;
        self.shown = target;
        self.heard_at = now;
        self.ticked = false;
        self.settle = Some((target, now));
        if self.play_after_seek {
            self.play_after_seek = false;
            self.play(now);
        }
    }

    pub fn play(&mut self, now: u32) {
        let Some(id) = self.media_id.clone() else { return };
        if !matches!(self.state, State::Loaded | State::Paused | State::Ended) {
            return;
        }
        if self.state == State::Loaded {
            self.ticked = false;
        }
        self.out.push((self.gen, Command::Play(id)));
        self.state = State::Playing;
        self.heard_at = now;
        self.reported = self.shown;
    }

    pub fn pause(&mut self, now: u32) {
        let Some(id) = self.media_id.clone() else { return };
        if self.state != State::Playing {
            return;
        }
        self.shown = self.position(now);
        self.reported = self.shown;
        self.state = State::Paused;
        self.out.push((self.gen, Command::Pause(id)));
    }

    pub fn toggle(&mut self, now: u32) {
        match self.state {
            State::Playing => self.pause(now),
            _ => self.play(now),
        }
    }

    /// Jumps to a position. While loading, it moves the start instead.
    pub fn seek_to(&mut self, ms: u64, now: u32) {
        if self.state == State::Loading {
            self.start_ms = ms;
            self.shown = ms;
            self.reported = ms;
            return;
        }
        if matches!(self.state, State::Idle | State::Failed(_)) {
            return;
        }
        self.send_seek(ms, now);
    }

    /// Jumps from where a jump already on its way lands, so jumps add up.
    pub fn seek_by(&mut self, delta_ms: i64, now: u32) {
        let from = self.target(now);
        self.seek_to((from as i64 + delta_ms).max(0) as u64, now);
    }

    /// where the picture is, or is about to be once a seek lands
    pub fn target(&mut self, now: u32) -> u64 {
        self.seeking.map_or_else(|| self.position(now), |(t, _)| t)
    }

    pub fn select_track(&mut self, kind: &'static str, index: u32) {
        if let Some(id) = self.media_id.clone() {
            self.out.push((self.gen, Command::SelectTrack(id, kind, index)));
        }
    }

    /// The time to show, in ms: the last tick run on by the local clock while playing, never backwards except for a real jump.
    pub fn position(&mut self, now: u32) -> u64 {
        if let Some((t, _)) = self.seeking {
            return t;
        }
        if self.state == State::Playing && self.ticked {
            let run = now.wrapping_sub(self.heard_at).min(MAX_RUN_MS) as u64;
            let at = self.reported + run;
            let at = self.duration.map_or(at, |d| at.min(d));
            self.shown = self.shown.max(at);
        }
        self.shown
    }

    /// timeouts; call once a frame
    pub fn tick(&mut self, now: u32) {
        if let Some((_, at)) = self.seeking {
            if now.wrapping_sub(at) >= SEEK_GIVE_UP_MS {
                self.last_error = Some("seek: no seekDone".into());
                self.seek_ended(now, false);
            }
        }
        if self.state == State::Loading && self.load_answered_at.is_some_and(|at| now.wrapping_sub(at) >= LOAD_COMPLETED_WAIT_MS) {
            self.last_error = Some("no loadCompleted: played anyway".into());
            self.loaded(now);
        }
    }

    pub fn wait_ms(&self, now: u32) -> Option<u32> {
        if let Some((_, at)) = self.seeking {
            return Some(SEEK_GIVE_UP_MS.saturating_sub(now.wrapping_sub(at)).max(1));
        }
        if let (State::Loading, Some(at)) = (&self.state, self.load_answered_at) {
            return Some(LOAD_COMPLETED_WAIT_MS.saturating_sub(now.wrapping_sub(at)).max(1));
        }
        None
    }

    /// everything known, for `nctl.mjs state`
    pub fn info(&mut self, now: u32) -> Value {
        let position = self.position(now);
        json!({
            "state": self.state.name(),
            "failed": match &self.state { State::Failed(why) => Value::from(why.as_str()), _ => Value::Null },
            "gen": self.gen,
            "mediaId": self.media_id,
            "uri": redacted(&self.uri),
            "start_ms": self.start_ms,
            "start_by": format!("{:?}", self.start_by),
            "position_ms": position,
            "reported_ms": self.reported,
            "seeking_to": self.seeking.map(|(t, _)| t),
            "duration_ms": self.duration,
            "audio_tracks": self.audio_tracks,
            "text_tracks": self.text_tracks,
            "buffering": self.buffering,
            "load_completed_ms": self.load_completed_ms,
            "first_time_ms": self.first_time_ms,
            "seek_ms": self.seek_ms,
            "last_error": self.last_error,
            "heard": self.last,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "_Media_1";

    fn sent(s: &mut MediaSession) -> Vec<Command> {
        s.take_commands().into_iter().map(|(_, c)| c).collect()
    }

    fn msg(s: &mut MediaSession, v: Value, now: u32) {
        let gen = s.gen();
        s.heard(gen, Event::Message(v), now);
    }

    fn playing(start: u64) -> MediaSession {
        let mut s = MediaSession::new("app");
        s.load("http://x/a.mkv", "_Window_Id_1", start, StartBy::Seek, &Value::Null, 0);
        let gen = s.gen();
        s.heard(gen, Event::Loaded(Ok(ID.into())), 100);
        msg(&mut s, json!({"loadCompleted": {"mediaId": ID}}), 200);
        if start > 0 {
            msg(&mut s, json!({"seekDone": {"mediaId": ID}}), 300);
        }
        s.take_commands();
        s
    }

    #[test]
    fn a_load_subscribes_with_the_answered_id_and_plays_once_the_pipeline_says_it_is_loaded() {
        let mut s = MediaSession::new("com.samrenfrew.lumen.native");
        s.load("http://x/a.mkv", "_Window_Id_5", 0, StartBy::Seek, &json!({"mediaTransportType": "HLS"}), 0);
        let load = sent(&mut s);
        let Command::Load { payload, .. } = &load[0] else { panic!("{load:?}") };
        assert_eq!(payload["type"], "media");
        assert_eq!(payload["payload"]["option"], json!({"appId": "com.samrenfrew.lumen.native", "windowId": "_Window_Id_5", "mediaTransportType": "HLS"}));
        assert_eq!(s.state(), &State::Loading);
        let gen = s.gen();
        s.heard(gen, Event::Loaded(Ok(ID.into())), 100);
        assert_eq!(sent(&mut s), vec![Command::Subscribe(ID.into())]);
        msg(&mut s, json!({"loadCompleted": {"mediaId": ID}}), 200);
        assert_eq!(sent(&mut s), vec![Command::Play(ID.into())]);
        assert_eq!(s.state(), &State::Playing);
    }

    #[test]
    fn a_start_position_is_reached_by_a_seek_before_the_first_play() {
        let mut s = MediaSession::new("app");
        s.load("u", "w", 600_000, StartBy::Seek, &Value::Null, 0);
        s.take_commands();
        let gen = s.gen();
        s.heard(gen, Event::Loaded(Ok(ID.into())), 100);
        msg(&mut s, json!({"loadCompleted": {}}), 200);
        assert_eq!(sent(&mut s), vec![Command::Subscribe(ID.into()), Command::Seek(ID.into(), 600_000)]);
        assert_eq!(s.position(250), 600_000);
        msg(&mut s, json!({"seekDone": {}}), 900);
        assert_eq!(sent(&mut s), vec![Command::Play(ID.into())]);
        assert_eq!(s.info(900)["seek_ms"], json!([700]));
    }

    #[test]
    fn the_other_two_ways_to_start_at_a_position() {
        let mut after = MediaSession::new("app");
        after.load("u", "w", 5000, StartBy::After, &Value::Null, 0);
        let gen = after.gen();
        after.heard(gen, Event::Loaded(Ok(ID.into())), 100);
        msg(&mut after, json!({"loadCompleted": {}}), 200);
        msg(&mut after, json!({"currentTime": 40}), 400);
        assert_eq!(sent(&mut after)[2..], [Command::Play(ID.into()), Command::Seek(ID.into(), 5000)]);
        let mut option = MediaSession::new("app");
        option.load("u", "w", 5000, StartBy::Option, &Value::Null, 0);
        let Command::Load { payload, .. } = &sent(&mut option)[0] else { panic!() };
        assert_eq!(payload["payload"]["option"]["transmission"]["playTime"]["start"], 5000);
    }

    #[test]
    fn a_load_answered_after_a_newer_load_is_unloaded_and_never_taken_for_the_current_one() {
        let mut s = MediaSession::new("app");
        s.load("first", "w", 0, StartBy::Seek, &Value::Null, 0);
        let first = s.gen();
        s.load("second", "w", 0, StartBy::Seek, &Value::Null, 10);
        s.take_commands();
        s.heard(first, Event::Loaded(Ok("_old".into())), 50);
        assert_eq!(sent(&mut s), vec![Command::Unload("_old".into())]);
        assert_eq!(s.media_id(), None);
        assert_eq!(s.state(), &State::Loading);
        let second = s.gen();
        s.heard(second, Event::Loaded(Ok(ID.into())), 60);
        assert_eq!(s.media_id(), Some(ID));
    }

    #[test]
    fn messages_from_an_older_load_or_another_pipeline_are_ignored() {
        let mut s = playing(0);
        let old = s.gen();
        s.load("next", "w", 0, StartBy::Seek, &Value::Null, 1000);
        s.heard(old, Event::Message(json!({"endOfStream": {}})), 1100);
        s.heard(old, Event::Message(json!({"error": {"errorCode": 1}})), 1100);
        assert_eq!(s.state(), &State::Loading);
        let mut t = playing(0);
        msg(&mut t, json!({"endOfStream": {"mediaId": "_someone_else"}}), 500);
        msg(&mut t, json!({"mediaId": "_someone_else", "paused": {}}), 500);
        assert_eq!(t.state(), &State::Playing);
    }

    #[test]
    fn every_way_out_unloads_once_and_nothing_is_heard_after() {
        let mut s = playing(0);
        assert_eq!(s.unload(), Some(ID.into()));
        assert_eq!(sent(&mut s), vec![Command::Unsubscribe, Command::Unload(ID.into())]);
        assert_eq!(s.unload(), None);
        assert!(sent(&mut s).is_empty());
        let gen = s.gen();
        s.heard(gen.wrapping_sub(1), Event::Message(json!({"currentTime": 9000})), 600);
        assert_eq!(s.state(), &State::Idle);
        let mut next = playing(0);
        next.load("b", "w", 0, StartBy::Seek, &Value::Null, 700);
        let out = sent(&mut next);
        assert_eq!(out[..2], [Command::Unsubscribe, Command::Unload(ID.into())]);
        assert!(matches!(out[2], Command::Load { .. }));
    }

    #[test]
    fn a_load_still_on_its_way_at_unload_is_unloaded_when_it_answers() {
        let mut s = MediaSession::new("app");
        s.load("a", "w", 0, StartBy::Seek, &Value::Null, 0);
        let gen = s.gen();
        s.take_commands();
        assert_eq!(s.unload(), None);
        s.heard(gen, Event::Loaded(Ok("_late".into())), 300);
        assert_eq!(sent(&mut s), vec![Command::Unload("_late".into())]);
    }

    #[test]
    fn the_time_runs_smoothly_between_ticks_and_stops_if_they_stop() {
        let mut s = playing(0);
        msg(&mut s, json!({"currentTime": 1000}), 1000);
        assert_eq!(s.position(1000), 1000);
        assert_eq!(s.position(1100), 1100);
        msg(&mut s, json!({"currentTime": 1200}), 1200);
        assert_eq!(s.position(1290), 1290);
        assert_eq!(s.position(1200 + MAX_RUN_MS + 5000), 1200 + MAX_RUN_MS as u64);
    }

    #[test]
    fn a_late_tick_never_moves_the_time_back_but_a_real_jump_back_does() {
        let mut s = playing(0);
        msg(&mut s, json!({"currentTime": {"currentTime": 10_000}}), 1000);
        assert_eq!(s.position(1180), 10_180);
        msg(&mut s, json!({"currentTime": 10_100}), 1200);
        assert_eq!(s.position(1200), 10_180);
        assert_eq!(s.position(1300), 10_200);
        msg(&mut s, json!({"currentTime": 4000}), 1400);
        assert_eq!(s.position(1400), 4000);
    }

    #[test]
    fn a_seek_shows_its_target_until_it_lands_and_jumps_add_up() {
        let mut s = playing(0);
        msg(&mut s, json!({"currentTime": 60_000}), 1000);
        s.seek_by(10_000, 1000);
        s.seek_by(10_000, 1100);
        assert_eq!(sent(&mut s), vec![Command::Seek(ID.into(), 70_000), Command::Seek(ID.into(), 80_000)]);
        msg(&mut s, json!({"currentTime": 60_400}), 1200);
        assert_eq!(s.position(1200), 80_000);
        msg(&mut s, json!({"seekDone": {}}), 1500);
        msg(&mut s, json!({"currentTime": 60_600}), 1600);
        assert_eq!(s.position(1600), 80_000);
        msg(&mut s, json!({"currentTime": 80_100}), 1700);
        assert_eq!(s.position(1750), 80_150);
    }

    #[test]
    fn a_seek_with_no_seek_done_ends_on_a_tick_near_its_target_or_gives_up() {
        let mut s = playing(0);
        s.seek_to(300_000, 1000);
        msg(&mut s, json!({"currentTime": 300_500}), 1400);
        assert_eq!(s.info(1400)["seeking_to"], Value::Null);
        assert_eq!(s.position(1400), 300_500);
        s.seek_to(10_000, 2000);
        s.tick(2000 + SEEK_GIVE_UP_MS);
        assert_eq!(s.info(5000)["seeking_to"], Value::Null);
    }

    #[test]
    fn pause_holds_the_time_and_play_runs_it_on() {
        let mut s = playing(0);
        msg(&mut s, json!({"currentTime": 2000}), 1000);
        s.pause(1150);
        assert_eq!(sent(&mut s), vec![Command::Pause(ID.into())]);
        assert_eq!(s.position(5000), 2150);
        msg(&mut s, json!({"paused": {}}), 1200);
        assert_eq!(s.position(9000), 2150);
        s.toggle(10_000);
        assert_eq!(sent(&mut s), vec![Command::Play(ID.into())]);
        assert_eq!(s.position(10_100), 2250);
    }

    #[test]
    fn the_source_info_gives_the_length_and_the_tracks_and_the_end_and_errors_are_states() {
        let mut s = playing(0);
        msg(&mut s, json!({"sourceInfo": {"container": "mkv", "programInfo": [{"duration": 7_666_000, "numAudioTracks": 3, "subtitleTrackInfo": [{}, {}]}]}}), 500);
        assert_eq!(s.duration(), Some(7_666_000));
        assert_eq!(s.info(500)["audio_tracks"], 3);
        assert_eq!(s.info(500)["text_tracks"], 2);
        msg(&mut s, json!({"endOfStream": {}}), 600);
        assert_eq!(s.state(), &State::Ended);
        assert_eq!(s.position(700), 7_666_000);
        let mut f = playing(0);
        msg(&mut f, json!({"error": {"errorCode": 7, "errorText": "no decoder"}}), 500);
        assert_eq!(f.state(), &State::Failed("no decoder".into()));
        let mut l = MediaSession::new("app");
        l.load("a", "w", 0, StartBy::Seek, &Value::Null, 0);
        let gen = l.gen();
        l.heard(gen, Event::Loaded(Err("Not permitted".into())), 50);
        assert_eq!(l.state(), &State::Failed("Not permitted".into()));
    }

    #[test]
    fn with_no_load_completed_it_plays_anyway_after_a_while() {
        let mut s = MediaSession::new("app");
        s.load("a", "w", 0, StartBy::Seek, &Value::Null, 0);
        let gen = s.gen();
        s.heard(gen, Event::Loaded(Ok(ID.into())), 100);
        s.take_commands();
        s.tick(100 + LOAD_COMPLETED_WAIT_MS - 1);
        assert!(s.take_commands().is_empty());
        s.tick(100 + LOAD_COMPLETED_WAIT_MS);
        assert_eq!(sent(&mut s), vec![Command::Play(ID.into())]);
    }

    #[test]
    fn the_first_time_is_measured_from_the_load() {
        let mut s = playing(0);
        msg(&mut s, json!({"currentTime": 0}), 900);
        msg(&mut s, json!({"currentTime": 200}), 2400);
        assert_eq!(s.first_time_ms(), Some(2400));
    }

    #[test]
    fn keys_in_a_url_never_show() {
        assert_eq!(redacted("http://h/Videos/1/stream?static=true&api_key=abc123&x=1"), "http://h/Videos/1/stream?static=true&api_key=…&x=1");
        assert_eq!(redacted("http://h/master.m3u8?api_key=abc"), "http://h/master.m3u8?api_key=…");
        assert_eq!(redacted("http://h/a.mkv"), "http://h/a.mkv");
    }
}
