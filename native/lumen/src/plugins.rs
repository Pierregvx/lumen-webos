// The plugin registry (docs/plans/native-films.md section 2, the Rust side of app/src/plugins/registry.ts): which plugins are installed,
// which are on, and every call into one, guarded.
//
// A plugin is a Rust module built in with the Cargo feature `plugins` (build.rs writes plugins_list.rs from the crate `native/lumen/plugins`
// links to, or LUMEN_NATIVE_PLUGINS). Without the feature the list is empty and Lumen is the plain public launcher.
//
// Isolation, as on the web:
// - every call runs on a worker thread of the plugin's (at most WORKERS at once, the rest wait their turn), never on the draw thread;
// - a call that has not answered after 20 s is cut: its `then` hears Failed, and its late answer is dropped;
// - a panic is caught (the release profile unwinds for this) and the screen goes on without it;
// - after 3 panics or cut calls the plugin is set aside until Lumen restarts;
// - an Err is the plugin's own answer (its server is off) and is not counted.
// The few hooks called on the draw thread (default_on, settings, title_actions, request_offer) go through `guard`: a panic is caught and
// counted, and the fallback is used.
//
// The parts the screens call are used by the Films lots (U1 and after); until then only `start` is called, from main.rs.
#![allow(dead_code)]

use lumen_plugin_api::{
    CatalogSource, ChoiceStore, Context, Host, HttpRequest, HttpResponse, Jellyfin, LibrarySource, LumenPlugin, PlaySource, PluginError,
    Run, Setting, SubtitleSource, TitleAction, TitleRef, Value,
};
use std::collections::{HashMap, VecDeque};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant};

mod list {
    include!(concat!(env!("OUT_DIR"), "/plugins_list.rs"));
}

const TIMEOUT: Duration = Duration::from_secs(20);
const MAX_FAILURES: u32 = 3;
/// calls of one plugin running at once; more wait their turn
const WORKERS: usize = 4;
const WORKER_STACK: usize = 512 * 1024;
const SWITCHES_FILE: &str = "plugins.json";
/// the Jellyfin sign-in the web Lumen shares (lot F2 copies it into the store from /var/lib/homehook/)
const JELLYFIN_FILE: &str = "jellyfin.json";

/// What became of a call.
pub enum Outcome<T> {
    Done(T),
    /// the plugin's own answer that it has nothing (not counted)
    Refused(PluginError),
    /// it panicked, was cut, or the plugin is off or set aside
    Failed(String),
}

impl<T> Outcome<T> {
    pub fn ok(self) -> Option<T> {
        match self {
            Outcome::Done(v) => Some(v),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hook {
    Catalog,
    Library,
    Choices,
    Subtitles,
    Player,
}

/// A plugin as Settings > Plugins lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub on: bool,
    pub set_aside: bool,
}

/// Where the person's switches are kept ({id: on}).
pub trait Switches: Send + Sync {
    fn read(&self) -> HashMap<String, bool>;
    fn write(&self, all: &HashMap<String, bool>);
}

type Job = Box<dyn FnOnce() + Send>;
type Log = Arc<dyn Fn(&str, &str) + Send + Sync>;

struct Entry {
    plugin: Arc<dyn LumenPlugin>,
    cx: Context,
    failures: AtomicU32,
    started: AtomicBool,
    work: Mutex<(usize, VecDeque<Job>)>,
    max_failures: u32,
    log: Log,
}

impl Entry {
    fn id(&self) -> &'static str {
        self.plugin.id()
    }

    fn set_aside(&self) -> bool {
        self.failures.load(Ordering::SeqCst) >= self.max_failures
    }

    fn failed(&self, what: &str, why: &str) {
        let n = self.failures.fetch_add(1, Ordering::SeqCst) + 1;
        (self.log)(self.id(), &format!("{what}: {why}"));
        if n == self.max_failures {
            (self.log)(self.id(), &format!("set aside until Lumen restarts ({n} failures)"));
            self.cx.changed();
        }
    }

    fn submit(self: &Arc<Self>, job: Job) {
        let mut work = self.work.lock().unwrap_or_else(|e| e.into_inner());
        work.1.push_back(job);
        if work.0 >= WORKERS {
            return;
        }
        work.0 += 1;
        let entry = self.clone();
        let spawned = std::thread::Builder::new().name(format!("plugin-{}", self.id())).stack_size(WORKER_STACK).spawn(move || loop {
            let job = {
                let mut work = entry.work.lock().unwrap_or_else(|e| e.into_inner());
                match work.1.pop_front() {
                    Some(job) => job,
                    None => {
                        work.0 -= 1;
                        return;
                    }
                }
            };
            job();
        });
        if spawned.is_err() {
            work.0 -= 1;
            (self.log)(self.id(), "no worker thread (the call waits, and is cut)");
        }
    }
}

/// Cuts the calls that have not answered in time: one thread, a list of deadlines.
struct Watchdog {
    due: Mutex<Vec<(Instant, Job)>>,
    bell: Condvar,
}

impl Watchdog {
    fn new() -> Arc<Watchdog> {
        let dog = Arc::new(Watchdog { due: Mutex::new(Vec::new()), bell: Condvar::new() });
        let watching = dog.clone();
        let _ = std::thread::Builder::new().name("plugin-watchdog".into()).stack_size(64 * 1024).spawn(move || watching.watch());
        dog
    }

