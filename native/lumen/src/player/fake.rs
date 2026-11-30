//! A stand-in for the TV's media service that plays on a clock, so the player can be tested and pictured on the NAS with no
//! video. `play fake:<minutes>` uses it on the TV too. It answers as spike 5 saw the real one answer.

use super::media::{Command, Event, Media, TICK_MS};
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
                    let info = json!({"sourceInfo": {"container": "fake", "duration": length, "programInfo": [{"numAudioTracks": 2, "numSubtitleTracks": 2}]}});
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
