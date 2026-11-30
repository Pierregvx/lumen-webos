//! What a Lumen Native plugin is, and what it may use (docs/plans/native-films.md section 2, docs/plans/plugins.md). It is the Rust side of
//! the web's `app/src/plugins/api.ts`, one to one: the same hooks, the same shapes, with Rust names.
//!
//! A plugin is Rust compiled into Lumen Native: the build takes the crate that `native/lumen/plugins` links to (gitignored), only with the
//! Cargo feature `plugins`. Nothing is loaded at run time. A plugin uses this crate and nothing else of Lumen, so Lumen's files can change
//! without breaking it.
//!
//! A plugin gives data and actions; Lumen draws them. It has no drawing code, so it cannot break a screen's layout.
//!
//! **Calls block.** Every call into a plugin runs on a worker thread of the registry (`native/lumen/src/plugins.rs`), never on the draw
//! thread, and is cut after 20 s. There is no async runtime: a plugin calls `Context::http` and waits for it. A panic is caught and counted;
//! after 3 panics or cut calls the plugin is set aside until Lumen restarts. An `Err` is the plugin's own answer (its server is off) and is
//! not counted, as a rejected promise on the web.
//!
//! Three hooks are called on the draw thread and must not wait on anything: `default_on`, `settings` and `title_actions`. They read what
//! the plugin already holds. `picture_headers` is called on the pictures' worker and must not wait either.
//!
//! **Version 2** (0.2.0, docs/plans/native-films.md > Plugin API v2) lifted the first freeze, additively where it could: ready-made lines
//! on `Title` (`facts`, `quality_line`, `scores_line`, `awards_line`), a person's `photo` and `about` on `Page`, labelled rows on
//! `LibraryRows::rows`, whole picture addresses on `MediaItem` (`backdrop_url`, `still_url`) with `picture_headers` to sign them, a mood
//! for `LibrarySource::tonight` (its one signature change), and on the player `Play`'s `segments`, `next`, `trickplay`, `title` and
//! `series_id`, `AudioTrack::ordinal`, and `PlaySource::episodes`. Struct literals written for 0.1 need `..Default::default()` where a
//! type gained fields.

use std::fmt;
use std::sync::Arc;

pub use serde_json::Value;

mod films;
mod player;
pub mod testing;

pub use films::*;
pub use player::*;

// ---------- the plugin ----------

/// A plugin. Only `id`, `name` and `description` are required; every hook is optional, and Lumen asks the active plugins in the order they
/// were installed.
pub trait LumenPlugin: Send + Sync + 'static {
    /// lower case, digits and dashes (at most 40): its settings and storage are kept under it
    fn id(&self) -> &'static str;
    fn name(&self) -> &'static str;
    /// one line, shown under its switch in Settings > Plugins
    fn description(&self) -> &'static str;
    /// on before the person has touched its switch (for example: its server is already set). Draw thread: no waiting.
    fn default_on(&self, _cx: &Context) -> bool {
        false
    }
    /// its rows in Settings > Plugins, under its switch, shown while it is on. Draw thread: no waiting.
    fn settings(&self, _cx: &Context) -> Vec<Setting> {
        Vec::new()
    }
    /// called once when it is turned on (at start, or from Settings), on a worker
    fn start(&self, _cx: &Context) -> Result<()> {
        Ok(())
    }
    /// called when it is turned off
    fn stop(&self, _cx: &Context) {}
    /// Lumen came back to the front (another app was used), on a worker
    fn foreground(&self, _cx: &Context) {}
    /// its words in other languages: `&[("fr", "Watch later", "À voir plus tard")]` (Lumen's own table wins)
    fn strings(&self) -> &'static [(&'static str, &'static str, &'static str)] {
        &[]
    }

    // ----- the hook points -----

    /// Films & series' catalog (Discover, search, a title's record, pages, requests): the first plugin that gives one replaces Lumen's own
    /// Seerr calls
    fn catalog(&self) -> Option<&dyn CatalogSource> {
        None
    }
    /// Films & series' library (the Resume row, Recently added, Films, Series): the first plugin that gives one is read before Jellyfin;
    /// when it fails Lumen reads Jellyfin itself
    fn library(&self) -> Option<&dyn LibrarySource> {
        None
    }
    /// where the player keeps the subtitle choice and timing (Lumen keeps its own copy too, used when this one fails)
    fn choices(&self) -> Option<&dyn ChoiceStore> {
        None
    }
    /// where the player gets a subtitle that may still be on its way; none: Lumen fetches it from Jellyfin
    fn subtitles(&self) -> Option<&dyn SubtitleSource> {
        None
    }
    /// what the player plays (the server picks the file, the mode and the place); none: Lumen asks Jellyfin itself. The web's Android-only
    /// `player()` hook, here for Lumen Native's player.
    fn player(&self) -> Option<&dyn PlaySource> {
        None
    }
    /// extra buttons on a title in Films & series, after Lumen's own. Draw thread: no waiting (each button's `run` is called on a worker).
    fn title_actions(&self, _cx: &Context, _t: &TitleRef) -> Vec<TitleAction> {
        Vec::new()
    }
    /// a score was given to a title (Films & series' Rate); `None` is a skip
    fn rated(&self, _cx: &Context, _t: &RatedTitle, _score: Option<u8>) {}
    /// The headers Lumen sends when it fetches a picture whose address this plugin gave (its server's sign-in), or none: the picture is
    /// fetched as it is. Asked for every picture, on the pictures' worker: no waiting. A plugin answers only for its own server's
    /// addresses, so its sign-in never goes elsewhere.
    fn picture_headers(&self, _cx: &Context, _url: &str) -> Vec<(String, String)> {
        Vec::new()
    }
}