    fn at(&self, when: Instant, job: Job) {
        self.due.lock().unwrap_or_else(|e| e.into_inner()).push((when, job));
        self.bell.notify_one();
    }

    fn watch(&self) {
        let mut due = self.due.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            let now = Instant::now();
            let (ripe, waiting): (Vec<_>, Vec<_>) = std::mem::take(&mut *due).into_iter().partition(|(when, _)| *when <= now);
            *due = waiting;
            if !ripe.is_empty() {
                drop(due);
                for (_, job) in ripe {
                    job();
                }
                due = self.due.lock().unwrap_or_else(|e| e.into_inner());
                continue;
            }
            due = match due.iter().map(|(when, _)| *when).min() {
                Some(next) => self.bell.wait_timeout(due, next.saturating_duration_since(now)).unwrap_or_else(|e| e.into_inner()).0,
                None => self.bell.wait(due).unwrap_or_else(|e| e.into_inner()),
            };
        }
    }
}

fn panic_text(payload: Box<dyn std::any::Any + Send>) -> String {
    payload.downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| payload.downcast_ref::<String>().cloned()).unwrap_or_else(|| "panic".into())
}

pub struct Registry {
    entries: Vec<Arc<Entry>>,
    switches: Box<dyn Switches>,
    timeout: Duration,
    watchdog: Arc<Watchdog>,
    log: Log,
}

impl Registry {
    /// The installed plugins, in order. A bad or taken id is left out (logged).
    pub fn new(installed: Vec<Arc<dyn LumenPlugin>>, host: Arc<dyn Host>, switches: Box<dyn Switches>, timeout: Duration, log: Log) -> Registry {
        let mut entries: Vec<Arc<Entry>> = Vec::new();
        for plugin in installed {
            let id = plugin.id();
            if !lumen_plugin_api::id_ok(id) || entries.iter().any(|e| e.id() == id) {
                log(id, "not installed: a bad or taken id");
                continue;
            }
            entries.push(Arc::new(Entry {
                cx: Context::new(id, host.clone()),
                plugin,
                failures: AtomicU32::new(0),
                started: AtomicBool::new(false),
                work: Mutex::new((0, VecDeque::new())),
                max_failures: MAX_FAILURES,
                log: log.clone(),
            }));
        }
        Registry { entries, switches, timeout, watchdog: Watchdog::new(), log }
    }

    fn entry(&self, id: &str) -> Option<&Arc<Entry>> {
        self.entries.iter().find(|e| e.id() == id)
    }

    /// every installed plugin, on or off
    pub fn list(&self) -> Vec<Listed> {
        self.entries
            .iter()
            .map(|e| Listed { id: e.id(), name: e.plugin.name(), description: e.plugin.description(), on: self.is_on(e.id()), set_aside: e.set_aside() })
            .collect()
    }

    pub fn is_on(&self, id: &str) -> bool {
        if self.entry(id).is_none() {
            return false;
        }
        match self.switches.read().get(id) {
            Some(on) => *on,
            None => self.guard(id, "default_on", |p, cx| p.default_on(cx), false),
        }
    }

    /// the plugin is set aside for this session
    pub fn set_aside(&self, id: &str) -> bool {
        self.entry(id).is_some_and(|e| e.set_aside())
    }

