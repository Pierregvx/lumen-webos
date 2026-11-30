//! The TV's media service, `luna://com.webos.media`, on the second bus handle (`bus::Handle::Media`). Answers come back on the bus
//! thread and wait in an inbox until the player's next tick.

use super::media::{Command, Event, Media};
use crate::bus::{self, Handle};
use crate::note;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

pub const SERVICE: &str = "luna://com.webos.media";
const LOAD_WAIT_MS: i32 = 15_000;
const CALL_WAIT_MS: i32 = 5000;

type Inbox = Arc<Mutex<Vec<(u32, Event)>>>;

#[derive(Default)]
pub struct LunaMedia {
    inbox: Inbox,
    subscriptions: HashMap<u32, u64>,
}

fn put(inbox: &Inbox, gen: u32, event: Event) {
    if let Ok(mut inbox) = inbox.lock() {
        inbox.push((gen, event));
    }
    crate::wake();
}

impl LunaMedia {
    pub fn new() -> LunaMedia {
        LunaMedia::default()
    }
}

impl Media for LunaMedia {
    fn send(&mut self, gen: u32, command: &Command, _now: u32) {
        if *command == Command::Unsubscribe {
            if let Some(key) = self.subscriptions.remove(&gen) {
                bus::cancel(key);
            }
            return;
        }
        let Some((method, payload)) = command.call() else { return };
        let uri = format!("{SERVICE}/{method}");
        let inbox = self.inbox.clone();
        match command {
            Command::Load { .. } => bus::call_on(Handle::Media, &uri, payload, LOAD_WAIT_MS, move |reply| {
                let id = reply.and_then(|r| r["mediaId"].as_str().map(String::from).ok_or_else(|| format!("no mediaId in {r}")));
                if let Err(why) = &id {
                    note!("player: load: {}", why);
                }
                put(&inbox, gen, Event::Loaded(id));
            }),
            Command::Subscribe(_) => {
                let key = bus::subscribe_on(Handle::Media, &uri, payload, move |reply| match reply {
                    Ok(message) => put(&inbox, gen, Event::Message(message)),
                    Err(why) => put(&inbox, gen, Event::Answered("subscribe", Err(why))),
                });
                self.subscriptions.insert(gen, key);
            }
            Command::Unload(id) => {
                let id = id.clone();
                bus::call_on(Handle::Media, &uri, payload, CALL_WAIT_MS, move |reply| match reply {
                    Ok(_) => note!("player: unloaded {}", id),
                    Err(why) => note!("player: unload {}: {}", id, why),
                });
            }
            _ => bus::call_on(Handle::Media, &uri, payload, CALL_WAIT_MS, move |reply| {
                if let Err(why) = &reply {
                    note!("player: {}: {}", method, why);
                }
                put(&inbox, gen, Event::Answered(method, reply.map(|_| ())));
            }),
        }
    }

    fn heard(&mut self, _now: u32) -> Vec<(u32, Event)> {
        self.inbox.lock().map(|mut inbox| std::mem::take(&mut *inbox)).unwrap_or_default()
    }

    fn name(&self) -> &'static str {
        "luna"
    }
}