/// An id Lumen accepts: lower case, digits and dashes, 1 to 40 of them (as `registry.ts`).
pub fn id_ok(id: &str) -> bool {
    (1..=40).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

// ---------- errors ----------

/// A plugin's own answer that it has nothing (its server is off, a refusal). Not counted as a failure of the plugin.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginError {
    pub message: String,
    /// a short code the screens may read (`sign-in`, `network`, `off`…), as the plugin names it
    pub code: Option<String>,
}

impl PluginError {
    pub fn new(message: impl Into<String>) -> PluginError {
        PluginError { message: message.into(), code: None }
    }
    pub fn with_code(code: impl Into<String>, message: impl Into<String>) -> PluginError {
        PluginError { message: message.into(), code: Some(code.into()) }
    }
}

impl fmt::Display for PluginError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for PluginError {}

impl From<String> for PluginError {
    fn from(message: String) -> PluginError {
        PluginError::new(message)
    }
}

impl From<&str> for PluginError {
    fn from(message: &str) -> PluginError {
        PluginError::new(message)
    }
}

pub type Result<T> = std::result::Result<T, PluginError>;

// ---------- what a plugin may use ----------

/// An HTTP call as a plugin asks for it. Any method and headers; the body is sent as it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HttpRequest {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<Vec<u8>>,
}

/// The server's answer, whatever its status (a 404 comes back here, with its body).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HttpResponse {
    pub status: u16,
    pub body: Vec<u8>,
}

impl HttpResponse {
    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

/// The Jellyfin server Lumen is signed in to.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Jellyfin {
    /// http://host:port, no path
    pub url: String,
    pub user_id: String,
    pub token: String,
    pub device_id: String,
    /// the device's name as Jellyfin shows it
    pub device: String,
}

/// What Lumen gives a plugin, through its `Context`. Lumen has one; the tests have `testing::FakeHost`.
pub trait Host: Send + Sync {
    /// Blocks until the answer (Lumen cuts it after 20 s). `Err` when nothing answered.
    fn http(&self, request: &HttpRequest) -> std::result::Result<HttpResponse, String>;
    fn store_get(&self, plugin: &str, key: &str) -> Option<Value>;
    /// `None` removes the key
    fn store_set(&self, plugin: &str, key: &str, value: Option<Value>);
    fn jellyfin(&self) -> Option<Jellyfin>;
    fn toast(&self, plugin: &str, text: &str, error: bool);
    fn changed(&self, plugin: &str);
    fn t(&self, plugin: &str, text: &str) -> String;
    fn log(&self, plugin: &str, line: &str);
}

/// What a plugin may use of Lumen. Cheap to clone; given to every call.
#[derive(Clone)]
pub struct Context {
    plugin: &'static str,
    host: Arc<dyn Host>,
}

