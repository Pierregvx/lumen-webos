// Settings > Films & series in Lumen Native (docs/plans/native-films.md, lot N1): the Jellyfin address, Quick Connect, sign out, where a
// title plays and where Films & series opens (I1), the most the player asks of the server, the For you row, and each installed plugin's switch and own rows (Ciné Pierro's
// server address and pairing), drawn from its `settings()` as the web's app/src/plugins/settings.ts draws them.
//
// Where things are kept:
// - the sign-in, the typed address and Lumen Native's device id: the store's `jellyfin.json` (jellyfin.rs says the shape and how it
//   stands with the web Lumen's sign-in);
// - Open Films & series in, Play in and the bitrate: the store's `films.json`, Lumen Native's alone (the web Lumen rewrites the shared settings with only the keys
//   it knows, so a native key there would not last);
// - For you: the shared settings' `aiRow`, the web Lumen's own key, so both apps show the same;
// - the plugin switches: the store's `plugins.json` (plugins.rs), the plugins' own values in their storage.
//
// settings_options.rs calls `push_rows` (the one hook) and settings_screen.rs hands OK, a typed text and a pick to `activate`, `typed` and
// `chosen` before its own. Network calls (Quick Connect, sign out, a plugin's `set`) run on a thread or the plugin's worker, never here.

use crate::i18n::{t, tn, ts};
use crate::jellyfin;
use crate::plugins::{self, Registry};
use crate::settings_options::{Group, Kind, Opt};
use lumen_plugin_api::{Context, Jellyfin, SettingKind};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

pub const PREFS_FILE: &str = "films.json";
pub const ADDRESS: &str = "jf-url";
pub const QUICK: &str = "jf-quick";
pub const SIGN_OUT: &str = "jf-signout";
pub const PLAY_IN: &str = "films-play-in";
pub const FILMS_IN: &str = "films-open-in";
pub const BITRATE: &str = "films-bitrate";
pub const FOR_YOU: &str = "films-for-you";
const PLUGIN: &str = "plugin:";
const PLACEHOLDER: &str = "http://192.0.2.20:8096";
/// how often Jellyfin is asked whether the code was typed, and for how long (as the web's QUICK_EVERY_MS and QUICK_FOR_MS)
const QUICK_EVERY: Duration = Duration::from_secs(2);
const QUICK_FOR: Duration = Duration::from_secs(180);
/// the bitrates offered, in bits per second; none: as the server sees fit
const BITRATES: [Option<u64>; 6] = [None, Some(120_000_000), Some(80_000_000), Some(40_000_000), Some(20_000_000), Some(10_000_000)];

/// What OK, a typed text or a pick did, for settings_screen.rs.
#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    Stay,
    Toast(String, bool),
    /// keys of the shared settings to change
    Config(Vec<(String, Value)>),
}

// ---------- Open Films & series in, Play in and the bitrate (films.json) ----------

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Prefs {
    /// play in Lumen Native's own player; false: the web Lumen's (the default until the native player is verified)
    pub play_native: bool,
    /// the Films & series tile, « Ce soir ? » and the Films launches open Lumen Native's own screens; false: the web Lumen's (lot I1)
    pub films_native: bool,
    pub max_bitrate: Option<u64>,
}

impl Prefs {
    pub fn parse(text: Option<&str>) -> Prefs {
        let v: Value = text.and_then(|t| serde_json::from_str(t).ok()).unwrap_or(Value::Null);
        Prefs { play_native: v["playIn"].as_str() == Some("native"), films_native: v["filmsIn"].as_str() == Some("native"), max_bitrate: v["maxBitrate"].as_u64().filter(|b| BITRATES.contains(&Some(*b))) }
    }

    pub fn text(&self) -> String {
        let place = |native: bool| if native { "native" } else { "web" };
        json!({"playIn": place(self.play_native), "filmsIn": place(self.films_native), "maxBitrate": self.max_bitrate}).to_string()
    }
}

pub fn prefs() -> Prefs {
    Prefs::parse(crate::store::read(PREFS_FILE).as_deref())
}

fn save_prefs(p: &Prefs) {
    if !crate::store::write(PREFS_FILE, p.text().as_bytes()) {
        crate::note!("films settings: not written");
    }
    bump();
}

/// Play in (and Open Films & series in, `films_native`): films/route.rs reads both from `prefs()` at each decision (I1).
#[allow(dead_code)]
pub fn plays_natively() -> bool {
    prefs().play_native
}