    /// the plugins that are on and not set aside, in order
    pub fn active(&self) -> Vec<&'static str> {
        self.entries.iter().filter(|e| !e.set_aside() && self.is_on(e.id())).map(|e| e.id()).collect()
    }

    /// The person's switch in Settings > Plugins: kept, and the plugin started or stopped.
    pub fn set_on(&self, id: &str, on: bool) {
        let Some(e) = self.entry(id) else { return };
        let mut all = self.switches.read();
        all.insert(id.to_string(), on);
        self.switches.write(&all);
        if on {
            self.start_one(e);
        } else if e.started.swap(false, Ordering::SeqCst) {
            self.call(id, "stop", |p, cx| Ok(p.stop(cx)), |_| ());
        }
        e.cx.changed();
    }

    /// Starts every plugin that is on (Lumen calls it once, at start).
    pub fn start_all(&self) {
        for e in &self.entries {
            if self.is_on(e.id()) {
                self.start_one(e);
            }
        }
    }

    fn start_one(&self, e: &Arc<Entry>) {
        if e.set_aside() || e.started.swap(true, Ordering::SeqCst) {
            return;
        }
        let log = self.log.clone();
        self.call(e.id(), "start", |p, cx| p.start(cx), move |outcome| {
            if let Outcome::Refused(why) = outcome {
                log("start", &why.message);
            }
        });
    }

    /// Runs a plugin's quick hook here (on the draw thread): a panic is caught, logged and counted, and `fallback` is returned instead.
    pub fn guard<T>(&self, id: &str, what: &str, f: impl FnOnce(&dyn LumenPlugin, &Context) -> T, fallback: T) -> T {
        let Some(e) = self.entry(id) else { return fallback };
        if e.set_aside() {
            return fallback;
        }
        match catch_unwind(AssertUnwindSafe(|| f(&*e.plugin, &e.cx))) {
            Ok(v) => v,
            Err(payload) => {
                e.failed(what, &panic_text(payload));
                fallback
            }
        }
    }

    /// Runs `f` on one of the plugin's workers, and gives `then` what became of it (on that worker, or on the watchdog's thread when it
    /// was cut: `then` posts to the draw thread itself).
    pub fn call<T: Send + 'static>(
        &self,
        id: &str,
        what: &str,
        f: impl FnOnce(&dyn LumenPlugin, &Context) -> lumen_plugin_api::Result<T> + Send + 'static,
        then: impl FnOnce(Outcome<T>) + Send + 'static,
    ) {
        let Some(e) = self.entry(id) else { return then(Outcome::Failed(format!("{id} is not installed"))) };
        if e.set_aside() {
            return then(Outcome::Failed(format!("{} is set aside", e.plugin.name())));
        }
        type Then<T> = Box<dyn FnOnce(Outcome<T>) + Send>;
        let slot: Arc<Mutex<Option<Then<T>>>> = Arc::new(Mutex::new(Some(Box::new(then))));
        let what = what.to_string();
        let answer = |slot: &Mutex<Option<Then<T>>>, outcome: Outcome<T>, log: &Log| -> bool {
            let Some(then) = slot.lock().unwrap_or_else(|e| e.into_inner()).take() else { return false };
            if let Err(payload) = catch_unwind(AssertUnwindSafe(|| then(outcome))) {
                log("lumen", &format!("a plugin answer's reader: {}", panic_text(payload)));
            }
            true
        };
        let (cut_slot, cut_entry, cut_what, cut_log) = (slot.clone(), e.clone(), what.clone(), self.log.clone());
        let seconds = self.timeout.as_secs_f32();
        self.watchdog.at(
            Instant::now() + self.timeout,
            Box::new(move || {
                let name = cut_entry.plugin.name();
                if answer(&cut_slot, Outcome::Failed(format!("{name} did not answer")), &cut_log) {
                    cut_entry.failed(&cut_what, &format!("no answer after {seconds} s"));
                }
            }),
        );
        let (entry, log) = (e.clone(), self.log.clone());
        e.submit(Box::new(move || {
            let outcome = match catch_unwind(AssertUnwindSafe(|| f(&*entry.plugin, &entry.cx))) {
                Ok(Ok(v)) => Outcome::Done(v),
                Ok(Err(why)) => Outcome::Refused(why),
                Err(payload) => {
                    let why = panic_text(payload);
                    if slot.lock().unwrap_or_else(|e| e.into_inner()).is_some() {
                        entry.failed(&what, &why);
                    }
                    Outcome::Failed(format!("{} failed", entry.plugin.name()))
                }
            };
            if !answer(&slot, outcome, &log) {
                log(entry.id(), &format!("{what}: answered after it was cut"));
            }
        }));
    }

    /// The first active plugin that gives this hook.
    pub fn first(&self, hook: Hook) -> Option<&'static str> {
        self.active().into_iter().find(|id| {
            self.guard(
                id,
                "hook",
                |p, _| match hook {
                    Hook::Catalog => p.catalog().is_some(),
                    Hook::Library => p.library().is_some(),
                    Hook::Choices => p.choices().is_some(),
                    Hook::Subtitles => p.subtitles().is_some(),
                    Hook::Player => p.player().is_some(),
                },
                false,
            )
        })
    }

    /// Calls the first active catalog; false when no plugin gives one (Lumen uses its own).
    pub fn catalog<T: Send + 'static>(
        &self,
        what: &str,
        f: impl FnOnce(&dyn CatalogSource, &Context) -> lumen_plugin_api::Result<T> + Send + 'static,
        then: impl FnOnce(Outcome<T>) + Send + 'static,
    ) -> bool {
        self.on_first(Hook::Catalog, what, move |p, cx| p.catalog().map_or_else(|| Err(gone()), |s| f(s, cx)), then)
    }

    pub fn library<T: Send + 'static>(
        &self,
        what: &str,
        f: impl FnOnce(&dyn LibrarySource, &Context) -> lumen_plugin_api::Result<T> + Send + 'static,
        then: impl FnOnce(Outcome<T>) + Send + 'static,
    ) -> bool {
        self.on_first(Hook::Library, what, move |p, cx| p.library().map_or_else(|| Err(gone()), |s| f(s, cx)), then)
    }

    pub fn choices<T: Send + 'static>(
        &self,
        what: &str,
        f: impl FnOnce(&dyn ChoiceStore, &Context) -> lumen_plugin_api::Result<T> + Send + 'static,
        then: impl FnOnce(Outcome<T>) + Send + 'static,
    ) -> bool {
        self.on_first(Hook::Choices, what, move |p, cx| p.choices().map_or_else(|| Err(gone()), |s| f(s, cx)), then)
    }

    pub fn subtitles<T: Send + 'static>(
        &self,
        what: &str,
        f: impl FnOnce(&dyn SubtitleSource, &Context) -> lumen_plugin_api::Result<T> + Send + 'static,
        then: impl FnOnce(Outcome<T>) + Send + 'static,
    ) -> bool {
        self.on_first(Hook::Subtitles, what, move |p, cx| p.subtitles().map_or_else(|| Err(gone()), |s| f(s, cx)), then)
    }

    pub fn player<T: Send + 'static>(
        &self,
        what: &str,
        f: impl FnOnce(&dyn PlaySource, &Context) -> lumen_plugin_api::Result<T> + Send + 'static,
        then: impl FnOnce(Outcome<T>) + Send + 'static,
    ) -> bool {
        self.on_first(Hook::Player, what, move |p, cx| p.player().map_or_else(|| Err(gone()), |s| f(s, cx)), then)
    }

    fn on_first<T: Send + 'static>(
        &self,
        hook: Hook,
        what: &str,
        f: impl FnOnce(&dyn LumenPlugin, &Context) -> lumen_plugin_api::Result<T> + Send + 'static,
        then: impl FnOnce(Outcome<T>) + Send + 'static,
    ) -> bool {
        let Some(id) = self.first(hook) else { return false };
        self.call(id, what, f, then);
        true
    }

    /// a plugin's rows in Settings > Plugins (guarded, here)
    pub fn settings(&self, id: &str) -> Vec<Setting> {
        self.guard(id, "settings", |p, cx| p.settings(cx), Vec::new())
    }

    /// Every active plugin's buttons on a title, with the plugin each is from.
    pub fn title_actions(&self, t: &TitleRef) -> Vec<(&'static str, TitleAction)> {
        let mut all = Vec::new();
        for id in self.active() {
            let list = self.guard(id, "title_actions", |p, cx| p.title_actions(cx, t), Vec::new());
            all.extend(list.into_iter().filter(|a| !a.label.is_empty()).map(|a| (id, a)));
        }
        all
    }

    /// A button's `run` (an action, a page action, a form's Send, a choice's pick wrapped by the screen), on the plugin's worker.
    pub fn run(&self, id: &str, what: &str, run: Run, then: impl FnOnce(Outcome<lumen_plugin_api::ActionResult>) + Send + 'static) {
        self.call(id, what, move |_, cx| run(cx), then);
    }

    /// A score was given: every active plugin is told; what they do is theirs.
    pub fn rated(&self, t: &lumen_plugin_api::RatedTitle, score: Option<u8>) {
        for id in self.active() {
            let t = t.clone();
            self.call(id, "rated", move |p, cx| Ok(p.rated(cx, &t, score)), |_| ());
        }
    }

    /// Lumen came back to the front.
    pub fn foreground(&self) {
        for id in self.active() {
            self.call(id, "foreground", |p, cx| Ok(p.foreground(cx)), |_| ());
        }
    }
}