impl Context {
    pub fn new(plugin: &'static str, host: Arc<dyn Host>) -> Context {
        Context { plugin, host }
    }
    /// the plugin this context is for
    pub fn plugin(&self) -> &'static str {
        self.plugin
    }
    /// An HTTP call with any method and headers. Blocks; `Err` when nothing answered.
    pub fn http(&self, method: &str, url: &str, headers: &[(&str, &str)], body: Option<&[u8]>) -> std::result::Result<HttpResponse, String> {
        let request = HttpRequest {
            method: method.to_string(),
            url: url.to_string(),
            headers: headers.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
            body: body.map(<[u8]>::to_vec),
        };
        self.host.http(&request)
    }
    /// the plugin's own storage, kept under its id
    pub fn store_get(&self, key: &str) -> Option<Value> {
        self.host.store_get(self.plugin, key).filter(|v| !v.is_null())
    }
    pub fn store_get_str(&self, key: &str) -> Option<String> {
        self.store_get(key).and_then(|v| v.as_str().map(str::to_string)).filter(|s| !s.is_empty())
    }
    /// `None` (or `Value::Null`) removes the key
    pub fn store_set(&self, key: &str, value: Option<Value>) {
        self.host.store_set(self.plugin, key, value.filter(|v| !v.is_null()))
    }
    /// the Jellyfin server Lumen is signed in to, or none
    pub fn jellyfin(&self) -> Option<Jellyfin> {
        self.host.jellyfin()
    }
    /// a short message at the foot of the screen
    pub fn toast(&self, text: &str, error: bool) {
        self.host.toast(self.plugin, text, error)
    }
    /// the plugin's data changed: the screens read their plugin parts again
    pub fn changed(&self) {
        self.host.changed(self.plugin)
    }
    /// Lumen's translation of a text (with the plugin's own strings)
    pub fn t(&self, text: &str) -> String {
        self.host.t(self.plugin, text)
    }
    /// a line in Lumen's log, under the plugin's id
    pub fn log(&self, line: &str) {
        self.host.log(self.plugin, line)
    }
}

// ---------- Settings > Plugins ----------

pub type SetText = Arc<dyn Fn(&Context, &str) -> Option<String> + Send + Sync>;
pub type SetToggle = Arc<dyn Fn(&Context, bool) + Send + Sync>;
pub type RunSetting = Arc<dyn Fn(&Context) + Send + Sync>;

/// A row in Settings > Plugins. Its values are read when `settings()` is called; a change calls `set` or `run` on a worker.
#[derive(Clone)]
pub struct Setting {
    pub id: String,
    pub label: String,
    pub description: String,
    pub kind: SettingKind,
}

#[derive(Clone)]
pub enum SettingKind {
    /// `set` returns an error to show, or none
    Text { placeholder: Option<String>, value: String, value_text: Option<String>, set: SetText },
    Toggle { value: bool, set: SetToggle },
    Action { value_text: Option<String>, run: RunSetting },
}

impl fmt::Debug for Setting {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let kind = match &self.kind {
            SettingKind::Text { value, .. } => format!("text {value:?}"),
            SettingKind::Toggle { value, .. } => format!("toggle {value}"),
            SettingKind::Action { value_text, .. } => format!("action {value_text:?}"),
        };
        write!(f, "Setting({}: {kind})", self.id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_as_the_web_registry_takes_them() {
        assert!(id_ok("cinepierro"));
        assert!(id_ok("my-plugin-2"));
        assert!(!id_ok(""));
        assert!(!id_ok("Cine"));
        assert!(!id_ok("a b"));
        assert!(!id_ok(&"a".repeat(41)));
    }

    #[test]
    fn the_context_speaks_for_its_plugin() {
        let host = testing::FakeHost::new();
        let cx = host.context("hello");
        cx.store_set("server", Some(Value::from("http://cine.example:8787")));
        assert_eq!(cx.store_get_str("server").as_deref(), Some("http://cine.example:8787"));
        assert_eq!(host.context("other").store_get("server"), None);
        cx.store_set("server", Some(Value::Null));
        assert_eq!(cx.store_get("server"), None);
        cx.toast("Hi", false);
        cx.changed();
        assert_eq!(host.toasts(), vec![("hello".to_string(), "Hi".to_string(), false)]);
        assert_eq!(host.changes(), 1);
    }
}
