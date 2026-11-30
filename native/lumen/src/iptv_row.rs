// The Live TV row with IPTV channels (Jellyfin's Live TV), when the TV has no aerial channels. The web Lumen reads the channels of its Live TV
// row and their guide from Jellyfin (app/src/lib/iptv.ts, hooks/useLiveTv.ts) and writes the row to /var/lib/homehook/livetv-row.json. This
// module copies that file (as resume.rs copies resume.json), fetches the logos into the store, and hands the row to the Live TV row in
// home.rs, which draws it as it draws the aerial channels: logo, now and next, progress. OK on a channel opens the web Lumen's live player
// ({"live":"jf:<id>","from":"com.samrenfrew.lumen.native"}); the Guide tile and the Guide view open the web Lumen's Guide ({"view":"guide"}),
// since the native Guide knows only the aerial channels.
//
// The file, version 1 (written by the web Lumen; anything else in it is ignored):
//
//   {
//     "version": 1,
//     "channels": [                                  // in the row's order, at most 50
//       {
//         "id": "jf:<Jellyfin item id, 32 hex digits, lowercase>",
//         "number": "1",                             // a string (a number is taken too), may be ""
//         "name": "TF1",
//         "logo": "http://<jellyfin>/Items/<id>/Images/Primary?fillHeight=200&quality=90&tag=<tag>",   // or null; never a token
//         "now":  {"title": "Le journal", "start": 1795553100, "end": 1795558500},                     // or null
//         "next": {"title": "Film", "start": 1795558500, "end": 1795564800}                            // or null
//       }
//     ]
//   }
//
// Times are Unix seconds (UTC). A channel without a good id or name is left out; a logo address that is not plain http(s), or carries a
// token (api_key, ApiKey, X-Emby-Token, X-MediaBrowser-Token, token), is dropped; a programme without a title, or whose times are not
// whole seconds with start < end and at most a day long, is dropped. A file of another version is not read.
use crate::i18n::t;
use crate::home::{LiveShown, GUIDE_TILE};
use crate::livetv::{self, Programme};
use crate::{bus, note, post, store, App, APP_ID, LAUNCH};
use serde_json::{json, Value};
use std::collections::HashMap;

pub const FILE: &str = "livetv-row.json";
pub const VERSION: u64 = 1;
pub const PREFIX: &str = "jf:";
pub const WEB_LUMEN: &str = "com.samrenfrew.lumen";
const LOGO_DIR: &str = "iptv-logos";
const MOST: usize = 50;
const NAME_MOST: usize = 120;
const NUMBER_MOST: usize = 12;
const TITLE_MOST: usize = 300;
const URL_MOST: usize = 2048;
const DAY_S: u64 = 24 * 3600;
const TOKEN_KEYS: [&str; 5] = ["api_key", "apikey", "x-emby-token", "x-mediabrowser-token", "token"];

#[derive(Clone, PartialEq, Debug)]
pub struct Channel {
    pub id: String,
    pub number: String,
    pub name: String,
    pub logo: Option<String>,
    /// now and next, in order: when now ends, next is on
    pub on: Vec<Programme>,
}

#[derive(Default)]
pub struct Row {
    pub channels: Vec<Channel>,
    /// logo address -> the file in the store
    logos: HashMap<String, String>,
}

pub fn is_iptv(id: &str) -> bool {
    id.strip_prefix(PREFIX).is_some_and(|rest| rest.len() == 32 && rest.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)))
}

fn url_ok(url: &str) -> bool {
    let plain = (url.starts_with("http://") || url.starts_with("https://")) && url.len() <= URL_MOST && url.bytes().all(|b| b > b' ' && b < 0x7f);
    let query = url.split_once('?').map_or("", |(_, q)| q);
    let token = query.split('&').filter_map(|pair| pair.split('=').next()).any(|key| TOKEN_KEYS.contains(&key.to_ascii_lowercase().as_str()));
    plain && !token
}

fn text(v: &Value, most: usize) -> Option<String> {
    let t = v.as_str()?.trim();
    (!t.is_empty() && t.chars().count() <= most && !t.chars().any(char::is_control)).then(|| t.to_string())
}

fn seconds(v: &Value) -> Option<u64> {
    v.as_u64().or_else(|| v.as_f64().filter(|f| f.is_finite() && *f >= 0.0 && f.fract() == 0.0).map(|f| f as u64))
}

fn programme(v: &Value) -> Option<Programme> {
    let title = text(&v["title"], TITLE_MOST)?;
    let (start, end) = (seconds(&v["start"])?, seconds(&v["end"])?);
    (start < end && end - start <= DAY_S).then(|| Programme { title, start, end, subs: false, ad: false, desc: String::new() })
}