fn gone() -> PluginError {
    PluginError::new("the plugin no longer gives this")
}

// ---------- Lumen's own registry ----------

static REGISTRY: OnceLock<Registry> = OnceLock::new();
static CHANGES: AtomicU64 = AtomicU64::new(0);
static LANGUAGE: RwLock<&'static str> = RwLock::new("en");

/// Lumen's registry, once `start` ran.
pub fn registry() -> Option<&'static Registry> {
    REGISTRY.get()
}

/// Counts the plugins' `changed()`: a screen that drew plugin parts at another count reads them again.
pub fn changes() -> u64 {
    CHANGES.load(Ordering::SeqCst)
}

/// The language the plugins' own strings are read in (`fr`…); English until Lumen Native has its language setting.
pub fn set_language(lang: &'static str) {
    *LANGUAGE.write().unwrap_or_else(|e| e.into_inner()) = lang;
}

/// Builds the registry from the plugins built in, and starts those that are on. Nothing happens without the `plugins` feature.
pub fn start() {
    let installed = list::installed();
    if installed.is_empty() {
        return;
    }
    let strings = installed.iter().map(|p| (p.id(), p.strings())).collect();
    let host = Arc::new(LumenHost { strings, stores: Mutex::new(HashMap::new()) });
    let log: Log = Arc::new(|id: &str, line: &str| crate::note!("plugin {id}: {line}"));
    let names: Vec<&str> = installed.iter().map(|p| p.id()).collect();
    crate::note!("plugins: {}", names.join(", "));
    let registry = REGISTRY.get_or_init(|| Registry::new(installed, host, Box::new(StoreSwitches), TIMEOUT, log));
    registry.start_all();
}

struct StoreSwitches;

impl Switches for StoreSwitches {
    fn read(&self) -> HashMap<String, bool> {
        crate::store::read(SWITCHES_FILE).and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default()
    }
    fn write(&self, all: &HashMap<String, bool>) {
        let _ = crate::store::write(SWITCHES_FILE, serde_json::to_string(all).unwrap_or_default().as_bytes());
    }
}

type Strings = &'static [(&'static str, &'static str, &'static str)];

struct LumenHost {
    strings: HashMap<&'static str, Strings>,
    /// each plugin's storage, `plugin-<id>.json` in the store, read once
    stores: Mutex<HashMap<String, serde_json::Map<String, Value>>>,
}

