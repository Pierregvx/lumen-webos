use serde_json::Value;

pub type Reply = Result<Value, String>;

/// Which bus handle a call goes out on. `App` is the app's own id; `Media` is a second handle named
/// `com.webos.media.client.lumen`, the only kind of name the media service lets load and play (spike 5, docs/research/spikes.md).
/// It opens on its first call.
#[derive(Clone, Copy, PartialEq, Debug)]
#[allow(dead_code)]
pub enum Handle {
    App,
    Media,
}

#[allow(dead_code)]
pub const MEDIA_NAME: &str = "com.webos.media.client.lumen";

pub fn answered(text: &str) -> Reply {
    let reply: Value = serde_json::from_str(text).map_err(|e| format!("not JSON: {e}"))?;
    if reply["returnValue"].as_bool() == Some(false) {
        return Err(reply["errorText"].as_str().unwrap_or("the call failed").to_string());
    }
    Ok(reply)
}

#[cfg(feature = "webos")]
mod tv {
    use super::{answered, Handle, Reply, MEDIA_NAME};
    use crate::ffi::*;
    use crate::note;
    use serde_json::Value;
    use std::collections::HashMap;
    use std::ffi::{c_char, c_int, c_ulong, c_void, CStr, CString};
    use std::sync::atomic::{AtomicU64, AtomicU8, Ordering};
    use std::sync::mpsc::{channel, Sender};
    use std::sync::{Mutex, OnceLock};

    type Job = Box<dyn FnOnce() + Send>;
    type Once = Box<dyn FnOnce(Reply) + Send>;
    type Each = Box<dyn FnMut(Reply) + Send>;
    static JOBS: OnceLock<Mutex<Sender<Job>>> = OnceLock::new();
    /// 0 not tried, 1 open, 2 refused
    static MEDIA: AtomicU8 = AtomicU8::new(0);
    static NEXT_KEY: AtomicU64 = AtomicU64::new(1);
    /// a subscription's key -> (handle, token, C listener, Rust closure), touched only on the bus thread
    static SUBSCRIPTIONS: Mutex<Option<HashMap<u64, (c_int, c_ulong, usize, usize)>>> = Mutex::new(None);

    fn taken(text: *mut c_char) -> Option<String> {
        if text.is_null() {
            return None;
        }
        let owned = unsafe { CStr::from_ptr(text) }.to_string_lossy().into_owned();
        unsafe { lumen_luna_free(text) }
        Some(owned)
    }

    fn heard(reply: *const c_char) -> Reply {
        if reply.is_null() {
            return Err("no reply".into());
        }
        answered(&unsafe { CStr::from_ptr(reply) }.to_string_lossy())
    }

    extern "C" fn heard_once(reply: *const c_char, user: *mut c_void) {
        let then = unsafe { Box::from_raw(user.cast::<Once>()) };
        then(heard(reply));
    }

    extern "C" fn heard_each(reply: *const c_char, user: *mut c_void) {
        let each = unsafe { &mut *user.cast::<Each>() };
        each(heard(reply));
    }

    fn on_bus_thread(job: Job) {
        let Some(jobs) = JOBS.get() else { return };
        if jobs.lock().map(|sender| sender.send(job).is_ok()).unwrap_or(false) {
            unsafe { lumen_luna_wake() }
        }
    }

    /// on the bus thread: the handle's number for C, opening the media handle the first time it is wanted
    fn usable(handle: Handle) -> Result<c_int, String> {
        if handle == Handle::App {
            return Ok(0);
        }
        match MEDIA.load(Ordering::Relaxed) {
            1 => Ok(1),
            2 => Err("the media handle was refused".into()),
            _ => {
                let name = CString::new(MEDIA_NAME).unwrap_or_default();
                match taken(unsafe { lumen_luna_open_named(name.as_ptr()) }) {
                    None => {
                        MEDIA.store(1, Ordering::Relaxed);
                        note!("bus: {} open", MEDIA_NAME);
                        Ok(1)
                    }
                    Some(why) => {
                        MEDIA.store(2, Ordering::Relaxed);
                        note!("bus: {} not open: {}", MEDIA_NAME, why);
                        Err(format!("the media handle was refused: {why}"))
                    }
                }
            }
        }
    }

    pub fn start(app_id: &str) -> bool {
        let (jobs, waiting) = channel::<Job>();
        let (opened, open) = channel::<Option<String>>();
        let name = CString::new(app_id).unwrap_or_default();
        std::thread::spawn(move || {
            let failed = taken(unsafe { lumen_luna_open(name.as_ptr()) });
            let usable = failed.is_none();
            let _ = opened.send(failed);
            while usable {
                while let Ok(job) = waiting.try_recv() {
                    job();
                }
                unsafe { lumen_luna_wait() }
            }
        });
        let failed = open.recv().unwrap_or_else(|_| Some("the bus thread stopped".into()));
        if let Some(why) = &failed {
            note!("bus: not open: {}", why);
            return false;
        }
        JOBS.set(Mutex::new(jobs)).is_ok()
    }