/// The channels of the web Lumen's livetv-row.json, in its order
pub fn parse(text_in: &str) -> Vec<Channel> {
    let Ok(file) = serde_json::from_str::<Value>(text_in) else { return Vec::new() };
    if file["version"].as_u64() != Some(VERSION) {
        return Vec::new();
    }
    let Some(list) = file["channels"].as_array() else { return Vec::new() };
    let mut out: Vec<Channel> = Vec::new();
    for c in list {
        let Some(id) = c["id"].as_str().filter(|id| is_iptv(id)) else { continue };
        let Some(name) = text(&c["name"], NAME_MOST) else { continue };
        if out.iter().any(|o| o.id == id) {
            continue;
        }
        let number = match &c["number"] {
            Value::Number(n) => n.to_string(),
            v => v.as_str().unwrap_or("").trim().to_string(),
        };
        let number = if number.chars().count() <= NUMBER_MOST && !number.chars().any(char::is_control) { number } else { String::new() };
        let logo = c["logo"].as_str().filter(|u| url_ok(u)).map(String::from);
        let mut on: Vec<Programme> = [&c["now"], &c["next"]].into_iter().filter_map(programme).collect();
        if on.len() == 2 && on[1].start < on[0].end {
            on.truncate(1);
        }
        out.push(Channel { id: id.to_string(), number, name, logo, on });
        if out.len() == MOST {
            break;
        }
    }
    out
}

/// The row shows the IPTV channels only when the TV has no aerial channel: the aerial ones keep the row as before
pub fn shows_iptv(row_on: bool, aerial_channels: usize, iptv_channels: usize) -> bool {
    row_on && aerial_channels == 0 && iptv_channels > 0
}

/// The Guide tile and the Guide view open the web Lumen's Guide when the TV has no aerial channel (the native Guide shows only those)
pub fn guide_on_web(aerial_channels: usize) -> bool {
    aerial_channels == 0
}

/// The row's tiles: the Guide first, then the channels with what is on at `t`
pub fn shown(channels: &[Channel], logos: &HashMap<String, String>, t: u64) -> Vec<LiveShown> {
    let guide = LiveShown { id: GUIDE_TILE.to_string(), number: String::new(), name: crate::i18n::t("Guide").to_string(), logo: None, now: None, next: None, loading: false };
    std::iter::once(guide)
        .chain(channels.iter().map(|c| {
            let on = livetv::now_next_at(Some(&c.on), t);
            let logo = c.logo.as_ref().and_then(|u| logos.get(u)).cloned();
            LiveShown { id: c.id.clone(), number: c.number.clone(), name: c.name.clone(), logo, now: on.now.cloned(), next: on.next.cloned(), loading: false }
        }))
        .collect()
}

/// What the web Lumen is launched with to play a channel in its live player, and come back here on Back
pub fn live_params(id: &str) -> Value {
    json!({"live": id, "from": APP_ID})
}

pub fn guide_params() -> Value {
    json!({"view": "guide"})
}

fn logo_file(url: &str) -> String {
    format!("{LOGO_DIR}/{}.png", livetv::logo_name(url))
}

fn kept_logos(channels: &[Channel]) -> HashMap<String, String> {
    channels.iter().filter_map(|c| c.logo.as_ref()).filter(|u| store::has(&logo_file(u))).map(|u| (u.clone(), store::path(&logo_file(u)))).collect()
}

fn launch_web(params: Value, what: String) {
    bus::call(LAUNCH, json!({"id": WEB_LUMEN, "params": params}), 6000, move |reply| {
        if let Err(why) = reply {
            note!("iptv: {}: {}", what, why);
            crate::toast(t("Lumen did not open").to_string(), true);
        }
    });
}

impl App {
    /// the row as last copied, drawn at once on a start
    pub fn load_iptv_row(&mut self) {
        let channels = store::read(FILE).map(|text| parse(&text)).unwrap_or_default();
        if channels == self.iptv.channels && !self.iptv.channels.is_empty() {
            return;
        }
        self.iptv.logos = kept_logos(&channels);
        self.fetch_iptv_logos(&channels);
        self.iptv.channels = channels;
        self.show_live();
    }

    /// copies the web Lumen's livetv-row.json again (on a start, and each time Lumen comes to the front)
    pub fn read_iptv_row(&mut self) {
        if self.on_its_own() {
            return;
        }
        crate::root::copy_shared_file(FILE, store::dir(), |copied| match copied {
            Ok(_) => post(|app| app.load_iptv_row()),
            Err(why) => note!("iptv: {}", why),
        });
    }

