//! The player: one title full screen on the TV's media service, under a window cleared to alpha 0, with the bar drawn over it.
//! Lot 0 (the spike) and the start of P1 in docs/plans/native-films.md. On dev builds `{"view":"player-probe"}` opens it empty, and
//! `tools/tv/nctl.mjs play <url> [startMs]` loads a title into it.

pub mod bar;
pub mod fake;
pub mod luna;
pub mod media;

#[cfg(feature = "dev")]
use crate::control::{said, Answer};
use crate::ffi::*;
use crate::home::Key;
use crate::{clock, note, ticks, App, APP_ID};
use media::{Media, MediaSession, StartBy, State};
use serde_json::{json, Value};

/// a Left or Right press jumps this far; presses add up and the seek goes once they stop
const JUMP_MS: i64 = 10_000;
const FAST_JUMP_MS: i64 = 30_000;
const JUMP_SETTLE_MS: u32 = 700;
const BAR_MS: u32 = 5000;
const BAR_FADE_MS: u32 = 300;
const KEYS_KEPT: usize = 24;
const UNLOAD_SEND_MS: u64 = 400;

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

struct Jump {
    delta: i64,
    last: u32,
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
    pub fn new(probe: bool) -> Player {
        Player {
            session: MediaSession::new(APP_ID),
            media: Box::new(fake::FakeMedia::new()),
            title: String::new(),
            probe,
            bar_until: 0,
            bar_pinned: false,
            jump: None,
            keys: Vec::new(),
        }
    }

    fn flush(&mut self, now: u32) {
        for (gen, command) in self.session.take_commands() {
            self.media.send(gen, &command, now);
        }
    }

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
        let heard = self.media.heard(now);
        let changed = !heard.is_empty();
        for (gen, event) in heard {
            self.session.heard(gen, event, now);
        }
        self.session.tick(now);
        if let Some(jump) = self.jump.as_ref().filter(|j| now.wrapping_sub(j.last) >= JUMP_SETTLE_MS) {
            let delta = jump.delta;
            self.jump = None;
            self.session.seek_by(delta, now);
            self.show_bar(now);
        }
        self.flush(now);
        changed
    }

    fn show_bar(&mut self, now: u32) {
        self.bar_until = now.wrapping_add(BAR_MS);
    }

    fn bar_alpha(&self, now: u32) -> f32 {
        let held = self.bar_pinned || self.jump.is_some() || !matches!(self.session.state(), State::Playing);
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

    pub fn key(&mut self, key: Key, now: u32) -> Outcome {
        match key {
            Key::Back => return Outcome::Exit,
            Key::Ok => {
                self.session.toggle(now);
                self.flush(now);
            }
            Key::Left => self.jump_by(-JUMP_MS, now),
            Key::Right => self.jump_by(JUMP_MS, now),
            Key::Up | Key::Down | Key::Digit(_) => {}
        }
        self.show_bar(now);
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
        match acts? {
            "play" => self.session.play(now),
            "pause" => self.session.pause(now),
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
        fading || matches!(self.session.state(), State::Loading | State::Loaded) || self.session.buffering()
    }

    pub fn wait_ms(&self, now: u32) -> Option<u32> {
        let mut waits = vec![self.media.wait_ms(now), self.session.wait_ms(now)];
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
            (State::Playing | State::Paused, Some(length)) => Some(bar::ends_text(&clock::local(unix_now + length.saturating_sub(position) / 1000))),
            _ => None,
        };
        let probe = self.probe.then(|| self.probe_line(now));
        let failed = match &state {
            State::Failed(why) => Some(why.as_str()),
            _ => None,
        };
        let view = bar::View {
            title: &self.title,
            position_ms: position,
            duration_ms: duration,
            ends,
            bar: self.bar_alpha(now),
            paused: state == State::Paused,
            loading: matches!(state, State::Loading | State::Loaded) || self.session.buffering(),
            failed,
            jump: self.jump.as_ref().map(|j| bar::jump_text(j.delta)),
            probe,
            fake_picture: self.media.name() == "fake",
        };
        bar::draw(d, &view, now);
    }

    #[cfg_attr(not(feature = "dev"), allow(dead_code))]
    pub fn info(&mut self, now: u32) -> Value {
        let mut info = self.session.info(now);
        info["media"] = json!(self.media.name());
        info["title"] = json!(self.title);
        info["keys"] = json!(self.keys);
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
            self.player = Some(Player::new(probe));
            self.draw.see_through = true;
            self.placed_video = None;
            note!("player: open{}", if probe { " (probe)" } else { "" });
        }
        self.redraw = true;
    }

    pub fn open_player_probe(&mut self) {
        self.ensure_player(true);
    }

    pub fn player_load(&mut self, asked: &PlayAsked) -> Result<Value, String> {
        self.ensure_player(cfg!(feature = "dev"));
        let window = if fake_wanted(&asked.uri) { String::new() } else { self.full_screen_video_window() };
        if !fake_wanted(&asked.uri) && window.is_empty() {
            return Err("the window could not be exported for video".into());
        }
        let now = ticks();
        let Some(player) = self.player.as_mut() else { return Err("no player".into()) };
        player.load(asked, &window, now);
        Ok(json!({"gen": player.session.gen(), "media": player.media.name(), "window": window, "start_ms": asked.start_ms, "start_by": format!("{:?}", asked.start_by)}))
    }

    /// Closes the player and unloads its title. Answers the pipeline let go, if there was one.
    pub fn close_player(&mut self) -> Option<String> {
        let mut player = self.player.take()?;
        let id = player.unload(ticks());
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
        }
    }

    /// a key with no Lumen key: the player's if it is open
    pub fn player_media_key(&mut self, sym: i32, scancode: std::ffi::c_int) -> bool {
        let Some(player) = self.player.as_mut() else { return false };
        self.redraw = true;
        if player.media_key(sym, scancode, ticks()) == Some(Outcome::Exit) {
            self.close_player();
        }
        true
    }

    pub fn player_tick(&mut self, now: u32) {
        let Some(player) = self.player.as_mut() else { return };
        if player.tick(now) {
            self.redraw = true;
        }
        let ended = *player.state() == State::Ended && !player.probe;
        self.touched_at = now;
        if ended {
            self.close_player();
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
    }

    /// `host-shot.sh <out.png> player [probe] [ok|left|right…]`: a fake title 37 minutes in, the bar up
    pub fn open_player_for_shot(&mut self, probe: bool) {
        self.ensure_player(probe);
        let Some(player) = self.player.as_mut() else { return };
        player.probe = probe;
        let asked = PlayAsked { uri: "fake:118".into(), start_ms: 2_232_000, start_by: StartBy::Seek, extra: Value::Null, title: "Dune : Deuxième partie".into() };
        player.load(&asked, "", 0);
        for now in (0..=1500).step_by(20) {
            player.tick(now);
        }
        player.bar_pinned = true;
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
}