fn store_file(plugin: &str) -> String {
    format!("plugin-{plugin}.json")
}

impl Host for LumenHost {
    fn http(&self, request: &HttpRequest) -> Result<HttpResponse, String> {
        http_call(request)
    }

    fn store_get(&self, plugin: &str, key: &str) -> Option<Value> {
        let mut stores = self.stores.lock().unwrap_or_else(|e| e.into_inner());
        let store = stores.entry(plugin.to_string()).or_insert_with(|| read_store(plugin));
        store.get(key).cloned()
    }

    fn store_set(&self, plugin: &str, key: &str, value: Option<Value>) {
        let mut stores = self.stores.lock().unwrap_or_else(|e| e.into_inner());
        let store = stores.entry(plugin.to_string()).or_insert_with(|| read_store(plugin));
        match value {
            Some(v) => store.insert(key.to_string(), v),
            None => store.remove(key),
        };
        let text = Value::Object(store.clone()).to_string();
        if !crate::store::write(&store_file(plugin), text.as_bytes()) {
            crate::note!("plugin {plugin}: its storage was not written");
        }
    }

    fn jellyfin(&self) -> Option<Jellyfin> {
        jellyfin_of(&crate::store::read(JELLYFIN_FILE)?)
    }

    fn toast(&self, _plugin: &str, text: &str, error: bool) {
        crate::toast(text.to_string(), error);
    }

    fn changed(&self, _plugin: &str) {
        CHANGES.fetch_add(1, Ordering::SeqCst);
        crate::wake();
    }

    fn t(&self, plugin: &str, text: &str) -> String {
        let lang = *LANGUAGE.read().unwrap_or_else(|e| e.into_inner());
        translate(self.strings.get(plugin).copied().unwrap_or(&[]), lang, text)
    }

    fn log(&self, plugin: &str, line: &str) {
        crate::note!("plugin {plugin}: {line}");
    }
}

fn read_store(plugin: &str) -> serde_json::Map<String, Value> {
    match crate::store::read(&store_file(plugin)).and_then(|text| serde_json::from_str(&text).ok()) {
        Some(Value::Object(map)) => map,
        _ => serde_json::Map::new(),
    }
}

/// A plugin's word in `lang`, or the word itself.
fn translate(strings: Strings, lang: &str, text: &str) -> String {
    strings.iter().find(|(l, from, _)| *l == lang && *from == text).map_or(text, |(_, _, to)| to).to_string()
}

/// The web Lumen's Jellyfin sign-in ({url, userId, token, deviceId, device?}); none when a part is missing or odd.
fn jellyfin_of(text: &str) -> Option<Jellyfin> {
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
    let url_ok = (j.url.starts_with("http://") || j.url.starts_with("https://")) && j.url.len() <= 256 && j.url.bytes().all(|b| b > b' ' && b < 0x7f);
    (url_ok && plain(&j.user_id) && plain(&j.token) && plain(&j.device_id)).then_some(j)
}

// ---------- HTTP for plugins ----------

extern "C" {
    fn lumen_http_call(
        method: *const std::ffi::c_char,
        url: *const std::ffi::c_char,
        header_lines: *const std::ffi::c_char,
        body: *const u8,
        body_len: usize,
        data: *mut *mut u8,
        len: *mut usize,
    ) -> std::ffi::c_long;
    fn lumen_http_free(data: *mut u8);
}

const URL_MOST: usize = 4096;

