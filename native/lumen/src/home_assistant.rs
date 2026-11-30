//! Home Assistant in Control Center: the living-room plugs, the speaker and the air, as the web Lumen shows them
//! (`app/src/lib/home.ts`). The picks server (Ciné Pierro's `lumen-recos`) keeps the Home Assistant token and relays these few calls,
//! so the TV only needs that server's address. The web Lumen writes it to `/var/lib/homehook/recos-server.json` (`{"url": "http://…"}`,
//! no token: the server lets the TV's own address in), copied here into the store when Control Center may open.
//! With no address, or a server without Home Assistant (it answers 503), there is no Home row.
//!
//! Every call runs on a thread of its own, never on the drawing thread. Each change shows at once, then the state the server sends back.
//! Off the TV nothing is ever sent: the answers come from `LUMEN_FIXTURES/home.json`, a fake server that makes the changes asked of it.

use crate::i18n::t;
use crate::{root, store, util};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

pub const SERVER_FILE: &str = "recos-server.json";
const ON_TV: bool = cfg!(feature = "webos");
const FAKE_SERVER: &str = "home.json";
/// a run of Left/Right on the speaker's bar sends only its last level, this long after
const VOLUME_DELAY_MS: u64 = 300;
pub const VOLUME_STEP: i32 = 2;