/// The most the player asks of the server, in bits per second (PlayAsk's `max_bitrate`).
#[allow(dead_code)]
pub fn max_bitrate() -> Option<u64> {
    prefs().max_bitrate
}

// ---------- Quick Connect ----------

#[derive(Clone, Debug, PartialEq)]
pub enum Quick {
    Idle,
    /// asking Jellyfin for a code
    Starting,
    /// the code to type in Jellyfin
    Code(String),
    Failed,
}

struct State {
    quick: Quick,
    /// a newer Quick Connect or a sign-out ends the one waiting
    ticket: u64,
}

fn state() -> &'static Mutex<State> {
    static STATE: OnceLock<Mutex<State>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(State { quick: Quick::Idle, ticket: 0 }))
}

static GENERATION: AtomicU64 = AtomicU64::new(0);

/// Changes when anything this page shows changed (a code came, a sign-in, a plugin's data): Settings builds its rows again.
pub fn generation() -> u64 {
    GENERATION.load(Ordering::SeqCst).wrapping_add(plugins::changes())
}

fn bump() {
    GENERATION.fetch_add(1, Ordering::SeqCst);
}

fn quick_now() -> Quick {
    state().lock().map(|s| s.quick.clone()).unwrap_or(Quick::Idle)
}

/// Sets the Quick Connect state if `ticket` is still the current one; false when a newer one took over.
fn set_quick(ticket: u64, quick: Quick) -> bool {
    let Ok(mut s) = state().lock() else { return false };
    if s.ticket != ticket {
        return false;
    }
    s.quick = quick;
    drop(s);
    bump();
    if cfg!(not(test)) {
        crate::wake();
    }
    true
}

fn new_ticket() -> u64 {
    let Ok(mut s) = state().lock() else { return 0 };
    s.ticket = s.ticket.wrapping_add(1);
    s.quick = Quick::Idle;
    s.ticket
}

/// A whole Quick Connect sign-in: asks for a code (given to `on_code`), then asks every `every` whether it was typed, until `until` or
/// until `go_on` says stop. Blocks: the caller runs it on its own thread.
pub fn quick_sign_in(cx: &Context, url: &str, device_id: &str, every: Duration, until: Duration, on_code: impl Fn(&str), go_on: impl Fn() -> bool) -> Result<Jellyfin, String> {
    let (code, secret) = jellyfin::quick_start(cx, url, device_id).map_err(|e| {
        if e.code.as_deref() == Some("network") {
            t("The server did not answer").to_string()
        } else {
            t("Quick Connect is off on this server, or it did not answer").to_string()
        }
    })?;
    on_code(&code);
    let end = Instant::now() + until;
    loop {
        std::thread::sleep(every);
        if !go_on() {
            return Err(String::new());
        }
        if Instant::now() > end {
            return Err(t("The Quick Connect code ran out").into());
        }
        match jellyfin::quick_check(cx, url, device_id, &secret) {
            Ok(Some(j)) => return Ok(j),
            Ok(None) => {}
            Err(e) if e.code.as_deref() == Some("not-found") => return Err(t("The Quick Connect code ran out").into()),
            // the network or the server stumbled: ask again next time
            Err(_) => {}
        }
    }
}

fn start_quick(address: &str) -> Answer {
    let Some(url) = jellyfin::clean_url(address) else { return Answer::Toast(t("Set the Jellyfin address first").into(), true) };
    let record = jellyfin::own_record();
    let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64) ^ std::process::id() as u64;
    let (device_id, record) = jellyfin::device_id_of(record, seed);
    jellyfin::write_own(&record);
    let ticket = new_ticket();
    set_quick(ticket, Quick::Starting);
    std::thread::spawn(move || {
        let cx = jellyfin::context();
        let on_code = |code: &str| {
            if set_quick(ticket, Quick::Code(code.to_string())) {
                crate::toast(ts("Quick Connect code %s: type it in Jellyfin, avatar > Quick Connect", code), false);
            }
        };
        let go_on = || state().lock().map(|s| s.ticket == ticket).unwrap_or(false);
        match quick_sign_in(&cx, &url, &device_id, QUICK_EVERY, QUICK_FOR, on_code, go_on) {
            Ok(j) => {
                if !go_on() {
                    return;
                }
                jellyfin::write_own(&jellyfin::with_sign_in(jellyfin::own_record(), &j));
                crate::note!("jellyfin: signed in from Lumen Native's settings");
                set_quick(ticket, Quick::Idle);
                crate::toast(t("Signed in to Jellyfin").into(), false);
            }
            Err(why) if why.is_empty() => {}
            Err(why) => {
                if set_quick(ticket, Quick::Failed) {
                    crate::toast(why, true);
                }
            }
        }
    });
    Answer::Stay
}