    /// the tiles for the Live TV row, when it shows IPTV channels
    pub fn iptv_shown(&self, t: u64) -> Option<Vec<LiveShown>> {
        shows_iptv(self.settings.live_tv_row, self.live.channels.len(), self.iptv.channels.len()).then(|| shown(&self.iptv.channels, &self.iptv.logos, t))
    }

    fn fetch_iptv_logos(&mut self, channels: &[Channel]) {
        let wanted: Vec<String> = channels.iter().filter_map(|c| c.logo.clone()).collect();
        if let Ok(files) = std::fs::read_dir(store::path(LOGO_DIR)) {
            let keep: Vec<String> = wanted.iter().map(|u| format!("{}.png", livetv::logo_name(u))).collect();
            for file in files.flatten() {
                if !keep.iter().any(|k| *k == file.file_name().to_string_lossy()) {
                    let _ = std::fs::remove_file(file.path());
                }
            }
        }
        let mut missing: Vec<String> = wanted.into_iter().filter(|u| !store::has(&logo_file(u))).collect();
        missing.dedup();
        if missing.is_empty() || !self.fetch_wallpapers {
            return;
        }
        std::thread::spawn(move || {
            let _ = std::fs::create_dir_all(store::path(LOGO_DIR));
            let mut got = Vec::new();
            for url in missing {
                match crate::util::http_get(&url) {
                    Ok(bytes) if crate::draw::decoded_bytes(&bytes).is_some() && store::write(&logo_file(&url), &bytes) => got.push(url),
                    Ok(_) => note!("iptv: a logo could not be kept"),
                    Err(why) => note!("iptv: logo {}", why),
                }
            }
            if !got.is_empty() {
                post(move |app| {
                    for url in got {
                        let file = store::path(&logo_file(&url));
                        app.iptv.logos.insert(url, file);
                    }
                    app.show_live();
                });
            }
        });
    }

    /// OK on an IPTV channel: the web Lumen's live player opens on it, and Back there comes back here
    pub fn watch_iptv(&mut self, id: String) {
        note!("iptv: watch {} in the web Lumen", id);
        launch_web(live_params(&id), id);
    }