#[derive(Clone, PartialEq, Debug)]
pub struct Speaker {
    pub name: String,
    pub state: String,
    pub volume: i32,
    pub title: Option<String>,
    pub artist: Option<String>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Air {
    pub kind: String,
    pub value: String,
    pub unit: String,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Home {
    /// the plugs the living-room remote drives, and how many of them are on
    pub plugs: (u32, u32),
    pub speaker: Option<Speaker>,
    pub air: Vec<Air>,
}

impl Home {
    pub fn playing(&self) -> bool {
        self.speaker.as_ref().is_some_and(|s| s.state == "playing")
    }
}

#[derive(Default)]
struct State {
    server: Option<String>,
    /// the server's last answer
    answer: Option<Home>,
    /// what Control Center shows: the answer, with the changes made since
    shown: Option<Home>,
}

static STATE: Mutex<State> = Mutex::new(State { server: None, answer: None, shown: None });
/// bumped by every change, so a read started before one does not undo it when it lands
static CHANGES: AtomicU64 = AtomicU64::new(0);
static VOLUME_WAITING: Mutex<Option<(u64, i32)>> = Mutex::new(None);
static VOLUME_TURN: AtomicU64 = AtomicU64::new(0);

/// The address in the shared file, when it is one the web Lumen would keep (`lib/recos.ts`: http(s), a host, a port, no path).
pub fn server_from(text: &str) -> Option<String> {
    let v: Value = serde_json::from_str(text).ok()?;
    let url = v["url"].as_str()?.trim_end_matches('/');
    let rest = url.strip_prefix("http://").or_else(|| url.strip_prefix("https://"))?;
    let (host, port) = rest.split_once(':').unwrap_or((rest, ""));
    let host_ok = !host.is_empty() && host.len() <= 253 && host.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-');
    let port_ok = rest.find(':').is_none() || (!port.is_empty() && port.len() <= 5 && port.bytes().all(|b| b.is_ascii_digit()));
    (host_ok && port_ok).then(|| url.to_string())
}

/// The server's answer to GET /home (and to each change).
pub fn parse(bytes: &[u8]) -> Option<Home> {
    let v: Value = serde_json::from_slice(bytes).ok()?;
    let plugs = &v["plugs"];
    let (count, on) = (plugs["count"].as_u64()? as u32, plugs["on"].as_u64()? as u32);
    let text = |x: &Value| x.as_str().map(String::from);
    let speaker = v["speaker"].as_object().map(|s| Speaker {
        name: s.get("name").and_then(Value::as_str).unwrap_or("Speaker").to_string(),
        state: s.get("state").and_then(Value::as_str).unwrap_or("").to_string(),
        volume: s.get("volume").and_then(Value::as_f64).map_or(0, |n| n.round().clamp(0.0, 100.0) as i32),
        title: s.get("title").and_then(text).filter(|t| !t.is_empty()),
        artist: s.get("artist").and_then(text).filter(|t| !t.is_empty()),
    });
    let air = v["air"].as_array().map_or(Vec::new(), |list| {
        list.iter()
            .filter_map(|a| Some(Air { kind: a["kind"].as_str().unwrap_or("").into(), value: a["value"].as_str()?.into(), unit: a["unit"].as_str().unwrap_or("").into() }))
            .collect()
    });
    Some(Home { plugs: (count, on.min(count)), speaker, air })
}

/// The air as one line, as the web Lumen writes it: "21.5° · 42 % · CO₂ 482 ppm · PM2.5 8".
pub fn air_line(air: &[Air]) -> String {
    let n = |v: &str, digits: i32| match v.parse::<f64>() {
        Ok(x) => {
            let k = 10f64.powi(digits);
            let r = (x * k).round() / k;
            let shown = if r == r.trunc() { format!("{}", r as i64) } else { format!("{r}") };
            if crate::i18n::french() { shown.replace('.', ",") } else { shown }
        }
        Err(_) => v.to_string(),
    };
    air.iter()
        .map(|a| match a.kind.as_str() {
            "temperature" => format!("{}°", n(&a.value, 1)),
            "humidity" => format!("{} %", n(&a.value, 0)),
            "carbon_dioxide" => format!("CO₂ {} ppm", n(&a.value, 0)),
            "pm25" => format!("PM2.5 {}", n(&a.value, 0)),
            _ => format!("{} {}", n(&a.value, 1), a.unit).trim().to_string(),
        })
        .collect::<Vec<_>>()
        .join(" · ")
}

/// What Control Center shows now, or None for no Home row.
pub fn shown() -> Option<Home> {
    STATE.lock().ok().and_then(|s| s.shown.clone())
}

fn server() -> Option<String> {
    STATE.lock().ok().and_then(|s| s.server.clone())
}

fn change_shown(change: impl FnOnce(&mut Home)) {
    CHANGES.fetch_add(1, Ordering::SeqCst);
    if let Ok(mut s) = STATE.lock() {
        if let Some(h) = s.shown.as_mut() {
            change(h);
        }
    }
    crate::wake();
}

/// A server's answer. `keep_volume` keeps the level shown, as the server often reads the speaker before it reports the new level.
fn answered(read: Result<Home, String>, read_from: Option<u64>, keep_volume: bool) {
    let failed = if let Ok(mut s) = STATE.lock() {
        match read {
            _ if read_from.is_some_and(|from| from != CHANGES.load(Ordering::SeqCst)) => false,
            Ok(mut h) => {
                if keep_volume {
                    if let (Some(sp), Some(was)) = (h.speaker.as_mut(), s.shown.as_ref().and_then(|w| w.speaker.as_ref())) {
                        sp.volume = was.volume;
                    }
                }
                s.answer = Some(h.clone());
                s.shown = Some(h);
                false
            }
            // a server without Home Assistant: no Home row
            Err(why) if why == "status 503" => {
                s.answer = None;
                s.shown = None;
                false
            }
            Err(_) => {
                s.shown = s.answer.clone();
                read_from.is_none()
            }
        }
    } else {
        false
    };
    if failed {
        crate::toast(t("Couldn't reach Home Assistant").to_string(), true);
    }
    crate::wake();
}

/// One call to the server, or to the fake one off the TV.
fn call(base: &str, path: &str, body: Option<Value>) -> Result<Home, String> {
    if !ON_TV {
        return fake_call(path, body.as_ref());
    }
    let body = body.map(|b| b.to_string());
    util::http_request(&format!("{base}{path}"), None, body.as_deref()).and_then(|bytes| parse(&bytes).ok_or_else(|| "not Home Assistant's state".to_string()))
}

fn fake_call(path: &str, body: Option<&Value>) -> Result<Home, String> {
    let dir = std::env::var("LUMEN_FIXTURES").map_err(|_| "not on a TV".to_string())?;
    let text = std::fs::read(format!("{dir}/{FAKE_SERVER}")).map_err(|_| "status 503".to_string())?;
    let home = parse(&text).ok_or("not Home Assistant's state")?;
    Ok(match body {
        Some(change) => fake_change(home, path, change),
        None => home,
    })
}

/// What the server does with a change (cine-pierro `server/src/home.ts`), for the fake server.
fn fake_change(mut home: Home, path: &str, change: &Value) -> Home {
    match (path, change["on"].as_bool(), change["play"].as_bool(), change["volume"].as_i64()) {
        ("/home/plugs", Some(on), _, _) => home.plugs.1 = if on { home.plugs.0 } else { 0 },
        ("/home/speaker", _, Some(play), _) => {
            if let Some(sp) = home.speaker.as_mut() {
                sp.state = if play { "playing" } else { "paused" }.into();
            }
        }
        ("/home/speaker", _, _, Some(level)) => {
            if let Some(sp) = home.speaker.as_mut() {
                sp.volume = level.clamp(0, 100) as i32;
            }
        }
        _ => {}
    }
    home
}

fn read_now(base: Option<String>) {
    let Some(base) = base else {
        if let Ok(mut s) = STATE.lock() {
            *s = State::default();
        }
        return crate::wake();
    };
    let from = CHANGES.load(Ordering::SeqCst);
    std::thread::spawn(move || answered(call(&base, "/home", None), Some(from), false));
}

/// Reads the server's address the web Lumen shared, then Home Assistant's state. Called when Control Center opens, and on a return.
pub fn refresh() {
    let fresh = |copied: bool| {
        let base = store::read(SERVER_FILE).and_then(|t| server_from(&t));
        if let Ok(mut s) = STATE.lock() {
            // the copy fails off the TV, and when the web Lumen never shared an address: the store keeps what it had
            if copied || s.server.is_none() {
                s.server = base.clone();
            }
        }
        read_now(server());
    };
    if ON_TV {
        root::copy_shared_file(SERVER_FILE, store::dir(), move |copied| fresh(copied.is_ok()));
    } else {
        fresh(false);
    }
}

fn change(path: &'static str, body: Value, keep_volume: bool) {
    let Some(base) = server() else { return };
    std::thread::spawn(move || answered(call(&base, path, Some(body)), None, keep_volume));
}

/// As the remote's buttons: any plug on turns them all off, else all on.
pub fn toggle_plugs() {
    let Some(h) = shown() else { return };
    let on = h.plugs.1 == 0;
    change_shown(|h| h.plugs.1 = if on { h.plugs.0 } else { 0 });
    change("/home/plugs", json!({ "on": on }), false);
}

pub fn toggle_play() {
    let Some(h) = shown().filter(|h| h.speaker.is_some()) else { return };
    let play = !h.playing();
    change_shown(|h| {
        if let Some(sp) = h.speaker.as_mut() {
            sp.state = if play { "playing" } else { "paused" }.into();
        }
    });
    change("/home/speaker", json!({ "play": play }), false);
}

/// The speaker's volume moved by `by`: shown at once, sent once the presses stop.
pub fn nudge_volume(by: i32) {
    let Some(level) = shown().and_then(|h| h.speaker.map(|s| (s.volume + by).clamp(0, 100))) else { return };
    change_shown(|h| {
        if let Some(sp) = h.speaker.as_mut() {
            sp.volume = level;
        }
    });
    let turn = VOLUME_TURN.fetch_add(1, Ordering::SeqCst) + 1;
    if let Ok(mut waiting) = VOLUME_WAITING.lock() {
        *waiting = Some((turn, level));
    }
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(VOLUME_DELAY_MS));
        send_waiting_volume(Some(turn));
    });
}

