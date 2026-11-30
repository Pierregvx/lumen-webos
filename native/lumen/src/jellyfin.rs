// Jellyfin, read by Lumen Native itself (docs/plans/native-films.md, F2): the sign-in the web Lumen shares, the library when no plugin
// gives one, a series' episodes, what to play and how Jellyfin hears of it when no plugin plays, and the pictures' addresses at the size
// they are drawn (films/images.rs). The same reads as the web's app/src/lib/jellyfin.ts and lib/player.ts, so both apps show the same rows.
//
// The sign-in: Lumen Native's own, from Settings > Films & series (lot N1, below), wins. Else the web Lumen's: it writes
// /var/lib/homehook/jellyfin.json ({url, userId, token, deviceId}) through its root.ts, and empties it when it signs out. `refresh` copies it, on a start and each time Lumen comes to the front,
// into Lumen's own folder in /tmp, readable by Lumen alone (root.rs copy_jellyfin); a copy whose source went is removed. The token is never
// written to the log.
//
// Everything here blocks on the network: it runs on a worker (the plugin registry's, or the player's), never on the draw thread. The core
// implements the plugin API's own `LibrarySource` and `PlaySource`, so the Films screens and the player read a plugin and the core through
// the same two traits: a plugin first, the core when there is none or it fails.
#![allow(dead_code)] // the Films screens (U1…) and the player (P1) call the rest

use crate::films::images::{self, Kind as PictureKind};
use lumen_plugin_api::{
    AudioTrack, Context, Host, HttpRequest, HttpResponse, ItemKind, Jellyfin, LibraryRows, LibrarySource, MediaItem, Play, PlayAsk, PlayMode, PlaySource, PlaySubtitle,
    PluginError, Result, Value,
};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock};

/// the file the web Lumen writes, and its copy's name
pub const FILE: &str = "jellyfin.json";
/// how Lumen Native names itself to Jellyfin (its dashboard's Devices, the sessions)
const CLIENT: &str = "Lumen Native";
const CLIENT_VERSION: &str = "1.0";
const DEVICE: &str = "LG TV";
const FIELDS: &str = "Overview,Genres,ProviderIds,RemoteTrailers,UserData,Path";
/// a stop past this much of the title counts as watched (as the web's player and Ciné Pierro count it)
const PLAYED_AT: f64 = 0.9;
const TICKS: f64 = 10_000_000.0;
/// at most this many plays are remembered (a player that never stopped one, a crash)
const PLAYS_MOST: usize = 8;

// ---------- the sign-in ----------

/// Where the copy of the web Lumen's sign-in sits: Lumen's own folder in /tmp, as immich.json's.
pub fn copy_dir() -> String {
    format!("/tmp/lumen-native-{}", unsafe { crate::ffi::getuid() })
}

/// The web Lumen's Jellyfin sign-in ({url, userId, token, deviceId, device?}); none when a part is missing or odd.
pub fn parse(text: &str) -> Option<Jellyfin> {
    let v: Value = serde_json::from_str(text).ok()?;
    let field = |name: &str| v[name].as_str().map(str::to_string);
    let plain = |s: &str| !s.is_empty() && s.len() <= 128 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b));
    let j = Jellyfin {
        url: field("url")?.trim_end_matches('/').to_string(),
        user_id: field("userId")?,
        token: field("token")?,
        device_id: field("deviceId")?,
        device: field("device").unwrap_or_default(),
    };
    let url_ok = (j.url.starts_with("http://") || j.url.starts_with("https://")) && j.url.len() <= 256 && j.url.bytes().all(|b| b > b' ' && b < 0x7f && b != b'"');
    let device_ok = j.device.len() <= 64 && j.device.bytes().all(|b| b.is_ascii_alphanumeric() || b" -_.()".contains(&b));
    (url_ok && device_ok && plain(&j.user_id) && plain(&j.token) && plain(&j.device_id)).then_some(j)
}

/// The sign-in Lumen Native uses (see `chosen`): its own, from Settings > Films & series, else the web Lumen's as last copied, unless it
/// was signed out of here. None: never signed in, signed out, or not copied yet.
pub fn sign_in() -> Option<Jellyfin> {
    chosen(crate::store::read(FILE).as_deref(), shared_text().as_deref())
}

/// The web Lumen's sign-in as last copied, whatever Lumen Native's own says.
pub fn shared_sign_in() -> Option<Jellyfin> {
    parse(&shared_text()?)
}

fn shared_text() -> Option<String> {
    std::fs::read_to_string(format!("{}/{FILE}", copy_dir())).ok()
}

// ---------- Lumen Native's own sign-in (N1: Settings > Films & series) ----------
//
// Kept in Lumen's store as `jellyfin.json`, in the same shape as the web Lumen's file ({url, userId, token, deviceId, device?}), readable by
// Lumen alone, with two more keys:
// - `address`: the server address typed in Settings, kept while signed out (Quick Connect signs in there);
// - `hideShared`: a fingerprint of the web Lumen's token that was signed out of here. Signing out here does not sign the web Lumen out (its
//   session is its own), so its copy is set aside until it changes (the web signed in again) or Lumen Native signs in itself.
// Precedence: Lumen Native's own sign-in, else the web Lumen's copy unless set aside. The device id is Lumen Native's own
// (`lumen-native-…`), never the web's: a Jellyfin sign-in replaces the one before it on the same device, so sharing it would sign the
// other app out.

/// Which sign-in to use, from the text of Lumen Native's own file and of the web Lumen's copy.
pub fn chosen(own: Option<&str>, shared: Option<&str>) -> Option<Jellyfin> {
    if let Some(j) = own.and_then(parse) {
        return Some(j);
    }
    let shared = shared.and_then(parse)?;
    let hidden = own.and_then(|text| serde_json::from_str::<Value>(text).ok()).and_then(|v| v["hideShared"].as_str().map(str::to_string));
    (hidden.as_deref() != Some(fingerprint(&shared.token).as_str())).then_some(shared)
}

/// A short mark of a token (FNV-1a), to know it again without keeping it.
pub fn fingerprint(token: &str) -> String {
    let hash = token.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3));
    format!("{hash:016x}")
}

/// Lumen Native's own file as a JSON object (empty when missing or odd).
pub fn own_record() -> Value {
    record_of(crate::store::read(FILE).as_deref())
}

pub fn record_of(text: Option<&str>) -> Value {
    match text.and_then(|t| serde_json::from_str::<Value>(t).ok()) {
        Some(v) if v.is_object() => v,
        _ => Value::Object(Default::default()),
    }
}

/// Writes Lumen Native's own file, readable by Lumen alone (it holds a token). The token is never logged.
pub fn write_own(record: &Value) -> bool {
    use std::os::unix::fs::PermissionsExt;
    let written = crate::store::write(FILE, record.to_string().as_bytes());
    let _ = std::fs::set_permissions(crate::store::path(FILE), std::fs::Permissions::from_mode(0o600));
    written
}

/// The record once signed in: the sign-in in, any set-aside web copy forgotten.
pub fn with_sign_in(mut record: Value, j: &Jellyfin) -> Value {
    if let Some(map) = record.as_object_mut() {
        map.insert("url".into(), j.url.clone().into());
        map.insert("userId".into(), j.user_id.clone().into());
        map.insert("token".into(), j.token.clone().into());
        map.insert("deviceId".into(), j.device_id.clone().into());
        map.insert("address".into(), j.url.clone().into());
        map.remove("device");
        map.remove("hideShared");
    }
    record
}