fn sign_out() -> Answer {
    new_ticket();
    let record = jellyfin::own_record();
    let own = jellyfin::chosen(Some(&record.to_string()), None);
    let shared = jellyfin::shared_sign_in();
    jellyfin::write_own(&jellyfin::with_sign_out(record, shared.as_ref()));
    bump();
    if let Some(j) = own {
        std::thread::spawn(move || {
            let _ = jellyfin::log_out(&jellyfin::context(), &j);
        });
    }
    crate::note!("jellyfin: signed out from Lumen Native's settings");
    Answer::Toast(t("Signed out of Jellyfin").into(), false)
}

// ---------- the rows ----------

/// What the page shows, gathered (the tests make their own).
pub struct Facts<'a> {
    /// Lumen Native's own sign-in
    pub own: Option<Jellyfin>,
    /// the sign-in in use (own, else the web Lumen's)
    pub signed: Option<Jellyfin>,
    pub address: String,
    pub quick: Quick,
    pub prefs: Prefs,
    pub registry: Option<&'a Registry>,
}

fn facts() -> Facts<'static> {
    let record = jellyfin::own_record();
    let own = jellyfin::chosen(Some(&record.to_string()), None);
    let signed = jellyfin::sign_in();
    let address = record["address"].as_str().or(record["url"].as_str()).map(str::to_string).or_else(|| signed.as_ref().map(|j| j.url.clone())).unwrap_or_default();
    Facts { own, signed, address, quick: quick_now(), prefs: prefs(), registry: plugins::registry() }
}

/// The hook settings_options.rs calls: this page's rows, in Group::Media.
pub fn push_rows(out: &mut Vec<Opt>, config: &Value) {
    out.extend(rows(config, &facts()));
}

/// A row id kept for the life of Lumen (settings rows hold `&'static str`); the plugins' few ids are made once each.
fn interned(s: String) -> &'static str {
    static SEEN: OnceLock<Mutex<HashSet<&'static str>>> = OnceLock::new();
    let mut seen = SEEN.get_or_init(|| Mutex::new(HashSet::new())).lock().unwrap_or_else(|e| e.into_inner());
    if let Some(known) = seen.get(s.as_str()) {
        return known;
    }
    let kept: &'static str = Box::leak(s.into_boxed_str());
    seen.insert(kept);
    kept
}

fn row(id: &'static str, label: &str, description: &str, value: String, kind: Kind) -> Opt {
    Opt { id, group: Group::Media, label: label.into(), description: description.into(), value, kind }
}

fn on_off(on: bool) -> String {
    (if on { t("On") } else { t("Off") }).to_string()
}

fn bitrate_label(b: Option<u64>) -> String {
    b.map_or_else(|| t("Auto").to_string(), |b| tn("{n} Mb/s", b / 1_000_000))
}