    pub fn call_on(handle: Handle, uri: &str, payload: Value, timeout_ms: i32, then: impl FnOnce(Reply) + Send + 'static) {
        let (uri, payload) = (CString::new(uri).unwrap_or_default(), CString::new(payload.to_string()).unwrap_or_default());
        if JOBS.get().is_none() {
            return then(Err("the bus is not open".into()));
        }
        on_bus_thread(Box::new(move || {
            let which = match usable(handle) {
                Ok(which) => which,
                Err(why) => return then(Err(why)),
            };
            let then: *mut Once = Box::into_raw(Box::new(Box::new(then)));
            let sent = unsafe { lumen_luna_send_via(which, uri.as_ptr(), payload.as_ptr(), 0, timeout_ms, heard_once, then.cast(), std::ptr::null_mut(), std::ptr::null_mut()) };
            if let Some(why) = taken(sent) {
                (unsafe { Box::from_raw(then) })(Err(why));
            }
        }));
    }

    pub fn call(uri: &str, payload: Value, timeout_ms: i32, then: impl FnOnce(Reply) + Send + 'static) {
        call_on(Handle::App, uri, payload, timeout_ms, then)
    }

    /// Answers a key that `cancel` takes to end the subscription.
    pub fn subscribe_on(handle: Handle, uri: &str, payload: Value, mut each: impl FnMut(Reply) + Send + 'static) -> u64 {
        let key = NEXT_KEY.fetch_add(1, Ordering::Relaxed);
        let (uri, payload) = (CString::new(uri).unwrap_or_default(), CString::new(payload.to_string()).unwrap_or_default());
        on_bus_thread(Box::new(move || {
            let which = match usable(handle) {
                Ok(which) => which,
                Err(why) => return each(Err(why)),
            };
            let each: *mut Each = Box::into_raw(Box::new(Box::new(each)));
            let (mut token, mut listener): (c_ulong, *mut c_void) = (0, std::ptr::null_mut());
            let sent = unsafe { lumen_luna_send_via(which, uri.as_ptr(), payload.as_ptr(), 1, 0, heard_each, each.cast(), &mut token, &mut listener) };
            match taken(sent) {
                Some(why) => {
                    let mut each = unsafe { Box::from_raw(each) };
                    each(Err(why));
                }
                None => {
                    if let Ok(mut subscriptions) = SUBSCRIPTIONS.lock() {
                        subscriptions.get_or_insert_with(HashMap::new).insert(key, (which, token, listener as usize, each as usize));
                    }
                }
            }
        }));
        key
    }

    pub fn subscribe(uri: &str, payload: Value, each: impl FnMut(Reply) + Send + 'static) {
        subscribe_on(Handle::App, uri, payload, each);
    }

    /// Ends a subscription and frees what it held; its closure is never called again.
    pub fn cancel(key: u64) {
        on_bus_thread(Box::new(move || {
            let found = SUBSCRIPTIONS.lock().ok().and_then(|mut subscriptions| subscriptions.as_mut()?.remove(&key));
            if let Some((which, token, listener, each)) = found {
                unsafe {
                    lumen_luna_cancel(which, token, listener as *mut c_void);
                    drop(Box::from_raw(each as *mut Each));
                }
            }
        }));
    }
}

#[cfg(not(feature = "webos"))]
mod tv {
    use super::{answered, Handle, Reply};
    use serde_json::Value;

    pub fn start(_app_id: &str) -> bool {
        true
    }

    pub fn call(uri: &str, _payload: Value, _timeout_ms: i32, then: impl FnOnce(Reply) + Send + 'static) {
        let method = uri.rsplit('/').next().unwrap_or("");
        let stood_in = std::env::var("LUMEN_FIXTURES").ok().and_then(|dir| std::fs::read_to_string(format!("{dir}/{method}.json")).ok());
        then(match stood_in {
            Some(text) => answered(&text),
            None => Err("not on a TV".into()),
        });
    }

    pub fn subscribe(_uri: &str, _payload: Value, _each: impl FnMut(Reply) + Send + 'static) {}

    pub fn call_on(handle: Handle, uri: &str, payload: Value, timeout_ms: i32, then: impl FnOnce(Reply) + Send + 'static) {
        match handle {
            Handle::App => call(uri, payload, timeout_ms, then),
            Handle::Media => then(Err("not on a TV".into())),
        }
    }

    pub fn subscribe_on(_handle: Handle, _uri: &str, _payload: Value, _each: impl FnMut(Reply) + Send + 'static) -> u64 {
        0
    }

    pub fn cancel(_key: u64) {}
}

pub use tv::{call, call_on, cancel, start, subscribe, subscribe_on};

#[cfg(test)]
mod tests {
    use super::answered;

    #[test]
    fn a_reply_that_says_it_failed_is_an_error_with_the_tvs_own_words() {
        assert_eq!(answered(r#"{"returnValue":false,"errorText":"Not permitted"}"#), Err("Not permitted".to_string()));
        assert_eq!(answered(r#"{"returnValue":false}"#), Err("the call failed".to_string()));
    }

    #[test]
    fn a_reply_with_no_verdict_counts_as_an_answer() {
        assert!(answered(r#"{"event":"relaunch","parameters":{"view":"ambient"}}"#).is_ok());
        assert!(answered("half a rep").is_err());
    }
}