/// The record once signed out here: the own token gone (the device id and the address stay), the web Lumen's copy set aside.
pub fn with_sign_out(mut record: Value, shared: Option<&Jellyfin>) -> Value {
    if let Some(map) = record.as_object_mut() {
        map.remove("userId");
        map.remove("token");
        match shared {
            Some(s) => map.insert("hideShared".into(), fingerprint(&s.token).into()),
            None => map.remove("hideShared"),
        };
    }
    record
}

/// Lumen Native's own device id (made once, kept across sign-outs), and the record that keeps it.
pub fn device_id_of(mut record: Value, seed: u64) -> (String, Value) {
    let plain = |s: &str| !s.is_empty() && s.len() <= 128 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b));
    if let Some(id) = record["deviceId"].as_str().filter(|s| plain(s)) {
        return (id.to_string(), record);
    }
    let id = format!("lumen-native-{}", &fingerprint(&seed.to_string())[..10]);
    if let Some(map) = record.as_object_mut() {
        map.insert("deviceId".into(), id.clone().into());
    }
    (id, record)
}

/// An address as typed, cleaned as the web's `cleanUrl`: http:// added when left out, a trailing slash dropped; none when it is not
/// scheme, host and port.
pub fn clean_url(typed: &str) -> Option<String> {
    let typed = typed.trim();
    let url = if typed.starts_with("http://") || typed.starts_with("https://") { typed.to_string() } else { format!("http://{typed}") };
    let url = url.trim_end_matches('/').to_string();
    let rest = url.strip_prefix("http://").or_else(|| url.strip_prefix("https://"))?;
    let (host, port) = rest.split_once(':').map_or((rest, None), |(h, p)| (h, Some(p)));
    let host_ok = !host.is_empty() && host.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-');
    let port_ok = port.map_or(true, |p| (1..=5).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit()));
    (host_ok && port_ok).then_some(url)
}