pub fn rows(config: &Value, f: &Facts) -> Vec<Opt> {
    let mut out = Vec::new();
    let shown = if f.address.is_empty() { t("Not set").to_string() } else { f.address.clone() };
    out.push(row(ADDRESS, t("Jellyfin address"), t("Your Jellyfin server as you would open it in a browser at home: scheme, address and port, for example http://192.0.2.20:8096."), shown, Kind::Text { value: f.address.clone(), placeholder: PLACEHOLDER }));

    let (label, description) = match (&f.own, &f.signed, &f.quick) {
        (_, _, Quick::Code(code)) => (t("Sign in with Quick Connect").to_string(), ts("Code %s: in Jellyfin on your phone, open your avatar > Quick Connect and type it. Lumen waits for it for 3 minutes.", code)),
        (Some(_), _, _) => ("Jellyfin".to_string(), t("Signed in. Your films and series in progress show on the home screen, and Films & series opens your library.").to_string()),
        (None, Some(_), _) => ("Jellyfin".to_string(), t("Signed in with the web Lumen's sign-in. OK signs Lumen Native in on its own with Quick Connect, so it keeps working when the web Lumen signs out.").to_string()),
        (None, None, _) => (t("Sign in with Quick Connect").to_string(), t("Shows a code. In Jellyfin on your phone, open your avatar > Quick Connect and type it: Lumen is then signed in, with no password typed on the TV.").to_string()),
    };
    let value = match (&f.quick, &f.signed) {
        (Quick::Code(code), _) => code.clone(),
        (Quick::Starting, _) => t("Testing").to_string(),
        (_, Some(_)) => t("Connected").to_string(),
        (Quick::Failed, None) => t("Failed").to_string(),
        (_, None) if f.address.is_empty() => t("Address first").to_string(),
        _ => t("Not connected").to_string(),
    };
    out.push(row(QUICK, &label, &description, value, Kind::Action));
    if f.signed.is_some() {
        let description = if f.own.is_some() {
            t("Lumen forgets its Jellyfin sign-in. The Resume row and the Films & series tile go until you sign in again.")
        } else {
            t("Lumen Native stops using the web Lumen's sign-in, until the web Lumen signs in again or you sign in here. The web Lumen stays signed in.")
        };
        out.push(row(SIGN_OUT, t("Sign out of Jellyfin"), description, String::new(), Kind::Action));
    }

    let places = vec![t("Web Lumen").to_string(), t("Lumen Native").to_string()];
    let at = usize::from(f.prefs.films_native);
    out.push(row(FILMS_IN, t("Open Films & series in"), t("Where the Films & series tile, « Ce soir ? » and the Films & series launches open. Web Lumen: its screens, as until now. Lumen Native: its own screens, still being checked on the TV."), places[at].clone(), Kind::List { labels: places.clone(), values: vec![json!("web"), json!("native")], at, picks: None }));
    let at = usize::from(f.prefs.play_native);
    out.push(row(PLAY_IN, t("Play in"), t("Where a title plays. Web Lumen: its player, as until now. Lumen Native: its own player, still being checked on the TV."), places[at].clone(), Kind::List { labels: places, values: vec![json!("web"), json!("native")], at, picks: None }));

    let labels: Vec<String> = BITRATES.iter().map(|b| bitrate_label(*b)).collect();
    let at = BITRATES.iter().position(|b| *b == f.prefs.max_bitrate).unwrap_or(0);
    out.push(row(BITRATE, t("Max bitrate"), t("The most the player asks of the server each second. Auto: the file as it is. Lower it if a film stops to load over Wi-Fi: the server then sends a lighter copy."), labels[at].clone(), Kind::List { labels, values: BITRATES.iter().map(|b| json!(b)).collect(), at, picks: None }));

    out.push(row(FOR_YOU, t("For you row"), t("Claude's picks at the top of Discover. Off: the row goes and Claude is not asked."), on_off(config["aiRow"].as_bool() != Some(false)), Kind::Switch));

    if let Some(registry) = f.registry {
        out.extend(plugin_rows(registry));
    }
    out
}

/// Each installed plugin's switch and, while it is on, its own rows: `plugin:<id>` and `plugin:<id>:<setting>`, as on the web.
pub fn plugin_rows(registry: &Registry) -> Vec<Opt> {
    let mut out = Vec::new();
    for p in registry.list() {
        let description = if p.set_aside { format!("{} {}", p.description, t("It failed several times and is set aside until Lumen restarts (the log says why).")) } else { p.description.to_string() };
        let value = if p.set_aside { t("Set aside").to_string() } else { on_off(p.on) };
        out.push(row(interned(format!("{PLUGIN}{}", p.id)), p.name, &description, value, Kind::Switch));
        if !p.on || p.set_aside {
            continue;
        }
        for s in registry.settings(p.id) {
            let id = interned(format!("{PLUGIN}{}:{}", p.id, s.id));
            let opt = match &s.kind {
                SettingKind::Text { placeholder, value, value_text, .. } => {
                    let shown = value_text.clone().filter(|v| !v.is_empty()).or_else(|| Some(value.clone()).filter(|v| !v.is_empty())).unwrap_or_else(|| t("Not set").to_string());
                    row(id, &s.label, &s.description, shown, Kind::Text { value: value.clone(), placeholder: interned(placeholder.clone().unwrap_or_default()) })
                }
                SettingKind::Toggle { value, .. } => row(id, &s.label, &s.description, on_off(*value), Kind::Switch),
                SettingKind::Action { value_text, .. } => row(id, &s.label, &s.description, value_text.clone().unwrap_or_default(), Kind::Action),
            };
            out.push(opt);
        }
    }
    out
}

// ---------- what OK, a text and a pick do ----------

