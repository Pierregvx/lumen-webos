//! This TV's own copy of the player's choices, in the store (`player-choices.json`): the subtitle and audio choice of each film or
//! series and the subtitle timing of each file, as the web keeps them in localStorage (`player-subs`, `player-sub-offset`). A plugin's
//! `ChoiceStore` is asked too; its answer wins when it comes (unless a choice was made by hand meanwhile), and this copy is what is left
//! when the plugin does not answer.

use super::subs::Kept;
use lumen_plugin_api::{SavedChoice, SubtitleChoice};
use serde_json::{json, Map, Value};

pub const FILE: &str = "player-choices.json";
/// past this many films, series or files in one list, the oldest written go
const MOST: usize = 400;

pub struct Local {
    value: Value,
    persist: bool,
}

fn list<'a>(value: &'a Value, name: &str) -> Option<&'a Map<String, Value>> {
    value.get(name).and_then(Value::as_object)
}

/// The kept subtitle choice as it is written: `"off"`, or `{"index":n,"lang":"eng"}` (a bare number from older copies too).
fn kept_of(v: &Value) -> Option<Kept> {
    if v.as_str() == Some("off") {
        return Some(Kept::Off);
    }
    let index = v.as_u64().or_else(|| v["index"].as_u64())? as u32;
    Some(Kept::Track { index, lang: v["lang"].as_str().map(String::from) })
}

/// A plugin's kept choice in the player's words.
pub fn kept_of_plugin(choice: &SubtitleChoice) -> Kept {
    match choice {
        SubtitleChoice::Off => Kept::Off,
        SubtitleChoice::Track(t) => Kept::Track { index: t.index, lang: t.lang.clone() },
    }
}

impl Local {
    pub fn read() -> Local {
        let value = crate::store::read(FILE).and_then(|t| serde_json::from_str::<Value>(&t).ok()).filter(Value::is_object).unwrap_or_else(|| json!({}));
        Local { value, persist: true }
    }

    /// a copy that is never written (the tests, the shots)
    pub fn in_memory() -> Local {
        Local { value: json!({}), persist: false }
    }

    fn set(&mut self, name: &str, key: &str, v: Option<Value>) {
        if !self.value[name].is_object() {
            self.value[name] = json!({});
        }
        let Some(map) = self.value[name].as_object_mut() else { return };
        map.remove(key);
        if let Some(v) = v {
            map.insert(key.to_string(), json!({"v": v, "at": crate::clock::unix_now()}));
        }
        if map.len() > MOST {
            let oldest = map.iter().min_by_key(|(_, e)| e["at"].as_u64().unwrap_or(0)).map(|(k, _)| k.clone());
            if let Some(oldest) = oldest {
                map.remove(&oldest);
            }
        }
        if self.persist {
            crate::store::write(FILE, self.value.to_string().as_bytes());
        }
    }

    fn get(&self, name: &str, key: &str) -> Option<&Value> {
        list(&self.value, name)?.get(key).map(|e| &e["v"]).filter(|v| !v.is_null())
    }

    pub fn subtitle(&self, title_id: &str) -> Option<Kept> {
        self.get("subs", title_id).and_then(kept_of)
    }

    pub fn set_subtitle(&mut self, title_id: &str, kept: &Kept) {
        let v = match kept {
            Kept::Off => json!("off"),
            Kept::Track { index, lang } => json!({"index": index, "lang": lang}),
        };
        self.set("subs", title_id, Some(v));
    }

    /// the audio language chosen for a film or series
    pub fn audio(&self, title_id: &str) -> Option<String> {
        self.get("audio", title_id).and_then(Value::as_str).map(String::from)
    }

    pub fn set_audio(&mut self, title_id: &str, lang: &str) {
        self.set("audio", title_id, Some(json!(lang)));
    }

    /// a file's subtitle timing in seconds (positive: earlier), 0 when never set
    pub fn offset(&self, file_id: &str) -> f64 {
        self.get("offset", file_id).and_then(Value::as_f64).unwrap_or(0.0)
    }

    pub fn set_offset(&mut self, file_id: &str, seconds: f64) {
        self.set("offset", file_id, (seconds != 0.0).then(|| json!(seconds)));
    }

    /// A plugin's answer kept here too, so it holds when the plugin is off next time.
    pub fn take_plugin(&mut self, title_id: &str, file_id: &str, saved: &SavedChoice) {
        if let Some(offset) = saved.offset {
            self.set_offset(file_id, offset);
        }
        if let Some(choice) = &saved.subtitle {
            self.set_subtitle(title_id, &kept_of_plugin(choice));
        }
        if let Some(lang) = saved.audio.as_ref().map(|a| a.lang.clone()).filter(|l| !l.is_empty()) {
            self.set_audio(title_id, &lang);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_plugin_api::{AudioChoice, SubtitleTrack};

    #[test]
    fn choices_are_kept_per_title_and_timing_per_file() {
        let mut l = Local::in_memory();
        assert_eq!(l.subtitle("s1"), None);
        l.set_subtitle("s1", &Kept::Track { index: 4, lang: Some("eng".into()) });
        l.set_subtitle("s2", &Kept::Off);
        assert_eq!(l.subtitle("s1"), Some(Kept::Track { index: 4, lang: Some("eng".into()) }));
        assert_eq!(l.subtitle("s2"), Some(Kept::Off));
        l.set_offset("e1", 0.5);
        assert_eq!((l.offset("e1"), l.offset("e2")), (0.5, 0.0));
        l.set_offset("e1", 0.0);
        assert_eq!(l.offset("e1"), 0.0);
        l.set_audio("s1", "fre");
        assert_eq!(l.audio("s1").as_deref(), Some("fre"));
    }

    #[test]
    fn a_plugins_answer_is_kept_here_too() {
        let mut l = Local::in_memory();
        let saved = SavedChoice {
            subtitle: Some(SubtitleChoice::Track(SubtitleTrack { index: 7, lang: Some("fre".into()) })),
            audio: Some(AudioChoice { lang: "eng".into(), index: Some(3) }),
            offset: Some(-0.25),
        };
        l.take_plugin("s", "e", &saved);
        assert_eq!(l.subtitle("s"), Some(Kept::Track { index: 7, lang: Some("fre".into()) }));
        assert_eq!(l.audio("s").as_deref(), Some("eng"));
        assert_eq!(l.offset("e"), -0.25);
    }

    #[test]
    fn older_copies_with_a_bare_index_still_read() {
        assert_eq!(kept_of(&json!(3)), Some(Kept::Track { index: 3, lang: None }));
        assert_eq!(kept_of(&json!("x")), None);
    }

    #[test]
    fn the_lists_stay_small() {
        let mut l = Local::in_memory();
        for n in 0..MOST + 5 {
            l.set_offset(&format!("e{n}"), 1.0);
        }
        assert!(list(&l.value, "offset").unwrap().len() <= MOST);
    }
}