/// The header before there is a token: Lumen Native and its device.
fn device_auth(device_id: &str) -> String {
    format!(r#"MediaBrowser Client="{CLIENT}", Device="{DEVICE}", DeviceId="{device_id}", Version="{CLIENT_VERSION}""#)
}

fn ask_signed_out(cx: &Context, url: &str, device_id: &str, method: &str, path: &str, body: Option<&Value>) -> Result<Value> {
    let auth = device_auth(device_id);
    let text = body.map(Value::to_string);
    let mut headers = vec![("Authorization", auth.as_str()), ("Accept", "application/json")];
    if text.is_some() {
        headers.push(("Content-Type", "application/json"));
    }
    let r = cx.http(method, &format!("{url}{path}"), &headers, text.as_deref().map(str::as_bytes)).map_err(|why| PluginError::with_code("network", why))?;
    match r.status {
        200..=299 => serde_json::from_slice(&r.body).map_err(|_| PluginError::with_code("upstream", "Jellyfin's answer is not JSON")),
        401 | 403 => Err(PluginError::with_code("refused", "Jellyfin refused")),
        404 => Err(PluginError::with_code("not-found", "Jellyfin does not know it")),
        status => Err(PluginError::with_code("upstream", format!("Jellyfin answered {status}"))),
    }
}

/// Starts a Quick Connect sign-in: the code to type in Jellyfin (avatar > Quick Connect) and the secret to wait on.
pub fn quick_start(cx: &Context, url: &str, device_id: &str) -> Result<(String, String)> {
    let v = ask_signed_out(cx, url, device_id, "POST", "/QuickConnect/Initiate", None)?;
    let (code, secret) = (text(&v, "Code").unwrap_or_default(), text(&v, "Secret").unwrap_or_default());
    let ok = |s: &str| !s.is_empty() && s.len() <= 128 && s.bytes().all(|b| b.is_ascii_alphanumeric());
    if ok(&code) && ok(&secret) {
        Ok((code, secret))
    } else {
        Err(PluginError::with_code("upstream", "Jellyfin gave no Quick Connect code"))
    }
}

/// The sign-in once the code was approved in Jellyfin, none while it has not been yet. A `not-found` error: the code ran out.
pub fn quick_check(cx: &Context, url: &str, device_id: &str, secret: &str) -> Result<Option<Jellyfin>> {
    let v = ask_signed_out(cx, url, device_id, "GET", &format!("/QuickConnect/Connect?secret={secret}"), None)?;
    if v["Authenticated"].as_bool() != Some(true) {
        return Ok(None);
    }
    let a = ask_signed_out(cx, url, device_id, "POST", "/Users/AuthenticateWithQuickConnect", Some(&serde_json::json!({"Secret": secret})))?;
    let j = serde_json::json!({"url": url, "userId": a["User"]["Id"], "token": a["AccessToken"], "deviceId": device_id});
    parse(&j.to_string()).map(Some).ok_or_else(|| PluginError::with_code("upstream", "Jellyfin's sign-in is odd"))
}

/// Ends a sign-in on the server (best effort: the server may be off).
pub fn log_out(cx: &Context, j: &Jellyfin) -> Result<()> {
    ask(cx, j, "POST", "/Sessions/Logout", None).map(|_| ())
}

/// Copies the web Lumen's sign-in again (on a start, and each time Lumen comes to the front). Nothing on a TV-less run (`on_its_own`).
pub fn refresh(on_its_own: bool) {
    if on_its_own {
        return;
    }
    crate::root::copy_jellyfin(&copy_dir(), |copied| match copied {
        Ok(_) => crate::note!("jellyfin: sign-in {}", if sign_in().is_some() { "copied" } else { "none" }),
        Err(why) => crate::note!("jellyfin: sign-in not copied: {why}"),
    });
}

/// The header every call carries: Lumen Native's name, the web Lumen's device id (the same TV to Jellyfin) and the token.
pub fn auth(j: &Jellyfin) -> String {
    let device = if j.device.is_empty() { DEVICE } else { j.device.as_str() };
    format!(r#"MediaBrowser Client="{CLIENT}", Device="{device}", DeviceId="{}", Version="{CLIENT_VERSION}", Token="{}""#, j.device_id, j.token)
}

// ---------- the core, as Lumen's own `Host` ----------

/// What the core uses of Lumen: the plugins' HTTP (curl, any method and headers) and the copied sign-in. No storage of its own.
struct CoreHost;

impl Host for CoreHost {
    fn http(&self, request: &HttpRequest) -> std::result::Result<HttpResponse, String> {
        crate::plugins::http_call(request)
    }
    fn store_get(&self, _plugin: &str, _key: &str) -> Option<Value> {
        None
    }
    fn store_set(&self, _plugin: &str, _key: &str, _value: Option<Value>) {}
    fn jellyfin(&self) -> Option<Jellyfin> {
        sign_in()
    }
    fn toast(&self, _plugin: &str, text: &str, error: bool) {
        crate::toast(text.to_string(), error);
    }
    fn changed(&self, _plugin: &str) {}
    fn t(&self, _plugin: &str, text: &str) -> String {
        text.to_string()
    }
    fn log(&self, _plugin: &str, line: &str) {
        crate::note!("jellyfin: {line}");
    }
}

/// The context the core's calls take (the Films screens and the player give it to `Core`'s traits).
pub fn context() -> Context {
    static HOST: OnceLock<Arc<CoreHost>> = OnceLock::new();
    Context::new("jellyfin", HOST.get_or_init(|| Arc::new(CoreHost)).clone())
}

/// The one core: its plays are kept between `open` and `stop`.
pub fn core() -> &'static Core {
    static CORE: OnceLock<Core> = OnceLock::new();
    CORE.get_or_init(Core::default)
}

/// A play the core started: what its reports name.
#[derive(Clone, Debug)]
struct Playing {
    item_id: String,
    media_source_id: String,
    play_session_id: String,
    runtime: f64,
}

#[derive(Default)]
pub struct Core {
    plays: Mutex<Vec<(String, Playing)>>,
}

// ---------- calls ----------

fn signed(cx: &Context) -> Result<Jellyfin> {
    cx.jellyfin().ok_or_else(|| PluginError::with_code("sign-in", "Not signed in to Jellyfin"))
}

fn ask(cx: &Context, j: &Jellyfin, method: &str, path: &str, body: Option<&Value>) -> Result<HttpResponse> {
    let auth = auth(j);
    let text = body.map(Value::to_string);
    let mut headers = vec![("Authorization", auth.as_str()), ("Accept", "application/json")];
    if text.is_some() {
        headers.push(("Content-Type", "application/json"));
    }
    let r = cx.http(method, &format!("{}{path}", j.url), &headers, text.as_deref().map(str::as_bytes)).map_err(|why| PluginError::with_code("network", why))?;
    match r.status {
        200..=299 => Ok(r),
        401 | 403 => Err(PluginError::with_code("sign-in", "Jellyfin refused the sign-in")),
        404 => Err(PluginError::with_code("not-found", "Jellyfin has no such item")),
        status => Err(PluginError::with_code("upstream", format!("Jellyfin answered {status}"))),
    }
}

fn get(cx: &Context, j: &Jellyfin, path: &str) -> Result<Value> {
    let r = ask(cx, j, "GET", path, None)?;
    serde_json::from_slice(&r.body).map_err(|_| PluginError::with_code("upstream", "Jellyfin's answer is not JSON"))
}

fn post(cx: &Context, j: &Jellyfin, path: &str, body: &Value) -> Result<()> {
    ask(cx, j, "POST", path, Some(body)).map(|_| ())
}

/// a Jellyfin id as it may go into a path: hex, with or without dashes
fn id_ok(id: &str) -> bool {
    (16..=40).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
}

fn bad_id() -> PluginError {
    PluginError::with_code("bad-request", "Not a Jellyfin id")
}

fn query(j: &Jellyfin, more: &str) -> String {
    format!("userId={}&fields={FIELDS}&enableImageTypes=Primary,Backdrop,Thumb,Logo&imageTypeLimit=1&{more}", j.user_id)
}

// ---------- items ----------

fn text(v: &Value, name: &str) -> Option<String> {
    v[name].as_str().filter(|s| !s.is_empty()).map(str::to_string)
}

fn number(v: &Value, name: &str) -> Option<u64> {
    v[name].as_u64().or_else(|| v[name].as_f64().filter(|f| *f >= 0.0).map(|f| f as u64))
}

fn youtube_id(trailers: &Value) -> Option<String> {
    for t in trailers.as_array()? {
        let url = t["Url"].as_str().unwrap_or("");
        for mark in ["youtube.com/watch?v=", "youtu.be/"] {
            if let Some(at) = url.find(mark) {
                let id: String = url[at + mark.len()..].chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-').collect();
                if id.len() == 11 {
                    return Some(id);
                }
            }
        }
    }
    None
}

/// One of Jellyfin's items as Lumen's (the web's toItem, one to one).
pub fn item_of(r: &Value) -> MediaItem {
    let kind = match r["Type"].as_str() {
        Some("Episode") => ItemKind::Episode,
        Some("Series") => ItemKind::Series,
        _ => ItemKind::Movie,
    };
    let episode = kind == ItemKind::Episode;
    let id = text(r, "Id").unwrap_or_default();
    let ud = &r["UserData"];
    let tags = &r["ImageTags"];
    let has = |v: &Value| v.as_array().is_some_and(|a| !a.is_empty());
    let name = text(r, "Name").unwrap_or_default();
    let season = number(r, "ParentIndexNumber").map(|n| n as u32);
    let number_in = number(r, "IndexNumber").map(|n| n as u32);
    MediaItem {
        title: if episode { text(r, "SeriesName").unwrap_or_else(|| name.clone()) } else { name.clone() },
        subtitle: episode.then(|| format!("S{} E{} · {name}", season.unwrap_or(0), number_in.unwrap_or(0))),
        season: if episode { season } else { None },
        episode: if episode { number_in } else { None },
        name: episode.then(|| name.clone()),
        year: r["ProductionYear"].as_i64().map(|y| y as i32),
        minutes: number(r, "RunTimeTicks").map(|t| (t as f64 / 600_000_000.0).round() as u32),
        genres: r["Genres"].as_array().map(|g| g.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default(),
        rating: r["CommunityRating"].as_f64().map(|x| x as f32),
        overview: text(r, "Overview"),
        progress: ud["PlayedPercentage"].as_f64().filter(|p| *p > 0.0).map(|p| (p / 100.0) as f32),
        played: ud["Played"].as_bool().unwrap_or(false),
        last_played: text(ud, "LastPlayedDate"),
        unplayed: number(ud, "UnplayedItemCount").map(|n| n as u32),
        resume_ticks: number(ud, "PlaybackPositionTicks").filter(|t| *t > 0),
        start_at: None,
        series_id: text(r, "SeriesId"),
        path: text(r, "Path"),
        tmdb_id: text(&r["ProviderIds"], "Tmdb"),
        trailer_youtube_id: youtube_id(&r["RemoteTrailers"]),
        backdrop_of: if has(&r["BackdropImageTags"]) { Some(id.clone()) } else if has(&r["ParentBackdropImageTags"]) { text(r, "ParentBackdropItemId") } else { None },
        thumb_of: if tags["Thumb"].is_string() { Some(id.clone()) } else { text(r, "ParentThumbItemId") },
        primary_of: if episode && r["SeriesPrimaryImageTag"].is_string() { text(r, "SeriesId") } else if tags["Primary"].is_string() { Some(id.clone()) } else { None },
        still_of: (episode && tags["Primary"].is_string()).then(|| id.clone()),
        logo_of: if tags["Logo"].is_string() { Some(id.clone()) } else if r["ParentLogoImageTag"].is_string() { text(r, "ParentLogoItemId") } else { None },
        logo_url: None,
        poster_url: None,
        quality: None,
        id,
        kind,
        ..MediaItem::default()
    }
}

/// A list answer: Jellyfin sends {Items} for most routes and a bare array for some (Latest).
fn items(v: &Value) -> Vec<MediaItem> {
    let list = v.as_array().or_else(|| v["Items"].as_array());
    list.map(|l| l.iter().map(item_of).filter(|it| !it.id.is_empty()).collect()).unwrap_or_default()
}

fn read_items(cx: &Context, j: &Jellyfin, path: &str) -> Result<Vec<MediaItem>> {
    get(cx, j, path).map(|v| items(&v))
}

/// The same title wherever Jellyfin keeps it (a series or a film in two libraries, each with its own id): by name, a film's year too.
fn same_title(it: &MediaItem) -> String {
    let mut name = String::new();
    for c in it.title.to_lowercase().chars().map(plain_letter) {
        if c.is_ascii_alphanumeric() {
            name.push(c);
        } else if !name.ends_with(' ') && !name.is_empty() {
            name.push(' ');
        }
    }
    let name = name.trim();
    match it.kind {
        ItemKind::Episode if !name.is_empty() => format!("series:{name}"),
        ItemKind::Movie if !name.is_empty() => format!("movie:{name}:{}", it.year.map(|y| y.to_string()).unwrap_or_default()),
        _ => it.series_id.clone().unwrap_or_else(|| it.id.clone()),
    }
}

/// a French letter without its accent (the web's NFD and strip), for matching names only
fn plain_letter(c: char) -> char {
    match c {
        'à' | 'â' | 'ä' | 'á' | 'ã' => 'a',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'î' | 'ï' | 'í' => 'i',
        'ô' | 'ö' | 'ó' | 'õ' => 'o',
        'ù' | 'û' | 'ü' | 'ú' => 'u',
        'ç' => 'c',
        'ñ' => 'n',
        'ÿ' => 'y',
        c => c,
    }
}

/// Films and episodes in progress, then each series' next episode, the latest watched first, one per series (lib/jellyfin.ts resume): an
/// episode goes once Jellyfin counts it watched, or once a later episode of its series was watched to the end after it.
pub fn resume(cx: &Context) -> Result<Vec<MediaItem>> {
    let j = signed(cx)?;
    let in_progress = read_items(cx, &j, &format!("/UserItems/Resume?{}", query(&j, "mediaTypes=Video&limit=12")))?;
    let next = read_items(cx, &j, &format!("/Shows/NextUp?{}", query(&j, "limit=12&enableResumable=false")))?;
    let done = read_items(cx, &j, &format!("/Items?{}", query(&j, "includeItemTypes=Episode&recursive=true&isPlayed=true&sortBy=DatePlayed&sortOrder=Descending&limit=100"))).unwrap_or_default();
    Ok(resume_of(in_progress, next, done))
}

fn resume_of(in_progress: Vec<MediaItem>, next: Vec<MediaItem>, done: Vec<MediaItem>) -> Vec<MediaItem> {
    let when = |it: &MediaItem| it.last_played.clone().unwrap_or_default();
    let mut last_done: HashMap<String, String> = HashMap::new();
    for ep in &done {
        let k = same_title(ep);
        if when(ep) > last_done.get(&k).cloned().unwrap_or_default() {
            last_done.insert(k, when(ep));
        }
    }
    let left = |it: &MediaItem| it.kind == ItemKind::Episode && (it.played || last_done.get(&same_title(it)).cloned().unwrap_or_default() > when(it));
    let mut all: Vec<MediaItem> = in_progress.into_iter().filter(|it| !left(it)).chain(next).collect();
    all.sort_by_key(|it| std::cmp::Reverse(when(it)));
    let mut seen = HashSet::new();
    all.into_iter().filter(|it| seen.insert(same_title(it))).collect()
}

/// The library's rows when no plugin gives them: Resume, Recently added, Films, Series and « Not watched yet ».
pub fn library(cx: &Context) -> Result<LibraryRows> {
    let j = signed(cx)?;
    let resume = resume(cx)?;
    let latest = read_items(cx, &j, &format!("/Items/Latest?{}", query(&j, "includeItemTypes=Movie,Series&limit=30")))?;
    let by_name = |kind: &str| read_items(cx, &j, &format!("/Items?{}", query(&j, &format!("includeItemTypes={kind}&recursive=true&sortBy=SortName&limit=60"))));
    let movies = by_name("Movie")?;
    let series = by_name("Series")?;
    let unwatched = unwatched(cx).ok();
    Ok(LibraryRows { resume, latest, movies, series, unwatched, rows: None })
}

/// « Not watched yet »: films and series never begun, the latest added first (also read when a plugin's library leaves it out).
pub fn unwatched(cx: &Context) -> Result<Vec<MediaItem>> {
    let j = signed(cx)?;
    let list = read_items(cx, &j, &format!("/Items?{}", query(&j, "includeItemTypes=Movie,Series&recursive=true&isPlayed=false&sortBy=DateCreated&sortOrder=Descending&limit=120")))?;
    Ok(list.into_iter().filter(|it| !it.played && it.progress.is_none() && it.resume_ticks.is_none()).collect())
}

/// One item (a film, a series or an episode), or none.
pub fn item(cx: &Context, id: &str) -> Result<Option<MediaItem>> {
    if !id_ok(id) {
        return Err(bad_id());
    }
    let j = signed(cx)?;
    Ok(read_items(cx, &j, &format!("/Items?{}", query(&j, &format!("ids={id}"))))?.into_iter().next())
}

/// Films and series whose name matches `text`, at most 20 (lib/jellyfin.ts search; the Films search when no plugin, and beside it).
pub fn search(cx: &Context, text: &str) -> Result<Vec<MediaItem>> {
    let j = signed(cx)?;
    let term = url_word(text.trim());
    read_items(cx, &j, &format!("/Items?{}", query(&j, &format!("includeItemTypes=Movie,Series&recursive=true&limit=20&searchTerm={term}"))))
}

/// a text as it may go into a query (encodeURIComponent)
fn url_word(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// One season of a series, its episodes in order.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Season {
    pub number: u32,
    pub episodes: Vec<MediaItem>,
}

/// A series' episodes by season, in order, specials left out (lib/jellyfin.ts episodesOf).
pub fn episodes(cx: &Context, series_id: &str) -> Result<Vec<Season>> {
    if !id_ok(series_id) {
        return Err(bad_id());
    }
    let j = signed(cx)?;
    let list = read_items(cx, &j, &format!("/Shows/{series_id}/Episodes?{}", query(&j, "isMissing=false")))?;
    let mut seasons: Vec<Season> = Vec::new();
    for ep in list.into_iter().filter(|e| e.season.unwrap_or(0) > 0) {
        let n = ep.season.unwrap_or(0);
        match seasons.iter_mut().find(|s| s.number == n) {
            Some(s) => s.episodes.push(ep),
            None => seasons.push(Season { number: n, episodes: vec![ep] }),
        }
    }
    seasons.sort_by_key(|s| s.number);
    for s in &mut seasons {
        s.episodes.sort_by_key(|e| e.episode.unwrap_or(0));
    }
    Ok(seasons)
}

/// The episode to play for a series: the one in progress, else the next one not watched.
pub fn next_episode(cx: &Context, series_id: &str) -> Result<Option<MediaItem>> {
    if !id_ok(series_id) {
        return Err(bad_id());
    }
    let j = signed(cx)?;
    Ok(read_items(cx, &j, &format!("/Shows/NextUp?{}", query(&j, &format!("seriesId={series_id}&limit=1&enableResumable=true"))))?.into_iter().next())
}

/// An item's media segments (Jellyfin 10.10 and up: intro, outro…) as Jellyfin sends them, for the player's Skip intro and next card.
pub fn media_segments(cx: &Context, item_id: &str) -> Result<Value> {
    if !id_ok(item_id) {
        return Err(bad_id());
    }
    let j = signed(cx)?;
    get(cx, &j, &format!("/MediaSegments/{item_id}"))
}

// ---------- pictures ----------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Picture {
    /// the poster (an episode's is its series')
    Poster,
    /// the full-screen picture behind a title
    Backdrop,
    /// a landscape card: the item's Thumb, else its backdrop
    Thumb,
    /// an episode's own picture, else its series' Thumb
    Still,
    /// the title's lettering (a plugin's whole address first)
    Logo,
}

/// A picture's address, asking Jellyfin for `w` × `h` (films/images.rs sized_url); none when the item has none of that kind (the screen
/// draws its colour and its name instead). Jellyfin serves pictures without a token, so the address carries none.
pub fn picture_url(j: &Jellyfin, it: &MediaItem, picture: Picture, w: u32, h: u32) -> Option<String> {
    let at = |of: &str, kind: &str| format!("{}/Items/{of}/Images/{kind}", j.url);
    let (url, kind) = match picture {
        Picture::Logo => (it.logo_url.clone().or_else(|| it.logo_of.as_deref().map(|of| at(of, "Logo")))?, PictureKind::Logo),
        Picture::Poster => (it.poster_url.clone().or_else(|| it.primary_of.as_deref().map(|of| at(of, "Primary")))?, PictureKind::Poster),
        Picture::Backdrop => (at(it.backdrop_of.as_deref()?, "Backdrop"), PictureKind::Backdrop),
        Picture::Still if it.still_of.is_some() => (at(it.still_of.as_deref()?, "Primary"), PictureKind::Still),
        Picture::Thumb | Picture::Still => match (&it.thumb_of, &it.backdrop_of) {
            (Some(of), _) => (at(of, "Thumb"), PictureKind::Still),
            (None, Some(of)) => (at(of, "Backdrop"), PictureKind::Still),
            _ => return None,
        },
    };
    Some(images::sized_url(&url, kind, w, h))
}

// ---------- the play ----------

/// The play's address: Jellyfin's static stream, the file as it is (the TV plays the whole library without transcoding,
/// docs/research/films-series-spikes.md), with the token as `ApiKey` (Jellyfin 12 no longer takes `api_key`: the player spike, 2026-11-30).
pub fn stream_url(j: &Jellyfin, item_id: &str, media_source_id: &str, play_session_id: &str) -> String {
    let session = if play_session_id.is_empty() { String::new() } else { format!("&PlaySessionId={play_session_id}") };
    format!("{}/Videos/{item_id}/stream?static=true&MediaSourceId={media_source_id}{session}&ApiKey={}", j.url, j.token)
}

fn play_of(j: &Jellyfin, item_id: &str, info: &Value, start: f64) -> Result<(Play, Playing)> {
    let src = &info["MediaSources"][0];
    let source_id = text(src, "Id").ok_or_else(|| PluginError::with_code("upstream", "Jellyfin sent no file for this title"))?;
    let session = text(info, "PlaySessionId").unwrap_or_default();
    let streams = src["MediaStreams"].as_array().cloned().unwrap_or_default();
    let label = |s: &Value, or: &str| text(s, "DisplayTitle").or_else(|| text(s, "Title")).or_else(|| text(s, "Language")).unwrap_or_else(|| or.to_string());
    let audio: Vec<AudioTrack> = streams
        .iter()
        .filter(|s| s["Type"] == "Audio")
        .filter_map(|s| Some(AudioTrack { index: number(s, "Index")? as u32, label: label(s, "Audio"), lang: text(s, "Language").unwrap_or_default(), is_default: s["IsDefault"].as_bool().unwrap_or(false), ordinal: None }))
        .collect();
    let subs: Vec<PlaySubtitle> = streams
        .iter()
        .filter(|s| s["Type"] == "Subtitle" && s["IsTextSubtitleStream"].as_bool() != Some(false))
        .filter_map(|s| {
            let index = number(s, "Index")? as u32;
            Some(PlaySubtitle {
                index,
                label: label(s, "Subtitle"),
                lang: text(s, "Language").unwrap_or_default(),
                is_default: s["IsDefault"].as_bool().unwrap_or(false),
                is_forced: s["IsForced"].as_bool().unwrap_or(false),
                path: format!("/Videos/{item_id}/{source_id}/Subtitles/{index}/0/Stream.vtt"),
            })
        })
        .collect();
    let audio_index = number(src, "DefaultAudioStreamIndex").map(|n| n as u32).or_else(|| audio.iter().find(|a| a.is_default).map(|a| a.index));
    let runtime = number(src, "RunTimeTicks").map_or(0.0, |t| t as f64 / TICKS);
    let play_id = if session.is_empty() { format!("{item_id}-{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis())) } else { session.clone() };
    let play = Play {
        play_id,
        mode: PlayMode::Direct,
        url: stream_url(j, item_id, &source_id, &session),
        item_id: item_id.to_string(),
        media_source_id: source_id.clone(),
        play_session_id: session.clone(),
        start,
        runtime,
        audio_index,
        audio,
        subs,
        ..Play::default()
    };
    Ok((play, Playing { item_id: item_id.to_string(), media_source_id: source_id, play_session_id: session, runtime }))
}

fn report(item_id: &str, media_source_id: &str, play_session_id: &str, position: f64, paused: bool) -> Value {
    serde_json::json!({
        "ItemId": item_id, "MediaSourceId": media_source_id, "PlaySessionId": play_session_id,
        "PositionTicks": (position.max(0.0) * TICKS).round() as u64, "IsPaused": paused, "CanSeek": true, "PlayMethod": "DirectPlay"
    })
}

impl Core {
    fn remember(&self, id: String, playing: Playing) {
        let mut plays = self.plays.lock().unwrap_or_else(|e| e.into_inner());
        plays.retain(|(k, _)| *k != id);
        if plays.len() >= PLAYS_MOST {
            plays.remove(0);
        }
        plays.push((id, playing));
    }

    fn playing(&self, id: &str) -> Option<Playing> {
        self.plays.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|(k, _)| k == id).map(|(_, p)| p.clone())
    }

    fn forget(&self, id: &str) -> Option<Playing> {
        let mut plays = self.plays.lock().unwrap_or_else(|e| e.into_inner());
        let at = plays.iter().position(|(k, _)| k == id)?;
        Some(plays.remove(at).1)
    }
}

impl LibrarySource for Core {
    fn read(&self, cx: &Context) -> Result<LibraryRows> {
        library(cx)
    }
}

impl PlaySource for Core {
    /// A film or an episode, or a series (its episode in progress, else its next one), from `ask.from` or from where Jellyfin has it
    /// stopped. Every file plays directly (`ask.caps` is not read: the TV plays the whole library as it is). Jellyfin hears the start.
    fn open(&self, cx: &Context, ask: &PlayAsk) -> Result<Play> {
        let j = signed(cx)?;
        let mut it = item(cx, &ask.id)?.ok_or_else(|| PluginError::with_code("not-found", "Jellyfin has no such title"))?;
        if it.kind == ItemKind::Series {
            it = next_episode(cx, &it.id)?.ok_or_else(|| PluginError::with_code("not-found", "Nothing left to watch in this series"))?;
        }
        let info = get(cx, &j, &format!("/Items/{}/PlaybackInfo?userId={}", it.id, j.user_id))?;
        // where it was left, as the server has it now: the row the screen drew may be older than the last stop
        let start = match ask.from {
            Some(from) => from.max(0.0),
            None => {
                let ud = get(cx, &j, &format!("/UserItems/{}/UserData?userId={}", it.id, j.user_id)).ok();
                let ticks = ud.as_ref().and_then(|u| number(u, "PlaybackPositionTicks")).or(it.resume_ticks).unwrap_or(0);
                if ud.as_ref().is_some_and(|u| u["Played"].as_bool() == Some(true)) { 0.0 } else { ticks as f64 / TICKS }
            }
        };
        let (play, playing) = play_of(&j, &it.id, &info, start)?;
        if let Err(why) = post(cx, &j, "/Sessions/Playing", &report(&playing.item_id, &playing.media_source_id, &playing.play_session_id, start, false)) {
            cx.log(&format!("the start was not heard: {why}"));
        }
        self.remember(play.play_id.clone(), playing);
        Ok(play)
    }

    /// A text subtitle of the play as WebVTT, from the path `open` gave it (Jellyfin converts SRT and ASS).
    fn subtitle(&self, cx: &Context, play: &Play, path: &str) -> Result<String> {
        let ours = play.subs.iter().any(|s| s.path == path);
        if !ours || !path.starts_with("/Videos/") || path.contains("..") || !path.bytes().all(|b| b.is_ascii_alphanumeric() || b"/-._".contains(&b)) {
            return Err(PluginError::with_code("bad-request", "Not one of this play's subtitles"));
        }
        let j = signed(cx)?;
        let r = ask(cx, &j, "GET", path, None)?;
        let vtt = String::from_utf8_lossy(&r.body).into_owned();
        if !vtt.trim_start_matches('\u{feff}').starts_with("WEBVTT") {
            return Err(PluginError::with_code("upstream", "Jellyfin's subtitle is not WebVTT"));
        }
        Ok(vtt)
    }

    fn progress(&self, cx: &Context, play_id: &str, position: f64, paused: bool) -> Result<()> {
        let p = self.playing(play_id).ok_or_else(|| PluginError::with_code("not-found", "No such play"))?;
        let j = signed(cx)?;
        post(cx, &j, "/Sessions/Playing/Progress", &report(&p.item_id, &p.media_source_id, &p.play_session_id, position, paused))
    }

    /// Jellyfin hears the stop (it keeps the place, or marks it watched past 90 %). `Ok(true)`: watched to the end, so the player asks
    /// for a rating. The play is forgotten even when Jellyfin does not answer.
    fn stop(&self, cx: &Context, play_id: &str, position: f64) -> Result<bool> {
        let p = self.forget(play_id).ok_or_else(|| PluginError::with_code("not-found", "No such play"))?;
        let j = signed(cx)?;
        post(cx, &j, "/Sessions/Playing/Stopped", &report(&p.item_id, &p.media_source_id, &p.play_session_id, position, false))?;
        Ok(p.runtime > 0.0 && position >= p.runtime * PLAYED_AT)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_plugin_api::testing::FakeHost;
    use serde_json::json;

    const SERIES: &str = "5555555555555555555555555555aaaa";
    const EPISODE: &str = "eeeeeeeeeeeeeeeeeeeeeeeeeeee0002";
    const FILM: &str = "ffffffffffffffffffffffffffff0001";
    const SOURCE: &str = "99999999999999999999999999999999";
    const TOKEN: &str = "made0up0token0for0the0tests0000";

    fn signed_in() -> Jellyfin {
        Jellyfin { url: "http://jellyfin.example:8096".into(), user_id: "u1".into(), token: TOKEN.into(), device_id: "com.samrenfrew.lumen-ab12cd34".into(), device: String::new() }
    }

    fn reply(status: u16, v: Value) -> std::result::Result<HttpResponse, String> {
        Ok(HttpResponse { status, body: v.to_string().into_bytes() })
    }

    fn path_of(r: &HttpRequest) -> (String, String) {
        let rest = r.url.strip_prefix("http://jellyfin.example:8096").expect("Jellyfin's own address");
        let (path, q) = rest.split_once('?').unwrap_or((rest, ""));
        (path.to_string(), q.to_string())
    }

    fn film() -> Value {
        json!({"Id": FILM, "Name": "Un Film", "Type": "Movie", "ProductionYear": 2019, "RunTimeTicks": 72_000_000_000u64, "Genres": ["Drame"],
            "ImageTags": {"Primary": "p", "Logo": "l"}, "BackdropImageTags": ["b"], "ProviderIds": {"Tmdb": "603"},
            "RemoteTrailers": [{"Url": "https://www.youtube.com/watch?v=dQw4w9WgXcQ"}], "Path": "/media/films/Un Film.mkv",
            "UserData": {"PlayedPercentage": 40.0, "PlaybackPositionTicks": 28_800_000_000u64, "LastPlayedDate": "2026-11-28T20:00:00Z"}})
    }

    fn episode(id: &str, season: u32, number: u32, last: &str, played: bool) -> Value {
        json!({"Id": id, "Name": format!("Ep {number}"), "Type": "Episode", "SeriesId": SERIES, "SeriesName": "Une Série", "ParentIndexNumber": season, "IndexNumber": number,
            "RunTimeTicks": 31_200_000_000u64, "ImageTags": {"Primary": "still"}, "SeriesPrimaryImageTag": "sp", "ParentBackdropItemId": SERIES, "ParentBackdropImageTags": ["sb"],
            "UserData": {"PlaybackPositionTicks": if played { 0 } else { 7_800_000_000u64 }, "PlayedPercentage": if played { 0.0 } else { 25.0 }, "Played": played, "LastPlayedDate": last}})
    }

    /// A Jellyfin made of the cases the tests need; every call must carry the sign-in.
    fn fake() -> Arc<FakeHost> {
        let host = FakeHost::new();
        host.set_jellyfin(Some(signed_in()));
        host.answer(|r| {
            let auth = r.headers.iter().find(|(k, _)| k == "Authorization").map(|(_, v)| v.clone()).unwrap_or_default();
            if !auth.contains(&format!(r#"Token="{TOKEN}""#)) {
                return reply(401, json!({}));
            }
            let (path, q) = path_of(r);
            match (r.method.as_str(), path.as_str()) {
                ("GET", "/UserItems/Resume") => reply(200, json!({"Items": [film(), episode(EPISODE, 1, 2, "2026-11-20T20:00:00Z", false)]})),
                ("GET", "/Shows/NextUp") if q.contains(&format!("seriesId={SERIES}")) => reply(200, json!({"Items": [episode(EPISODE, 1, 2, "2026-11-20T20:00:00Z", false)]})),
                ("GET", "/Shows/NextUp") => reply(200, json!({"Items": []})),
                // the series' episode 3 was watched to the end after episode 2 was left: episode 2 leaves the row
                ("GET", "/Items") if q.contains("isPlayed=true") => reply(200, json!({"Items": [episode("eeeeeeeeeeeeeeeeeeeeeeeeeeee0003", 1, 3, "2026-11-25T20:00:00Z", true)]})),
                ("GET", "/Items") if q.contains("isPlayed=false") => reply(200, json!({"Items": [film(), {"Id": "abcdefabcdefabcdefabcdefabcdef01", "Name": "Jamais vu", "Type": "Movie"}]})),
                ("GET", "/Items") if q.contains(&format!("ids={SERIES}")) => reply(200, json!({"Items": [{"Id": SERIES, "Name": "Une Série", "Type": "Series"}]})),
                ("GET", "/Items") if q.contains(&format!("ids={FILM}")) => reply(200, json!({"Items": [film()]})),
                ("GET", "/Items") if q.contains("ids=") => reply(200, json!({"Items": []})),
                ("GET", "/Items") => reply(200, json!({"Items": [film()]})),
                ("GET", "/Items/Latest") => reply(200, json!([film()])),
                ("GET", p) if p == format!("/Shows/{SERIES}/Episodes") => reply(
                    200,
                    json!({"Items": [episode("eeeeeeeeeeeeeeeeeeeeeeeeeeee0201", 2, 1, "", false), {"Id": "eeeeeeeeeeeeeeeeeeeeeeeeeeee0000", "Name": "Spécial", "Type": "Episode", "ParentIndexNumber": 0, "IndexNumber": 1},
                        episode("eeeeeeeeeeeeeeeeeeeeeeeeeeee0102", 1, 2, "", false), episode("eeeeeeeeeeeeeeeeeeeeeeeeeeee0101", 1, 1, "", true)]}),
                ),
                ("GET", p) if p.ends_with("/PlaybackInfo") => reply(
                    200,
                    json!({"PlaySessionId": "session1", "MediaSources": [{"Id": SOURCE, "RunTimeTicks": 72_000_000_000u64, "DefaultAudioStreamIndex": 2, "MediaStreams": [
                        {"Type": "Video", "Index": 0, "Codec": "hevc"},
                        {"Type": "Audio", "Index": 1, "Codec": "truehd", "Language": "eng", "DisplayTitle": "English - TrueHD - 7.1"},
                        {"Type": "Audio", "Index": 2, "Codec": "ac3", "Language": "fre", "DisplayTitle": "Français - AC3 - 5.1", "IsDefault": true},
                        {"Type": "Subtitle", "Index": 3, "Codec": "subrip", "Language": "fre", "DisplayTitle": "Français", "IsTextSubtitleStream": true, "IsForced": true},
                        {"Type": "Subtitle", "Index": 4, "Codec": "PGSSUB", "Language": "eng", "IsTextSubtitleStream": false}]}]}),
                ),
                ("GET", p) if p.ends_with("/UserData") && p.contains(FILM) => reply(200, json!({"PlaybackPositionTicks": 30_000_000_000u64, "Played": false})),
                ("GET", p) if p.ends_with("/UserData") => reply(200, json!({"PlaybackPositionTicks": 0, "Played": false})),
                ("GET", p) if p.ends_with("/Stream.vtt") => Ok(HttpResponse { status: 200, body: b"WEBVTT\n\n00:00:01.000 --> 00:00:03.000\nBonjour.\n".to_vec() }),
                ("POST", "/Sessions/Playing" | "/Sessions/Playing/Progress" | "/Sessions/Playing/Stopped") => Ok(HttpResponse { status: 204, body: Vec::new() }),
                _ => reply(404, json!({})),
            }
        });
        host
    }

    #[test]
    fn the_shared_sign_in_is_read_and_an_odd_one_refused() {
        let j = parse(r#"{"url":"http://jellyfin.example:8096/","userId":"u1","token":"abc123","deviceId":"com.samrenfrew.lumen-1"}"#).unwrap();
        assert_eq!((j.url.as_str(), j.token.as_str(), j.device_id.as_str(), j.device.as_str()), ("http://jellyfin.example:8096", "abc123", "com.samrenfrew.lumen-1", ""));
        for odd in [
            r#"{"url":"http://jellyfin.example:8096","userId":"u1","token":"a\"b","deviceId":"d"}"#,
            r#"{"url":"ftp://x","userId":"u1","token":"t","deviceId":"d"}"#,
            r#"{"url":"http://x\" y","userId":"u1","token":"t","deviceId":"d"}"#,
            r#"{"url":"http://x","userId":"u1","token":"t","deviceId":"d","device":"TV\", Token=\"x"}"#,
            r#"{"url":"http://x","userId":"u1","token":"","deviceId":"d"}"#,
            "{}",
            "",
        ] {
            assert_eq!(parse(odd), None, "{odd}");
        }
    }

    #[test]
    fn every_call_names_lumen_native_with_the_web_lumens_device_and_the_token() {
        assert_eq!(auth(&signed_in()), format!(r#"MediaBrowser Client="Lumen Native", Device="LG TV", DeviceId="com.samrenfrew.lumen-ab12cd34", Version="1.0", Token="{TOKEN}""#));
    }

    #[test]
    fn signed_out_nothing_is_asked() {
        let host = fake();
        host.set_jellyfin(None);
        let err = library(&host.context("jellyfin")).unwrap_err();
        assert_eq!(err.code.as_deref(), Some("sign-in"));
        assert!(host.requests().is_empty());
    }

    #[test]
    fn a_search_asks_for_films_and_series_by_name_with_the_words_encoded() {
        let host = fake();
        let found = search(&host.context("jellyfin"), " Amélie & co ").unwrap();
        assert_eq!(found[0].id, FILM);
        let (path, q) = path_of(&host.requests()[0]);
        assert_eq!(path, "/Items");
        assert!(q.contains("includeItemTypes=Movie,Series") && q.contains("searchTerm=Am%C3%A9lie%20%26%20co") && q.contains("limit=20"), "{q}");
    }

    #[test]
    fn a_refused_token_says_sign_in() {
        let host = fake();
        host.set_jellyfin(Some(Jellyfin { token: "anotherToken".into(), ..signed_in() }));
        assert_eq!(resume(&host.context("jellyfin")).unwrap_err().code.as_deref(), Some("sign-in"));
    }

    #[test]
    fn the_library_reads_as_the_webs() {
        let host = fake();
        let rows = library(&host.context("jellyfin")).unwrap();
        // the episode left goes: a later one of its series was watched to the end after it
        assert_eq!(rows.resume.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), [FILM]);
        let f = &rows.resume[0];
        assert_eq!((f.title.as_str(), f.year, f.minutes, f.progress, f.resume_ticks), ("Un Film", Some(2019), Some(120), Some(0.4), Some(28_800_000_000)));
        assert_eq!((f.tmdb_id.as_deref(), f.trailer_youtube_id.as_deref(), f.genres.clone()), (Some("603"), Some("dQw4w9WgXcQ"), vec!["Drame".to_string()]));
        assert_eq!((f.primary_of.as_deref(), f.backdrop_of.as_deref(), f.logo_of.as_deref(), f.still_of.as_deref()), (Some(FILM), Some(FILM), Some(FILM), None));
        assert_eq!(rows.latest.len(), 1);
        assert_eq!(rows.movies.len(), 1);
        // « Not watched yet »: never begun only
        assert_eq!(rows.unwatched.unwrap().iter().map(|i| i.title.as_str()).collect::<Vec<_>>(), ["Jamais vu"]);
        let asked = host.requests();
        assert!(asked.iter().all(|r| r.url.contains("userId=u1") && r.method == "GET"), "{asked:?}");
        assert!(asked.iter().all(|r| !r.url.contains(TOKEN)), "the token goes in the header only");
    }

    #[test]
    fn an_episode_borrows_its_series_poster_and_backdrop_and_keeps_its_still() {
        let it = item_of(&episode(EPISODE, 1, 2, "", false));
        assert_eq!((it.kind, it.title.as_str(), it.subtitle.as_deref()), (ItemKind::Episode, "Une Série", Some("S1 E2 · Ep 2")));
        assert_eq!((it.season, it.episode, it.name.as_deref()), (Some(1), Some(2), Some("Ep 2")));
        assert_eq!((it.primary_of.as_deref(), it.backdrop_of.as_deref(), it.still_of.as_deref()), (Some(SERIES), Some(SERIES), Some(EPISODE)));
    }

    #[test]
    fn the_same_series_in_two_libraries_shows_once() {
        let mut a = item_of(&episode(EPISODE, 1, 2, "2026-11-20T20:00:00Z", false));
        a.series_id = Some("1111111111111111111111111111aaaa".into());
        let b = MediaItem { id: "other".into(), title: "Une serie".into(), last_played: Some("2026-11-21T20:00:00Z".into()), ..a.clone() };
        let row = resume_of(vec![a], vec![b], vec![]);
        assert_eq!(row.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), ["other"]);
    }

    #[test]
    fn episodes_come_by_season_in_order_with_specials_left_out() {
        let host = fake();
        let seasons = episodes(&host.context("jellyfin"), SERIES).unwrap();
        assert_eq!(seasons.iter().map(|s| s.number).collect::<Vec<_>>(), [1, 2]);
        assert_eq!(seasons[0].episodes.iter().map(|e| e.episode.unwrap()).collect::<Vec<_>>(), [1, 2]);
        assert!(seasons[0].episodes[0].played && !seasons[0].episodes[1].played);
        assert_eq!(seasons[0].episodes[1].progress, Some(0.25));
        assert_eq!(seasons[0].episodes[1].minutes, Some(52));
        assert_eq!(episodes(&host.context("jellyfin"), "../Users").unwrap_err().code.as_deref(), Some("bad-request"));
    }

    #[test]
    fn a_film_plays_directly_from_where_jellyfin_has_it_with_apikey_in_the_address() {
        let host = fake();
        let cx = host.context("jellyfin");
        let core = Core::default();
        let play = core.open(&cx, &PlayAsk { id: FILM.into(), ..PlayAsk::default() }).unwrap();
        assert_eq!(play.mode, PlayMode::Direct);
        assert_eq!(play.url, format!("http://jellyfin.example:8096/Videos/{FILM}/stream?static=true&MediaSourceId={SOURCE}&PlaySessionId=session1&ApiKey={TOKEN}"));
        assert!(!play.url.contains("api_key"));
        assert_eq!((play.start, play.runtime, play.audio_index), (3000.0, 7200.0, Some(2)));
        assert_eq!(play.audio.iter().map(|a| (a.index, a.lang.as_str())).collect::<Vec<_>>(), [(1, "eng"), (2, "fre")]);
        // text subtitles only (PGS cannot be drawn: spike h), each with its path
        assert_eq!(play.subs.len(), 1);
        assert_eq!((play.subs[0].index, play.subs[0].is_forced, play.subs[0].path.as_str()), (3, true, format!("/Videos/{FILM}/{SOURCE}/Subtitles/3/0/Stream.vtt").as_str()));
        let started = host.requests().into_iter().find(|r| r.url.ends_with("/Sessions/Playing")).expect("the start is reported");
        let body: Value = serde_json::from_slice(started.body.as_deref().unwrap()).unwrap();
        assert_eq!((body["ItemId"].as_str(), body["PositionTicks"].as_u64(), body["PlaySessionId"].as_str()), (Some(FILM), Some(30_000_000_000), Some("session1")));
        // asked from a second, it starts there
        let from = core.open(&cx, &PlayAsk { id: FILM.into(), from: Some(12.5), ..PlayAsk::default() }).unwrap();
        assert_eq!(from.start, 12.5);
    }

    #[test]
    fn a_series_plays_its_episode_in_progress() {
        let host = fake();
        let play = Core::default().open(&host.context("jellyfin"), &PlayAsk { id: SERIES.into(), ..PlayAsk::default() }).unwrap();
        assert_eq!(play.item_id, EPISODE);
        assert!(play.url.contains(&format!("/Videos/{EPISODE}/stream?static=true")));
    }

    #[test]
    fn a_title_jellyfin_does_not_have_is_not_found() {
        let host = fake();
        let err = Core::default().open(&host.context("jellyfin"), &PlayAsk { id: "0123456789abcdef0123456789abcdef".into(), ..PlayAsk::default() }).unwrap_err();
        assert_eq!(err.code.as_deref(), Some("not-found"));
    }

    #[test]
    fn progress_and_stop_are_reported_and_a_stop_past_90_percent_is_watched() {
        let host = fake();
        let cx = host.context("jellyfin");
        let core = Core::default();
        let play = core.open(&cx, &PlayAsk { id: FILM.into(), ..PlayAsk::default() }).unwrap();
        core.progress(&cx, &play.play_id, 3010.0, true).unwrap();
        let progress = host.last_request().unwrap();
        assert!(progress.url.ends_with("/Sessions/Playing/Progress"));
        let body: Value = serde_json::from_slice(progress.body.as_deref().unwrap()).unwrap();
        assert_eq!((body["IsPaused"].as_bool(), body["PositionTicks"].as_u64(), body["MediaSourceId"].as_str()), (Some(true), Some(30_100_000_000), Some(SOURCE)));
        assert!(core.stop(&cx, &play.play_id, 6600.0).unwrap(), "6600 of 7200 s is past 90 %");
        assert!(host.last_request().unwrap().url.ends_with("/Sessions/Playing/Stopped"));
        assert_eq!(core.stop(&cx, &play.play_id, 10.0).unwrap_err().code.as_deref(), Some("not-found"), "a stopped play is forgotten");
        let again = core.open(&cx, &PlayAsk { id: FILM.into(), ..PlayAsk::default() }).unwrap();
        assert!(!core.stop(&cx, &again.play_id, 3100.0).unwrap());
    }

    #[test]
    fn a_subtitle_is_one_of_the_plays_own() {
        let host = fake();
        let cx = host.context("jellyfin");
        let core = Core::default();
        let play = core.open(&cx, &PlayAsk { id: FILM.into(), ..PlayAsk::default() }).unwrap();
        assert!(core.subtitle(&cx, &play, &play.subs[0].path.clone()).unwrap().starts_with("WEBVTT"));
        assert_eq!(core.subtitle(&cx, &play, "/Users/u1").unwrap_err().code.as_deref(), Some("bad-request"));
        assert_eq!(core.subtitle(&cx, &play, &format!("/Videos/{FILM}/{SOURCE}/Subtitles/4/0/Stream.vtt")).unwrap_err().code.as_deref(), Some("bad-request"));
    }

    #[test]
    fn pictures_are_asked_at_their_drawn_size() {
        let j = signed_in();
        let film = item_of(&film());
        assert_eq!(picture_url(&j, &film, Picture::Poster, 224, 336).as_deref(), Some(format!("http://jellyfin.example:8096/Items/{FILM}/Images/Primary?fillWidth=224&fillHeight=336&quality=90").as_str()));
        assert_eq!(picture_url(&j, &film, Picture::Backdrop, 1280, 720).as_deref(), Some(format!("http://jellyfin.example:8096/Items/{FILM}/Images/Backdrop?fillWidth=1280&fillHeight=720&quality=80").as_str()));
        assert_eq!(picture_url(&j, &film, Picture::Logo, 480, 160).as_deref(), Some(format!("http://jellyfin.example:8096/Items/{FILM}/Images/Logo?maxWidth=480&maxHeight=160&quality=90").as_str()));
        // no Thumb: the backdrop stands for it
        assert!(picture_url(&j, &film, Picture::Thumb, 400, 224).unwrap().contains(&format!("/Items/{FILM}/Images/Backdrop?fillWidth=400&fillHeight=224")));
        let ep = item_of(&episode(EPISODE, 1, 2, "", false));
        assert!(picture_url(&j, &ep, Picture::Still, 400, 224).unwrap().contains(&format!("/Items/{EPISODE}/Images/Primary?")));
        assert!(picture_url(&j, &ep, Picture::Poster, 224, 336).unwrap().contains(&format!("/Items/{SERIES}/Images/Primary?")));
        // a plugin's whole address goes first, sized its own way
        let given = MediaItem { logo_url: Some("https://image.tmdb.org/t/p/original/logo.png".into()), ..film.clone() };
        assert_eq!(picture_url(&j, &given, Picture::Logo, 300, 100).as_deref(), Some("https://image.tmdb.org/t/p/w300/logo.png"));
        assert_eq!(picture_url(&j, &MediaItem::default(), Picture::Poster, 224, 336), None);
        assert!(picture_url(&j, &film, Picture::Poster, 224, 336).is_some_and(|u| !u.contains(TOKEN)));
    }
}