    /// the Guide, with the IPTV channels: the web Lumen's
    pub fn open_web_guide(&mut self) {
        note!("iptv: the guide opens in the web Lumen");
        launch_web(guide_params(), "guide".to_string());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "jf:0123456789abcdef0123456789abcdef";

    fn fixture() -> Vec<Channel> {
        parse(&std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/livetv-row.json")).unwrap())
    }

    #[test]
    fn the_web_lumens_row_is_read_in_its_order_with_logos_and_now_and_next() {
        let channels = fixture();
        assert_eq!(channels.len(), 6);
        let first = &channels[0];
        assert_eq!((first.id.as_str(), first.number.as_str(), first.name.as_str()), ("jf:0a1b2c3d4e5f60718293a4b5c6d7e8f9", "1", "Canal Un"));
        assert!(first.logo.as_deref().is_some_and(|u| u.starts_with("http://jellyfin.invalid/Items/")));
        assert_eq!(first.on.len(), 2);
        assert_eq!(first.on[0].title, "Le journal du soir");
        assert!(first.on[0].end <= first.on[1].start);
        assert!(channels.iter().all(|c| is_iptv(&c.id)));
        assert!(channels.iter().any(|c| c.logo.is_none()));
    }

    #[test]
    fn the_fixture_logos_are_where_the_row_looks_for_them() {
        for url in fixture().iter().filter_map(|c| c.logo.as_ref()) {
            let file = format!("{}/fixtures/{}", env!("CARGO_MANIFEST_DIR"), logo_file(url));
            assert!(std::path::Path::new(&file).exists(), "{file}");
        }
    }

    #[test]
    fn strange_values_are_left_out() {
        let text = r#"{"version":1,"channels":[
            {"id":"1_41_1_1_4164_8199_9018","name":"Aerial"},
            {"id":"jf:0123456789ABCDEF0123456789ABCDEF","name":"Capitals"},
            {"id":"jf:0123","name":"Short"},
            {"id":"jf:0123456789abcdef0123456789abcdef","name":"   "},
            {"id":"jf:0123456789abcdef0123456789abcdef","name":"Good","number":7,
             "logo":"http://jellyfin.invalid/Items/x/Images/Primary?api_key=secret",
             "now":{"title":"Backwards","start":200,"end":100},
             "next":{"title":"Fine","start":1795555000,"end":1795558600}},
            {"id":"jf:0123456789abcdef0123456789abcdef","name":"Twice"},
            {"id":"jf:11111111111111111111111111111111","name":"Bad logo","number":"1234567890123456",
             "logo":"file:///etc/passwd",
             "now":{"title":"Too long","start":0,"end":200000},
             "next":{"title":"","start":1,"end":2}},
            {"id":"jf:22222222222222222222222222222222","name":"Token","logo":"https://j.invalid/i.png?Tag=a&X-Emby-Token=t",
             "now":{"title":"Half second","start":1.5,"end":10}},
            {"id":"jf:33333333333333333333333333333333","name":"Line\nbreak"}
        ]}"#;
        let got = parse(text);
        let names: Vec<&str> = got.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["Good", "Bad logo", "Token"]);
        assert_eq!((got[0].number.as_str(), got[0].logo.clone(), got[0].on.len(), got[0].on[0].title.as_str()), ("7", None, 1, "Fine"));
        assert_eq!((got[1].number.as_str(), got[1].logo.clone(), got[1].on.len()), ("", None, 0));
        assert_eq!((got[2].logo.clone(), got[2].on.len()), (None, 0));
        assert!(parse("not json").is_empty());
        assert!(parse(r#"{"channels":[{"id":"jf:0123456789abcdef0123456789abcdef","name":"No version"}]}"#).is_empty());
        assert!(parse(r#"{"version":2,"channels":[{"id":"jf:0123456789abcdef0123456789abcdef","name":"Later"}]}"#).is_empty());
        assert!(parse(r#"{"version":1,"channels":{}}"#).is_empty());
        let many: Vec<String> = (0..80).map(|i| format!(r#"{{"id":"jf:{i:032x}","name":"C{i}"}}"#)).collect();
        assert_eq!(parse(&format!(r#"{{"version":1,"channels":[{}]}}"#, many.join(","))).len(), MOST);
    }

    #[test]
    fn a_logo_address_keeps_its_tag_but_never_a_token() {
        assert!(url_ok("http://jellyfin.invalid/Items/a/Images/Primary?fillHeight=200&quality=90&tag=abc"));
        assert!(!url_ok("http://jellyfin.invalid/Items/a/Images/Primary?tag=abc&api_key=x"));
        assert!(!url_ok("http://jellyfin.invalid/Items/a/Images/Primary?ApiKey=x"));
        assert!(!url_ok("http://jellyfin.invalid/a b.png"));
    }

    #[test]
    fn aerial_channels_keep_the_row_and_iptv_ones_fill_it_only_without_them() {
        assert!(shows_iptv(true, 0, 3));
        assert!(!shows_iptv(true, 12, 3));
        assert!(!shows_iptv(false, 0, 3));
        assert!(!shows_iptv(true, 0, 0));
        assert!(guide_on_web(0));
        assert!(!guide_on_web(12));
    }

    #[test]
    fn the_row_has_the_guide_then_each_channel_with_what_is_on_and_next_takes_over_when_now_ends() {
        let channels = fixture();
        let first = &channels[0];
        let logos: HashMap<String, String> = [(first.logo.clone().unwrap(), "/store/logo.png".to_string())].into();
        let t = first.on[0].start + 60;
        let row = shown(&channels, &logos, t);
        assert_eq!(row.len(), channels.len() + 1);
        assert_eq!(row[0].id, GUIDE_TILE);
        assert_eq!(row[1].id, first.id);
        assert_eq!(row[1].logo.as_deref(), Some("/store/logo.png"));
        assert_eq!(row[1].now.as_ref().map(|p| p.title.as_str()), Some("Le journal du soir"));
        assert_eq!(row[1].next.as_ref().map(|p| p.title.as_str()), Some(first.on[1].title.as_str()));
        assert_eq!(row[2].logo, None);
        let later = shown(&channels, &logos, first.on[1].start + 1);
        assert_eq!(later[1].now.as_ref().map(|p| p.title.as_str()), Some(first.on[1].title.as_str()));
        assert_eq!(later[1].next, None);
    }

    #[test]
    fn ok_opens_the_web_lumens_live_player_and_the_guide_its_guide() {
        assert_eq!(live_params(ID), json!({"live": ID, "from": "com.samrenfrew.lumen.native"}));
        assert_eq!(guide_params(), json!({"view": "guide"}));
        assert!(is_iptv(ID));
        assert!(!is_iptv("1_41_1_1_4164_8199_9018"));
        assert!(!is_iptv(GUIDE_TILE));
    }
}