/// A plugin's HTTP call through curl (http.c, 20 s, 32 MB at most). A method, a header or an address that could carry another header or
/// line is refused before it leaves.
pub fn http_call(request: &HttpRequest) -> Result<HttpResponse, String> {
    use std::ffi::CString;
    let token = |s: &str| !s.is_empty() && s.len() <= 64 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b));
    if !token(&request.method) || !request.method.bytes().all(|b| b.is_ascii_uppercase()) {
        return Err("refused: the method".into());
    }
    let url = &request.url;
    if !(url.starts_with("http://") || url.starts_with("https://")) || url.len() > URL_MOST || !url.bytes().all(|b| b > b' ' && b < 0x7f) {
        return Err("refused: the address".into());
    }
    let mut lines = String::new();
    for (name, value) in &request.headers {
        if !token(name) || value.len() > 4096 || value.bytes().any(|b| b < b' ' || b == 0x7f) {
            return Err(format!("refused: the header {name:?}"));
        }
        lines.push_str(&format!("{name}: {value}\n"));
    }
    let (method, url, lines) = (CString::new(request.method.as_str()), CString::new(url.as_str()), CString::new(lines));
    let (Ok(method), Ok(url), Ok(lines)) = (method, url, lines) else { return Err("refused".into()) };
    let (body, body_len) = request.body.as_ref().map_or((std::ptr::null(), 0), |b| (b.as_ptr(), b.len()));
    let (mut data, mut len) = (std::ptr::null_mut(), 0usize);
    let status = unsafe { lumen_http_call(method.as_ptr(), url.as_ptr(), lines.as_ptr(), body, body_len, &mut data, &mut len) };
    let bytes = if data.is_null() { Vec::new() } else { unsafe { std::slice::from_raw_parts(data, len) }.to_vec() };
    if !data.is_null() {
        unsafe { lumen_http_free(data) }
    }
    if !(100..1000).contains(&status) {
        return Err("nothing answered".into());
    }
    Ok(HttpResponse { status: status as u16, body: bytes })
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_plugin_api::testing::FakeHost;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::sync::mpsc;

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

    /// A plugin for the tests: on by itself, a catalog that answers, refuses, panics or hangs as its name says.
    struct Test {
        id: &'static str,
        on: bool,
        with_catalog: bool,
        starts: AtomicU32,
    }

    impl LumenPlugin for Test {
        fn id(&self) -> &'static str {
            self.id
        }
        fn name(&self) -> &'static str {
            "Test"
        }
        fn description(&self) -> &'static str {
            "A test plugin"
        }
        fn default_on(&self, _cx: &Context) -> bool {
            self.on
        }
        fn start(&self, _cx: &Context) -> lumen_plugin_api::Result<()> {
            self.starts.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
        fn strings(&self) -> Strings {
            &[("fr", "Watch later", "À voir plus tard")]
        }
        fn catalog(&self) -> Option<&dyn CatalogSource> {
            self.with_catalog.then_some(self as &dyn CatalogSource)
        }
        fn title_actions(&self, _cx: &Context, t: &TitleRef) -> Vec<TitleAction> {
            if t.title == "boom" {
                panic!("no buttons for this one");
            }
            vec![TitleAction { id: "hi".into(), label: "Hello".into(), run: Arc::new(|_| Ok(lumen_plugin_api::ActionResult::toast("Hello"))) }]
        }
    }

    impl CatalogSource for Test {
        fn discover(&self, _cx: &Context, out: &mut dyn FnMut(lumen_plugin_api::Discovered)) -> lumen_plugin_api::Result<()> {
            out(lumen_plugin_api::Discovered::ForYou(None));
            Ok(())
        }
        fn search(&self, _cx: &Context, text: &str) -> lumen_plugin_api::Result<Vec<lumen_plugin_api::Title>> {
            match text {
                "off" => Err(PluginError::with_code("off", "The server is off")),
                "panic" => panic!("a bug in the plugin"),
                "hang" => {
                    std::thread::sleep(Duration::from_millis(400));
                    Ok(Vec::new())
                }
                _ => Ok(vec![lumen_plugin_api::Title { title: text.to_string(), ..Default::default() }]),
            }
        }
        fn title(&self, _cx: &Context, _t: &TitleRef) -> lumen_plugin_api::Result<lumen_plugin_api::Title> {
            Err("none".into())
        }
        fn page(&self, _cx: &Context, _page: &lumen_plugin_api::PageRef) -> lumen_plugin_api::Result<lumen_plugin_api::Page> {
            Err("none".into())
        }
        fn platforms(&self, _cx: &Context) -> lumen_plugin_api::Result<Vec<lumen_plugin_api::Tile>> {
            Ok(Vec::new())
        }
        fn request(
            &self,
            _cx: &Context,
            _t: &lumen_plugin_api::Title,
            _seasons: Option<&[u32]>,
            _options: lumen_plugin_api::RequestOptions,
        ) -> lumen_plugin_api::Result<lumen_plugin_api::Requested> {
            Ok(lumen_plugin_api::Requested::Done)
        }
        fn requests_mine(&self, _cx: &Context) -> lumen_plugin_api::Result<Vec<lumen_plugin_api::Title>> {
            Ok(Vec::new())
        }
    }

    fn test_plugin(id: &'static str, on: bool, with_catalog: bool) -> Arc<Test> {
        Arc::new(Test { id, on, with_catalog, starts: AtomicU32::new(0) })
    }

    struct Setup {
        registry: Registry,
        lines: Arc<Mutex<Vec<String>>>,
        switches: Arc<Memory>,
    }

    fn setup(plugins: Vec<Arc<dyn LumenPlugin>>, timeout_ms: u64) -> Setup {
        let lines = Arc::new(Mutex::new(Vec::new()));
        let kept = lines.clone();
        let log: Log = Arc::new(move |id: &str, line: &str| kept.lock().unwrap().push(format!("{id}: {line}")));
        let switches = Arc::new(Memory::default());
        let registry = Registry::new(plugins, FakeHost::new(), Box::new(switches.clone()), Duration::from_millis(timeout_ms), log);
        Setup { registry, lines, switches }
    }

    /// a call's outcome, waited for here
    fn search(r: &Registry, text: &str) -> Outcome<Vec<lumen_plugin_api::Title>> {
        let (tx, rx) = mpsc::channel();
        let text = text.to_string();
        assert!(r.catalog("search", move |c, cx| c.search(cx, &text), move |o| tx.send(o).unwrap()));
        rx.recv_timeout(Duration::from_secs(5)).expect("an answer")
    }

    #[test]
    fn an_answer_passes_and_a_refusal_is_not_counted() {
        let s = setup(vec![test_plugin("cine", true, true)], 2000);
        assert!(matches!(search(&s.registry, "Dune"), Outcome::Done(ref t) if t[0].title == "Dune"));
        for _ in 0..5 {
            assert!(matches!(search(&s.registry, "off"), Outcome::Refused(ref e) if e.code.as_deref() == Some("off")));
        }
        assert!(!s.registry.set_aside("cine"));
    }

    #[test]
    fn a_panic_is_caught_and_three_set_the_plugin_aside() {
        let s = setup(vec![test_plugin("cine", true, true)], 2000);
        for _ in 0..2 {
            assert!(matches!(search(&s.registry, "panic"), Outcome::Failed(_)));
        }
        assert!(!s.registry.set_aside("cine"));
        assert!(matches!(search(&s.registry, "panic"), Outcome::Failed(_)));
        assert!(s.registry.set_aside("cine"));
        assert!(s.lines.lock().unwrap().iter().any(|l| l.contains("search: a bug in the plugin")));
        assert!(s.lines.lock().unwrap().iter().any(|l| l.contains("set aside until Lumen restarts (3 failures)")));
        // set aside: no plugin gives a catalog, so Lumen uses its own
        assert_eq!(s.registry.first(Hook::Catalog), None);
        assert!(!s.registry.catalog("search", |c, cx| c.search(cx, "x"), |_| ()));
        assert_eq!(s.registry.active(), Vec::<&str>::new());
    }

    #[test]
    fn a_call_that_hangs_is_cut_and_its_late_answer_dropped() {
        let s = setup(vec![test_plugin("cine", true, true)], 100);
        let began = Instant::now();
        assert!(matches!(search(&s.registry, "hang"), Outcome::Failed(ref why) if why == "Test did not answer"));
        assert!(began.elapsed() < Duration::from_millis(350), "cut at the timeout, not when it answered");
        std::thread::sleep(Duration::from_millis(500));
        let lines = s.lines.lock().unwrap().clone();
        assert!(lines.iter().any(|l| l.contains("search: no answer after 0.1 s")), "{lines:?}");
        assert!(lines.iter().any(|l| l.contains("search: answered after it was cut")), "{lines:?}");
        assert_eq!(s.registry.entry("cine").unwrap().failures.load(Ordering::SeqCst), 1, "a cut call counts once");
    }

    #[test]
    fn calls_run_off_the_callers_thread_and_side_by_side() {
        let s = setup(vec![test_plugin("cine", true, true)], 2000);
        let (tx, rx) = mpsc::channel();
        let began = Instant::now();
        for _ in 0..3 {
            let tx = tx.clone();
            s.registry.catalog("search", |c, cx| c.search(cx, "hang"), move |o| tx.send((o.ok().is_some(), std::thread::current().id())).unwrap());
        }
        let here = std::thread::current().id();
        for _ in 0..3 {
            let (ok, on) = rx.recv_timeout(Duration::from_secs(5)).unwrap();
            assert!(ok);
            assert_ne!(on, here);
        }
        assert!(began.elapsed() < Duration::from_millis(1000), "three 400 ms calls at once, not one after the other");
    }

    #[test]
    fn the_first_catalog_of_the_active_plugins_in_order() {
        let s = setup(
            vec![test_plugin("plain", true, false), test_plugin("off", false, true), test_plugin("cine", true, true), test_plugin("cine", true, true), test_plugin("Bad Id", true, true)],
            2000,
        );
        assert_eq!(s.registry.list().iter().map(|p| p.id).collect::<Vec<_>>(), ["plain", "off", "cine"], "a bad or taken id is not installed");
        assert_eq!(s.registry.first(Hook::Catalog), Some("cine"));
        assert_eq!(s.registry.first(Hook::Player), None);
        s.registry.set_on("off", true);
        assert_eq!(s.registry.first(Hook::Catalog), Some("off"));
        assert_eq!(s.switches.0.lock().unwrap().get("off"), Some(&true));
        s.registry.set_on("plain", false);
        assert_eq!(s.registry.active(), ["off", "cine"]);
    }

    #[test]
    fn start_runs_once_for_each_plugin_that_is_on() {
        let (on, off) = (test_plugin("on", true, false), test_plugin("off", false, false));
        let s = setup(vec![on.clone(), off.clone()], 2000);
        s.registry.start_all();
        s.registry.start_all();
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(on.starts.load(Ordering::SeqCst), 1);
        assert_eq!(off.starts.load(Ordering::SeqCst), 0);
        s.registry.set_on("off", true);
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(off.starts.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn quick_hooks_are_guarded_here() {
        let s = setup(vec![test_plugin("cine", true, true)], 2000);
        let t = TitleRef { title: "Dune".into(), ..Default::default() };
        let actions = s.registry.title_actions(&t);
        assert_eq!(actions.iter().map(|(p, a)| (*p, a.label.as_str())).collect::<Vec<_>>(), [("cine", "Hello")]);
        let boom = TitleRef { title: "boom".into(), ..Default::default() };
        assert!(s.registry.title_actions(&boom).is_empty());
        assert_eq!(s.registry.entry("cine").unwrap().failures.load(Ordering::SeqCst), 1);
        let (tx, rx) = mpsc::channel();
        s.registry.run("cine", "action hi", actions[0].1.run.clone(), move |o| tx.send(o.ok().and_then(|r| r.toast)).unwrap());
        assert_eq!(rx.recv_timeout(Duration::from_secs(5)).unwrap().as_deref(), Some("Hello"));
    }

    #[test]
    fn a_plugins_words_in_the_tvs_language() {
        let strings: Strings = &[("fr", "Watch later", "À voir plus tard")];
        assert_eq!(translate(strings, "fr", "Watch later"), "À voir plus tard");
        assert_eq!(translate(strings, "en", "Watch later"), "Watch later");
        assert_eq!(translate(strings, "fr", "Rate"), "Rate");
    }

    #[test]
    fn the_shared_jellyfin_sign_in() {
        let j = jellyfin_of(r#"{"url":"http://jellyfin.example:8096/","userId":"u1","token":"abc123","deviceId":"lumen-1"}"#).unwrap();
        assert_eq!((j.url.as_str(), j.token.as_str(), j.device.as_str()), ("http://jellyfin.example:8096", "abc123", ""));
        assert_eq!(jellyfin_of(r#"{"url":"http://jellyfin.example:8096","userId":"u1","token":"a\"b","deviceId":"d"}"#), None);
        assert_eq!(jellyfin_of(r#"{"url":"ftp://x","userId":"u1","token":"t","deviceId":"d"}"#), None);
        assert_eq!(jellyfin_of("{}"), None);
    }

    /// One HTTP exchange on a port of this machine: what came in, and the answer given.
    fn serve_once(status: &str, answer: &'static str) -> (String, mpsc::Receiver<(String, Vec<String>, String)>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
        let status = status.to_string();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut first = String::new();
            reader.read_line(&mut first).unwrap();
            let mut headers = Vec::new();
            let mut length = 0;
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                let line = line.trim_end().to_string();
                if line.is_empty() {
                    break;
                }
                if let Some(n) = line.to_ascii_lowercase().strip_prefix("content-length: ") {
                    length = n.parse().unwrap();
                }
                headers.push(line);
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            let mut stream = stream;
            write!(stream, "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{answer}", answer.len()).unwrap();
            tx.send((first.trim_end().to_string(), headers, String::from_utf8(body).unwrap())).unwrap();
        });
        (base, rx)
    }

    #[test]
    fn http_any_method_and_headers_and_the_body_of_an_error() {
        let (base, heard) = serve_once("401 Unauthorized", r#"{"error":"Sign in","code":"sign-in"}"#);
        let request = HttpRequest {
            method: "PUT".into(),
            url: format!("{base}/api/tv/v1/choices/abc"),
            headers: vec![("authorization".into(), "Bearer xyz".into()), ("x-emby-authorization".into(), "MediaBrowser Token=\"t\"".into())],
            body: Some(br#"{"offset":null}"#.to_vec()),
        };
        let answer = http_call(&request).unwrap();
        assert_eq!(answer.status, 401);
        assert_eq!(answer.text(), r#"{"error":"Sign in","code":"sign-in"}"#);
        let (first, headers, body) = heard.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(first, "PUT /api/tv/v1/choices/abc HTTP/1.1");
        assert!(headers.iter().any(|h| h == "authorization: Bearer xyz"), "{headers:?}");
        assert!(headers.iter().any(|h| h == "x-emby-authorization: MediaBrowser Token=\"t\""), "{headers:?}");
        assert!(!headers.iter().any(|h| h.to_ascii_lowercase().starts_with("expect")), "{headers:?}");
        assert_eq!(body, r#"{"offset":null}"#);
    }

    #[test]
    fn http_get_and_nothing_answering() {
        let (base, heard) = serve_once("200 OK", r#"{"api":"x"}"#);
        let answer = http_call(&HttpRequest { method: "GET".into(), url: base + "/api/tv/v1", headers: vec![], body: None }).unwrap();
        assert_eq!((answer.status, answer.text().as_str()), (200, r#"{"api":"x"}"#));
        assert_eq!(heard.recv_timeout(Duration::from_secs(5)).unwrap().0, "GET /api/tv/v1 HTTP/1.1");
        let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        assert!(http_call(&HttpRequest { method: "GET".into(), url: format!("http://127.0.0.1:{closed}/"), headers: vec![], body: None }).is_err());
    }

    #[test]
    fn http_refuses_what_could_carry_another_header() {
        let call = |method: &str, url: &str, name: &str, value: &str| {
            http_call(&HttpRequest { method: method.into(), url: url.into(), headers: vec![(name.into(), value.into())], body: None })
        };
        assert!(call("GET", "http://127.0.0.1:1/", "authorization", "Bearer x\r\nX-Other: y").unwrap_err().starts_with("refused"));
        assert!(call("GET", "http://127.0.0.1:1/", "bad name", "x").unwrap_err().starts_with("refused"));
        assert!(call("GE T", "http://127.0.0.1:1/", "a", "x").unwrap_err().starts_with("refused"));
        assert!(call("GET", "http://127.0.0.1:1/ x", "a", "x").unwrap_err().starts_with("refused"));
        assert!(call("GET", "file:///etc/passwd", "a", "x").unwrap_err().starts_with("refused"));
    }
}