/// OK on one of this page's rows (not its text and list rows, which Settings opens itself); none: not this page's.
pub fn activate(id: &str, config: &Value) -> Option<Answer> {
    match id {
        QUICK => {
            let f = facts();
            Some(match (&f.own, &f.quick) {
                (_, Quick::Starting | Quick::Code(_)) => Answer::Stay,
                (Some(_), _) => Answer::Toast(t("Signed in to Jellyfin").into(), false),
                _ if jellyfin::clean_url(&f.address).is_none() => Answer::Toast(t("Set the Jellyfin address first").into(), true),
                _ => start_quick(&f.address),
            })
        }
        SIGN_OUT => Some(sign_out()),
        FOR_YOU => Some(Answer::Config(vec![("aiRow".into(), json!(config["aiRow"].as_bool() == Some(false)))])),
        _ => {
            let registry = plugins::registry()?;
            plugin_activate(registry, id.strip_prefix(PLUGIN)?)
        }
    }
}

/// A plugin's switch, toggle or action. `rest` is the row id after `plugin:`.
pub fn plugin_activate(registry: &Registry, rest: &str) -> Option<Answer> {
    let (plugin, setting) = rest.split_once(':').map_or((rest, None), |(p, s)| (p, Some(s)));
    let listed = registry.list().into_iter().find(|p| p.id == plugin)?;
    let Some(setting) = setting else {
        if listed.set_aside {
            return Some(Answer::Toast(t("It failed several times and is set aside until Lumen restarts (the log says why).").into(), true));
        }
        registry.set_on(listed.id, !listed.on);
        bump();
        return Some(Answer::Stay);
    };
    let s = registry.settings(listed.id).into_iter().find(|s| s.id == setting)?;
    let what = format!("setting {}", s.id);
    match s.kind {
        SettingKind::Toggle { value, set } => registry.call(listed.id, &what, move |_, cx| Ok(set(cx, !value)), |_| after_plugin(None)),
        SettingKind::Action { run, .. } => registry.call(listed.id, &what, move |_, cx| Ok(run(cx)), |_| after_plugin(None)),
        SettingKind::Text { .. } => return None,
    }
    Some(Answer::Stay)
}

fn after_plugin(error: Option<String>) {
    bump();
    if cfg!(not(test)) {
        if let Some(why) = error {
            crate::toast(why, true);
        }
        crate::wake();
    }
}

/// A text saved on one of this page's text rows; none: not this page's.
pub fn typed(id: &str, value: &str) -> Option<Answer> {
    if id == ADDRESS {
        let value = value.trim();
        let cleaned = if value.is_empty() { Some(String::new()) } else { jellyfin::clean_url(value) };
        let Some(url) = cleaned else { return Some(Answer::Toast(t("The address should look like http://192.0.2.20:8096, with no path").into(), true)) };
        let mut record = jellyfin::own_record();
        if let Some(map) = record.as_object_mut() {
            map.insert("address".into(), url.into());
        }
        jellyfin::write_own(&record);
        new_ticket();
        bump();
        return Some(Answer::Stay);
    }
    let registry = plugins::registry()?;
    plugin_typed(registry, id.strip_prefix(PLUGIN)?, value)
}

pub fn plugin_typed(registry: &Registry, rest: &str, value: &str) -> Option<Answer> {
    let (plugin, setting) = rest.split_once(':')?;
    let s = registry.settings(plugin).into_iter().find(|s| s.id == setting)?;
    let SettingKind::Text { set, .. } = s.kind else { return None };
    let value = value.trim().to_string();
    registry.call(plugin, &format!("setting {}", s.id), move |_, cx| Ok(set(cx, &value)), |outcome| after_plugin(outcome.ok().flatten()));
    Some(Answer::Stay)
}

