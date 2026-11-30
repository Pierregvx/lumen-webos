//! A `Host` for tests (Lumen's and a plugin's): storage in memory, HTTP answered by a function, the toasts and changes kept.

use crate::{Context, Host, HttpRequest, HttpResponse, Jellyfin, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

type Answer = Box<dyn Fn(&HttpRequest) -> Result<HttpResponse, String> + Send + Sync>;

pub struct FakeHost {
    answer: Mutex<Option<Answer>>,
    store: Mutex<HashMap<(String, String), Value>>,
    jellyfin: Mutex<Option<Jellyfin>>,
    strings: Mutex<HashMap<String, String>>,
    requests: Mutex<Vec<HttpRequest>>,
    toasts: Mutex<Vec<(String, String, bool)>>,
    changes: Mutex<usize>,
    lines: Mutex<Vec<String>>,
}

impl FakeHost {
    pub fn new() -> Arc<FakeHost> {
        Arc::new(FakeHost {
            answer: Mutex::new(None),
            store: Mutex::new(HashMap::new()),
            jellyfin: Mutex::new(None),
            strings: Mutex::new(HashMap::new()),
            requests: Mutex::new(Vec::new()),
            toasts: Mutex::new(Vec::new()),
            changes: Mutex::new(0),
            lines: Mutex::new(Vec::new()),
        })
    }
    pub fn context(self: &Arc<Self>, plugin: &'static str) -> Context {
        Context::new(plugin, self.clone())
    }
    /// how HTTP calls are answered (none set: nothing answers)
    pub fn answer(&self, f: impl Fn(&HttpRequest) -> Result<HttpResponse, String> + Send + Sync + 'static) {
        *self.answer.lock().unwrap() = Some(Box::new(f));
    }
    pub fn set_jellyfin(&self, jellyfin: Option<Jellyfin>) {
        *self.jellyfin.lock().unwrap() = jellyfin;
    }
    /// a translation `t()` gives
    pub fn set_string(&self, text: &str, translated: &str) {
        self.strings.lock().unwrap().insert(text.to_string(), translated.to_string());
    }
    pub fn requests(&self) -> Vec<HttpRequest> {
        self.requests.lock().unwrap().clone()
    }
    pub fn last_request(&self) -> Option<HttpRequest> {
        self.requests.lock().unwrap().last().cloned()
    }
    pub fn toasts(&self) -> Vec<(String, String, bool)> {
        self.toasts.lock().unwrap().clone()
    }
    pub fn changes(&self) -> usize {
        *self.changes.lock().unwrap()
    }
    pub fn lines(&self) -> Vec<String> {
        self.lines.lock().unwrap().clone()
    }
}

impl Host for FakeHost {
    fn http(&self, request: &HttpRequest) -> Result<HttpResponse, String> {
        self.requests.lock().unwrap().push(request.clone());
        match &*self.answer.lock().unwrap() {
            Some(f) => f(request),
            None => Err("nothing answered".into()),
        }
    }
    fn store_get(&self, plugin: &str, key: &str) -> Option<Value> {
        self.store.lock().unwrap().get(&(plugin.to_string(), key.to_string())).cloned()
    }
    fn store_set(&self, plugin: &str, key: &str, value: Option<Value>) {
        let mut store = self.store.lock().unwrap();
        let at = (plugin.to_string(), key.to_string());
        match value {
            Some(v) => store.insert(at, v),
            None => store.remove(&at),
        };
    }
    fn jellyfin(&self) -> Option<Jellyfin> {
        self.jellyfin.lock().unwrap().clone()
    }
    fn toast(&self, plugin: &str, text: &str, error: bool) {
        self.toasts.lock().unwrap().push((plugin.to_string(), text.to_string(), error));
    }
    fn changed(&self, _plugin: &str) {
        *self.changes.lock().unwrap() += 1;
    }
    fn t(&self, _plugin: &str, text: &str) -> String {
        self.strings.lock().unwrap().get(text).cloned().unwrap_or_else(|| text.to_string())
    }
    fn log(&self, plugin: &str, line: &str) {
        self.lines.lock().unwrap().push(format!("{plugin}: {line}"));
    }
}