/// Sends the level waiting, if it is still the last one asked (or any, when Control Center closes).
pub fn send_waiting_volume(only: Option<u64>) {
    let level = VOLUME_WAITING.lock().ok().and_then(|mut waiting| match *waiting {
        Some((turn, level)) if only.is_none_or(|o| o == turn) => {
            *waiting = None;
            Some(level)
        }
        _ => None,
    });
    if let Some(level) = level {
        change("/home/speaker", json!({ "volume": level }), true);
    }
}

#[cfg(test)]
pub fn stand_in(home: Option<Home>) {
    if let Ok(mut s) = STATE.lock() {
        s.answer = home.clone();
        s.shown = home;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> Vec<u8> {
        std::fs::read(format!("{}/fixtures/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
    }

    #[test]
    fn the_shared_address_is_taken_only_when_it_is_one_the_web_lumen_keeps() {
        let shared = String::from_utf8(fixture(SERVER_FILE)).unwrap();
        assert_eq!(server_from(&shared).as_deref(), Some("http://picks.example:8787"));
        assert_eq!(server_from(r#"{"url":"https://picks.example/"}"#).as_deref(), Some("https://picks.example"));
        assert_eq!(server_from(r#"{"url":""}"#), None, "the web Lumen writes an empty address when the server is cleared");
        assert_eq!(server_from(r#"{"url":"http://picks.example:8787/home"}"#), None);
        assert_eq!(server_from(r#"{"url":"http://picks.example:"}"#), None);
        assert_eq!(server_from(r#"{"url":"ftp://picks.example"}"#), None);
        assert_eq!(server_from(r#"{"url":"http://a b"}"#), None);
        assert_eq!(server_from("not json"), None);
    }

    #[test]
    fn the_servers_state_reads_as_the_web_lumen_reads_it() {
        let h = parse(&fixture(FAKE_SERVER)).unwrap();
        assert_eq!(h.plugs, (4, 0));
        let sp = h.speaker.as_ref().unwrap();
        assert_eq!((sp.name.as_str(), sp.volume, h.playing()), ("Living room", 24, false));
        assert_eq!(air_line(&h.air), "21.5° · 42 % · CO₂ 482 ppm · PM2.5 8");
        let no_speaker = parse(br#"{"plugs":{"count":2,"on":5},"speaker":null,"air":[]}"#).unwrap();
        assert_eq!((no_speaker.plugs, no_speaker.speaker, air_line(&no_speaker.air)), ((2, 2), None, String::new()));
        assert_eq!(parse(br#"{"error":"HA_URL and HA_TOKEN are not set"}"#), None);
    }

    #[test]
    fn the_air_line_rounds_as_the_web_lumen_does() {
        let a = |kind: &str, value: &str, unit: &str| Air { kind: kind.into(), value: value.into(), unit: unit.into() };
        assert_eq!(air_line(&[a("temperature", "21.04", "°C"), a("humidity", "41.6", "%")]), "21° · 42 %");
        assert_eq!(air_line(&[a("pressure", "1013.26", "hPa"), a("", "on", "")]), "1013.3 hPa · on");
    }

    #[test]
    fn the_fake_server_makes_the_changes_the_real_one_makes() {
        let h = parse(&fixture(FAKE_SERVER)).unwrap();
        assert_eq!(fake_change(h.clone(), "/home/plugs", &json!({"on": true})).plugs, (4, 4));
        assert!(fake_change(h.clone(), "/home/speaker", &json!({"play": true})).playing());
        assert_eq!(fake_change(h.clone(), "/home/speaker", &json!({"volume": 140})).speaker.unwrap().volume, 100);
        assert_eq!(fake_change(h.clone(), "/home/nothing", &json!({"on": true})), h);
    }

    #[test]
    fn a_server_without_home_assistant_takes_the_row_away_and_a_failed_change_goes_back_to_the_last_answer() {
        assert!(!ON_TV, "the tests never call a server");
        let h = parse(&fixture(FAKE_SERVER)).unwrap();
        stand_in(Some(h.clone()));
        change_shown(|h| h.plugs.1 = 4);
        assert_eq!(shown().map(|h| h.plugs), Some((4, 4)));
        let from = CHANGES.load(Ordering::SeqCst);
        change_shown(|h| h.plugs.1 = 1);
        answered(Ok(h.clone()), Some(from), false);
        assert_eq!(shown().map(|h| h.plugs), Some((4, 1)), "a read started before a change does not undo it");
        answered(Err("status 502".into()), Some(CHANGES.load(Ordering::SeqCst)), false);
        assert_eq!(shown(), Some(h.clone()));
        answered(Err("status 503".into()), Some(CHANGES.load(Ordering::SeqCst)), false);
        assert_eq!(shown(), None);
    }
}