/// A pick on Open Films & series in, Play in or the bitrate; none: not this page's.
pub fn chosen(id: &str, index: usize) -> Option<Answer> {
    let mut p = prefs();
    match id {
        PLAY_IN => p.play_native = index == 1,
        FILMS_IN => p.films_native = index == 1,
        BITRATE => p.max_bitrate = *BITRATES.get(index)?,
        _ => return None,
    }
    save_prefs(&p);
    Some(Answer::Stay)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugins::Switches;
    use lumen_plugin_api::testing::FakeHost;
    use lumen_plugin_api::{HttpRequest, HttpResponse, LumenPlugin, Setting};
    use std::collections::HashMap;
    use std::sync::atomic::AtomicUsize;
    use std::sync::Arc;

    const URL: &str = "http://jellyfin.example:8096";

    fn reply(status: u16, v: Value) -> Result<HttpResponse, String> {
        Ok(HttpResponse { status, body: v.to_string().into_bytes() })
    }

    /// A Jellyfin whose Quick Connect code is typed on the third check.
    fn quick_server(enabled: bool) -> (Arc<FakeHost>, Arc<AtomicUsize>) {
        let host = FakeHost::new();
        let checks = Arc::new(AtomicUsize::new(0));
        let seen = checks.clone();
        host.answer(move |r: &HttpRequest| {
            let auth = r.headers.iter().find(|(k, _)| k == "Authorization").map(|(_, v)| v.clone()).unwrap_or_default();
            assert!(auth.contains(r#"DeviceId="lumen-native-test""#) && !auth.contains("Token="), "{auth}");
            let path = r.url.strip_prefix(URL).expect("the typed address");
            match (r.method.as_str(), path) {
                ("POST", "/QuickConnect/Initiate") if enabled => reply(200, json!({"Code": "123456", "Secret": "abcdef0123"})),
                ("POST", "/QuickConnect/Initiate") => reply(401, json!({})),
                ("GET", "/QuickConnect/Connect?secret=abcdef0123") => reply(200, json!({"Authenticated": seen.fetch_add(1, Ordering::SeqCst) >= 2})),
                ("POST", "/Users/AuthenticateWithQuickConnect") => {
                    assert_eq!(r.body.as_deref(), Some(br#"{"Secret":"abcdef0123"}"#.as_slice()));
                    reply(200, json!({"AccessToken": "madeUpToken0001", "User": {"Id": "user0001"}}))
                }
                _ => reply(404, json!({})),
            }
        });
        (host, checks)
    }

    #[test]
    fn quick_connect_shows_the_code_waits_for_it_and_keeps_the_sign_in() {
        let (host, checks) = quick_server(true);
        let code = Mutex::new(String::new());
        let j = quick_sign_in(&host.context("jellyfin"), URL, "lumen-native-test", Duration::from_millis(1), Duration::from_secs(5), |c| *code.lock().unwrap() = c.into(), || true).unwrap();
        assert_eq!(*code.lock().unwrap(), "123456");
        assert_eq!(checks.load(Ordering::SeqCst), 3);
        assert_eq!((j.url.as_str(), j.user_id.as_str(), j.token.as_str(), j.device_id.as_str()), (URL, "user0001", "madeUpToken0001", "lumen-native-test"));
        // kept in the store file's shape, which jellyfin.rs reads back first
        let record = jellyfin::with_sign_in(json!({"deviceId": "lumen-native-test", "hideShared": "x"}), &j);
        assert_eq!(jellyfin::chosen(Some(&record.to_string()), None), Some(j));
        assert!(record.get("hideShared").is_none());
    }

    #[test]
    fn quick_connect_off_says_so_and_a_newer_one_ends_the_wait() {
        let (host, _) = quick_server(false);
        let err = quick_sign_in(&host.context("jellyfin"), URL, "lumen-native-test", Duration::from_millis(1), Duration::from_secs(5), |_| {}, || true).unwrap_err();
        assert_eq!(err, "Quick Connect is off on this server, or it did not answer");
        let (host, checks) = quick_server(true);
        let err = quick_sign_in(&host.context("jellyfin"), URL, "lumen-native-test", Duration::from_millis(1), Duration::from_secs(5), |_| {}, || false).unwrap_err();
        assert_eq!((err.as_str(), checks.load(Ordering::SeqCst)), ("", 0));
        let (host, _) = quick_server(true);
        let err = quick_sign_in(&host.context("jellyfin"), URL, "lumen-native-test", Duration::from_millis(5), Duration::from_millis(1), |_| {}, || true).unwrap_err();
        assert_eq!(err, "The Quick Connect code ran out");
    }

    #[test]
    fn the_own_sign_in_wins_and_a_sign_out_here_sets_the_web_ones_aside_until_it_changes() {
        let web = r#"{"url":"http://jellyfin.example:8096","userId":"u1","token":"webToken1","deviceId":"com.samrenfrew.lumen-1"}"#;
        let own = Jellyfin { url: URL.into(), user_id: "u2".into(), token: "ownToken1".into(), device_id: "lumen-native-1".into(), device: String::new() };
        let signed = jellyfin::with_sign_in(json!({}), &own);
        assert_eq!(jellyfin::chosen(Some(&signed.to_string()), Some(web)).unwrap().token, "ownToken1");
        assert_eq!(jellyfin::chosen(None, Some(web)).unwrap().token, "webToken1");
        let shared = jellyfin::parse(web);
        let out = jellyfin::with_sign_out(signed, shared.as_ref());
        assert_eq!((out["deviceId"].as_str(), out["address"].as_str(), out.get("token")), (Some("lumen-native-1"), Some(URL), None));
        assert_eq!(jellyfin::chosen(Some(&out.to_string()), Some(web)), None);
        let again = web.replace("webToken1", "webToken2");
        assert_eq!(jellyfin::chosen(Some(&out.to_string()), Some(&again)).unwrap().token, "webToken2");
    }

    #[test]
    fn the_device_id_is_lumen_natives_own_and_kept_and_addresses_are_cleaned_as_the_webs() {
        let (id, record) = jellyfin::device_id_of(json!({}), 42);
        assert!(id.starts_with("lumen-native-") && id.len() == 23, "{id}");
        assert_eq!(jellyfin::device_id_of(record, 7).0, id);
        assert_eq!(jellyfin::clean_url("jellyfin.example:8096/").as_deref(), Some(URL));
        assert_eq!(jellyfin::clean_url(" https://192.0.2.20 ").as_deref(), Some("https://192.0.2.20"));
        for odd in ["", "http://", "http://a b", "http://x:port", "http://x/jellyfin", "http://x\":1"] {
            assert_eq!(jellyfin::clean_url(odd), None, "{odd}");
        }
    }

    #[test]
    fn play_in_and_the_bitrate_are_kept_and_an_odd_file_reads_as_the_defaults() {
        assert_eq!(Prefs::parse(None), Prefs { play_native: false, films_native: false, max_bitrate: None });
        assert_eq!(Prefs::parse(Some("not json")), Prefs::default());
        assert_eq!(Prefs::parse(Some(r#"{"playIn":"native","maxBitrate":7}"#)), Prefs { play_native: true, films_native: false, max_bitrate: None });
        assert_eq!(Prefs::parse(Some(r#"{"filmsIn":"native"}"#)), Prefs { play_native: false, films_native: true, max_bitrate: None });
        let p = Prefs { play_native: true, films_native: true, max_bitrate: Some(40_000_000) };
        let file = std::env::temp_dir().join(format!("lumen-films-{}.json", std::process::id()));
        std::fs::write(&file, p.text()).unwrap();
        assert_eq!(Prefs::parse(std::fs::read_to_string(&file).ok().as_deref()), p);
        let _ = std::fs::remove_file(file);
    }

    fn facts(signed: Option<Jellyfin>, own: bool, quick: Quick) -> Facts<'static> {
        Facts { own: signed.clone().filter(|_| own), signed, address: URL.into(), quick, prefs: Prefs { play_native: false, films_native: false, max_bitrate: Some(20_000_000) }, registry: None }
    }

    fn find<'a>(all: &'a [Opt], id: &str) -> Option<&'a Opt> {
        all.iter().find(|o| o.id == id)
    }

    #[test]
    fn the_page_shows_the_address_the_code_and_sign_out_only_once_signed_in() {
        let all = rows(&json!({}), &facts(None, false, Quick::Code("654321".into())));
        assert_eq!(find(&all, ADDRESS).unwrap().value, URL);
        assert_eq!(find(&all, QUICK).unwrap().value, "654321");
        assert!(find(&all, QUICK).unwrap().description.contains("654321"));
        assert!(find(&all, SIGN_OUT).is_none());
        assert_eq!(find(&all, PLAY_IN).unwrap().value, "Web Lumen");
        assert!(find(&all, PLAY_IN).unwrap().flips());
        assert_eq!(find(&all, FILMS_IN).unwrap().value, "Web Lumen");
        assert!(find(&all, FILMS_IN).unwrap().flips());
        assert_eq!(find(&all, BITRATE).unwrap().value, "20 Mb/s");
        assert_eq!(find(&all, FOR_YOU).unwrap().value, "On");
        assert!(all.iter().all(|o| o.group == Group::Media));
        let j = jellyfin::parse(r#"{"url":"http://jellyfin.example:8096","userId":"u1","token":"t1","deviceId":"d1"}"#);
        let all = rows(&json!({"aiRow": false}), &facts(j.clone(), false, Quick::Idle));
        assert_eq!(find(&all, QUICK).unwrap().value, "Connected");
        assert!(find(&all, SIGN_OUT).unwrap().description.contains("web Lumen stays signed in"));
        assert_eq!(find(&all, FOR_YOU).unwrap().value, "Off");
        assert_eq!(activate(FOR_YOU, &json!({"aiRow": false})), Some(Answer::Config(vec![("aiRow".into(), json!(true))])));
        let all = rows(&json!({}), &facts(j, true, Quick::Idle));
        assert!(find(&all, SIGN_OUT).unwrap().description.contains("forgets"));
    }

    /// A plugin as Ciné Pierro's settings look: its server address, a pairing action, a toggle.
    struct Cine {
        server: Mutex<String>,
        paired: AtomicUsize,
    }

    impl LumenPlugin for Cine {
        fn id(&self) -> &'static str {
            "cine-test"
        }
        fn name(&self) -> &'static str {
            "Ciné Test"
        }
        fn description(&self) -> &'static str {
            "Picks and the library from a test server."
        }
        fn default_on(&self, _cx: &Context) -> bool {
            true
        }
        fn settings(&self, _cx: &Context) -> Vec<Setting> {
            let server = self.server.lock().unwrap().clone();
            vec![
                Setting {
                    id: "server".into(),
                    label: "Server address".into(),
                    description: "Its address.".into(),
                    kind: SettingKind::Text { placeholder: Some("http://cine.example:8787".into()), value: server, value_text: None, set: Arc::new(|cx, v| { cx.store_set("server", Some(json!(v))); (!v.starts_with("http")).then(|| "Not an address".to_string()) }) },
                },
                Setting { id: "pair".into(), label: "Pair this TV".into(), description: "Pairs.".into(), kind: SettingKind::Action { value_text: Some("Not paired".into()), run: Arc::new(|cx| cx.store_set("paired", Some(json!(true)))) } },
                Setting { id: "notes".into(), label: "Notes".into(), description: "".into(), kind: SettingKind::Toggle { value: false, set: Arc::new(|cx, on| cx.store_set("notes", Some(json!(on)))) } },
            ]
        }
    }

    #[derive(Default)]
    struct Memory(Mutex<HashMap<String, bool>>);

    impl Switches for Arc<Memory> {
        fn read(&self) -> HashMap<String, bool> {
            self.0.lock().unwrap().clone()
        }
        fn write(&self, all: &HashMap<String, bool>) {
            *self.0.lock().unwrap() = all.clone();
        }
    }

    fn wait_for(host: &FakeHost, key: &str) -> Option<Value> {
        for _ in 0..200 {
            if let Some(v) = host.store_get("cine-test", key) {
                return Some(v);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        None
    }

    use lumen_plugin_api::Host;

    #[test]
    fn a_plugins_switch_and_rows_are_drawn_from_its_settings_and_reach_it() {
        let host = FakeHost::new();
        let plugin = Arc::new(Cine { server: Mutex::new(String::new()), paired: AtomicUsize::new(0) });
        let switches = Arc::new(Memory::default());
        let registry = Registry::new(vec![plugin.clone()], host.clone(), Box::new(switches.clone()), Duration::from_secs(5), Arc::new(|_: &str, _: &str| {}));
        let all = plugin_rows(&registry);
        let ids: Vec<&str> = all.iter().map(|o| o.id).collect();
        assert_eq!(ids, ["plugin:cine-test", "plugin:cine-test:server", "plugin:cine-test:pair", "plugin:cine-test:notes"]);
        assert_eq!((all[0].label.as_str(), all[0].value.as_str(), &all[0].kind), ("Ciné Test", "On", &Kind::Switch));
        assert_eq!(all[1].value, "Not set");
        assert_eq!(all[1].kind, Kind::Text { value: String::new(), placeholder: "http://cine.example:8787" });
        assert_eq!((all[2].value.as_str(), &all[2].kind), ("Not paired", &Kind::Action));
        assert_eq!(all[3].value, "Off");
        // the same ids are the same strings: nothing new is kept each time the page is built
        assert!(std::ptr::eq(plugin_rows(&registry)[1].id, all[1].id));

        assert_eq!(plugin_typed(&registry, "cine-test:server", " http://cine.example:8787 "), Some(Answer::Stay));
        assert_eq!(wait_for(&host, "server"), Some(json!("http://cine.example:8787")));
        assert_eq!(plugin_activate(&registry, "cine-test:pair"), Some(Answer::Stay));
        assert_eq!(wait_for(&host, "paired"), Some(json!(true)));
        assert_eq!(plugin_activate(&registry, "cine-test:notes"), Some(Answer::Stay));
        assert_eq!(wait_for(&host, "notes"), Some(json!(true)));
        assert_eq!(plugin_activate(&registry, "nobody"), None);

        // the switch: kept in plugins.json's shape, and its rows go while it is off
        assert_eq!(plugin_activate(&registry, "cine-test"), Some(Answer::Stay));
        assert_eq!(switches.read().get("cine-test"), Some(&false));
        let all = plugin_rows(&registry);
        assert_eq!((all.len(), all[0].value.as_str()), (1, "Off"));
        let _ = plugin.paired.load(Ordering::SeqCst);
    }
}
