// The Search tab of native Films (docs/plans/native-films.md, U6), as the web's Media.tsx search: one field for the library and the
// catalog, sent SEARCH_AFTER_MS after the last key once it has two letters; an older answer that comes late is dropped.
//
// Where the titles come from: Jellyfin's own search (jellyfin::search) when signed in, and beside it the first plugin's catalog
// (`CatalogSource::search`, the titles not in the library) when a plugin gives one; both are asked at once. The library's copy of a
// title wins (matched on films' and series' TMDB ids). No plugin: Jellyfin alone. When nothing came and a server failed, the tab says
// which (the plugin's name before Jellyfin's) instead of « Nothing found ».
//
// Typing: the on-screen keyboard (crate::keyboard, the one Settings uses), drawn under the tabs while the keyboard has the focus; the
// results are poster rows (rows.rs, poster.rs) with the title sheet over them once the focus goes down to them. Keys: Down from the
// tabs reaches the keyboard; Up from its first row returns to the tabs; Down from its bottom row reaches the results; Up from the
// results' first row (or their buttons) comes back to the keyboard; Back from the keyboard goes to the results, else closes.
//
// LG's own keyboard through SDL text input is unproven in the jail (verify): it stays behind SDL_TEXT_INPUT, off. With it on, entering
// the keyboard calls SDL_StartTextInput and SDL_TEXTINPUT's text is typed into the field (main.rs → App::films_text).
//
// The web keeps no recent searches, so neither does this. Voice (the remote's mic) is not done: LG's voice service is not reachable
// from here without a TV to try it on.
use super::library::{Card, Shelf};
use super::rows::EDGE;
use crate::draw::{Draw, Style};
use crate::home::Key;
use crate::i18n::{later, t, t_as};
use crate::jellyfin;
use crate::keyboard::{Keyboard, Pressed};
use crate::layout::Layout;
use crate::plugins::{self, Hook, Outcome};
use lumen_plugin_api::{ItemKind, Jellyfin, Kind, MediaItem, PluginError, Title};
use std::sync::{mpsc, Arc, Mutex};

pub const SEARCH_AFTER_MS: u32 = 400;
/// fewer letters than this ask nothing (« Type a title »)
pub const MIN_LETTERS: usize = 2;
pub const RESULTS: &str = later("Results");
/// (verify) LG's keyboard through SDL text input; off until seen on the TV. LUMEN_SDL_TEXT_INPUT=1 turns it on in a host run.
pub const SDL_TEXT_INPUT: bool = false;

/// the keyboard's letters, shared with a plugin form's line of text (panels.rs)
pub const KEY_ROWS: [&str; 4] = ["1234567890", "qwertyuiop", "asdfghjklé", "zxcvbnm'-:"];
const KEY_ACTIONS: [&str; 3] = [later("Space"), later("Delete"), later("Clear")];
const KEY_W: f32 = 72.0;
pub const KEY_H: f32 = 64.0;
pub const KEY_GAP: f32 = 10.0;
const FIELD_TOP: f32 = 136.0;
pub const FIELD_H: f32 = 64.0;
const KEYS_TOP: f32 = 226.0;
/// the field while the results have the focus: a pill on the tabs' line, left
const PILL_TOP: f32 = 44.0;
const PILL_H: f32 = 68.0;
const PILL_W: f32 = 440.0;

const FIELD: Style = Style { px: 30, weight: "500", spacing_em: 0.0, feature: "", ink: [0.067, 0.067, 0.067], shadows: &[] };
const PILL: Style = Style { px: 26, weight: "500", spacing_em: 0.0, feature: "", ink: [1.0, 1.0, 1.0], shadows: &[] };
const KEY: Style = Style { px: 28, weight: "500", spacing_em: 0.0, feature: "", ink: [1.0, 1.0, 1.0], shadows: &[] };
const KEY_FOCUSED: Style = Style { weight: "600", ink: [0.067, 0.067, 0.067], ..KEY };
const HINT: Style = Style { px: 22, weight: "500", spacing_em: 0.0, feature: "", ink: [0.85, 0.85, 0.87], shadows: &[] };

/// What a search found
#[derive(Clone, Debug, PartialEq)]
pub enum Found {
    /// the results' rows (none: nothing matched)
    Rows(Vec<Shelf>),
    /// nothing came and this server failed
    Down(String),
}

/// Where a key in the keyboard sends the focus
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leave {
    Stay,
    Tabs,
    Results,
    Close,
}

pub struct Search {
    pub keyboard: Keyboard,
    /// when the last key changed the text, while a search waits to be sent
    edited_at: Option<u32>,
    seq: u64,
    searching: bool,
    found: Option<Found>,
    shelves: Vec<Shelf>,
    text_input: bool,
}

impl Default for Search {
    fn default() -> Search {
        Search { keyboard: Keyboard::new(&KEY_ROWS, KEY_ACTIONS.len()), edited_at: None, seq: 0, searching: false, found: None, shelves: Vec::new(), text_input: false }
    }
}

impl Search {
    pub fn query(&self) -> &str {
        self.keyboard.typed.trim()
    }

    pub fn shelves(&self) -> &[Shelf] {
        &self.shelves
    }

    /// The text changed: a search is sent SEARCH_AFTER_MS after the last change; too short, the results go and nothing is asked
    pub fn edited(&mut self, now: u32) {
        if self.query().chars().count() < MIN_LETTERS {
            self.seq += 1;
            self.edited_at = None;
            self.searching = false;
            self.found = None;
            self.shelves.clear();
        } else {
            self.searching = true;
            self.edited_at = Some(now);
        }
    }

    /// The search to send now, once the keys have rested: its number and its text
    pub fn due(&mut self, now: u32) -> Option<(u64, String)> {
        let at = self.edited_at?;
        if now.wrapping_sub(at) < SEARCH_AFTER_MS {
            return None;
        }
        self.edited_at = None;
        self.seq += 1;
        Some((self.seq, self.query().to_string()))
    }

    /// How long until the search is sent
    pub fn wait_ms(&self, now: u32) -> Option<u32> {
        self.edited_at.map(|at| SEARCH_AFTER_MS.saturating_sub(now.wrapping_sub(at)).max(1))
    }

    /// An answer came; false when a later search was sent since (it is dropped)
    pub fn came(&mut self, seq: u64, found: Found) -> bool {
        if seq != self.seq || self.edited_at.is_some() {
            return false;
        }
        self.searching = false;
        self.shelves = match &found {
            Found::Rows(rows) => rows.clone(),
            Found::Down(_) => Vec::new(),
        };
        self.found = Some(found);
        true
    }

    /// What the tab says with no results
    pub fn empty_text(&self) -> String {
        if self.query().chars().count() < MIN_LETTERS {
            t("Type a title").into()
        } else if self.searching {
            t("Searching…").into()
        } else if let Some(Found::Down(name)) = &self.found {
            t("{name} is not answering").replace("{name}", name)
        } else {
            t("Nothing found").into()
        }
    }

    /// A key while the keyboard has the focus
    pub fn key(&mut self, key: Key, now: u32) -> Leave {
        let has_results = !self.shelves.is_empty();
        match self.keyboard.key(key) {
            Pressed::Typed => self.edited(now),
            Pressed::Action(0) => {
                if !self.keyboard.typed.is_empty() && !self.keyboard.typed.ends_with(' ') {
                    self.keyboard.typed.push(' ');
                    self.edited(now);
                }
            }
            Pressed::Action(1) => {
                self.keyboard.delete();
                self.edited(now);
            }
            Pressed::Action(_) => {
                self.keyboard.typed.clear();
                self.edited(now);
            }
            Pressed::OffTop => return Leave::Tabs,
            Pressed::OffBottom if has_results => return Leave::Results,
            Pressed::None if key == Key::Back => return if has_results { Leave::Results } else { Leave::Close },
            _ => {}
        }
        Leave::Stay
    }

    /// Text from LG's keyboard (SDL_TEXTINPUT), when SDL_TEXT_INPUT is on
    pub fn typed_text(&mut self, text: &str, now: u32) {
        if text_input_on() && !text.is_empty() {
            self.keyboard.typed.push_str(text);
            self.edited(now);
        }
    }

    /// SDL text input follows the keyboard's focus (only with SDL_TEXT_INPUT); draw thread
    pub fn want_text_input(&mut self, on: bool) {
        if !text_input_on() || on == self.text_input {
            return;
        }
        self.text_input = on;
        crate::note!("films: SDL text input {}", if on { "on" } else { "off" });
        unsafe {
            if on {
                crate::ffi::SDL_StartTextInput();
            } else {
                crate::ffi::SDL_StopTextInput();
            }
        }
    }
}

fn text_input_on() -> bool {
    SDL_TEXT_INPUT || std::env::var("LUMEN_SDL_TEXT_INPUT").is_ok_and(|v| v == "1")
}

// ---------- what is asked ----------

/// The results from the library's titles (`mine`) and the catalog's (`theirs`: the plugin's name and its answer; none without a
/// plugin), the library's copy of a title first and alone.
pub fn merge(mine: Result<Vec<MediaItem>, PluginError>, theirs: Option<(&str, Result<Vec<Title>, PluginError>)>, j: Option<&Jellyfin>) -> Found {
    let mut down = String::new();
    // signed out of Jellyfin is not a failure: the search has no library, as the web's
    let mine = match mine {
        Ok(list) => list,
        Err(why) => {
            if why.code.as_deref() != Some("sign-in") {
                down = "Jellyfin".into();
            }
            Vec::new()
        }
    };
    let theirs = match theirs {
        Some((_, Ok(list))) => list,
        Some((name, Err(_))) => {
            down = name.to_string();
            Vec::new()
        }
        None => Vec::new(),
    };
    let kind_of = |it: &MediaItem| if it.kind == ItemKind::Movie { Kind::Movie } else { Kind::Tv };
    let have: Vec<(Kind, &str)> = mine.iter().filter_map(|it| Some((kind_of(it), it.tmdb_id.as_deref()?))).collect();
    let mut cards: Vec<Card> = mine.iter().map(|it| Card::of_item(it, j)).collect();
    cards.extend(theirs.iter().filter(|x| !have.contains(&(x.kind, x.tmdb_id.as_str()))).map(Card::of_title));
    let mut seen = std::collections::HashSet::new();
    cards.retain(|c| seen.insert(c.key.clone()));
    if cards.is_empty() && !down.is_empty() {
        return Found::Down(down);
    }
    Found::Rows(if cards.is_empty() { Vec::new() } else { vec![Shelf { id: "results".into(), label: RESULTS.into(), cards }] })
}

/// Asks Jellyfin and the first plugin's catalog at once, and gives `then` what they found, on a worker.
pub fn run(text: String, then: impl FnOnce(Found) + Send + 'static) {
    let (tx, rx) = mpsc::channel();
    let asked = text.clone();
    std::thread::spawn(move || {
        let _ = tx.send(jellyfin::search(&jellyfin::context(), &asked));
    });
    let mine = move || rx.recv().unwrap_or_else(|_| Err(PluginError::new("no answer")));
    let registry = plugins::registry();
    let plugin = registry.and_then(|r| r.first(Hook::Catalog).map(|id| (r, id)));
    let Some((registry, id)) = plugin else {
        std::thread::spawn(move || then(merge(mine(), None, jellyfin::sign_in().as_ref())));
        return;
    };
    let name = registry.list().into_iter().find(|p| p.id == id).map_or(id, |p| p.name);
    // the answer is made once: by the plugin's answer, or here when the plugin went off in between
    let finish = Arc::new(Mutex::new(Some((mine, then))));
    let by_plugin = finish.clone();
    let asked = registry.catalog(
        "search",
        move |cat, cx| cat.search(cx, &text),
        move |outcome| {
            let theirs = match outcome {
                Outcome::Done(list) => Ok(list),
                Outcome::Refused(why) => Err(why),
                Outcome::Failed(why) => Err(PluginError::new(why)),
            };
            let Some((mine, then)) = by_plugin.lock().ok().and_then(|mut f| f.take()) else { return };
            // Jellyfin is waited for off the plugin's worker
            std::thread::spawn(move || then(merge(mine(), Some((name, theirs)), jellyfin::sign_in().as_ref())));
        },
    );
    if !asked {
        if let Some((mine, then)) = finish.lock().ok().and_then(|mut f| f.take()) {
            std::thread::spawn(move || then(merge(mine(), None, jellyfin::sign_in().as_ref())));
        }
    }
}

/// a title's name for matching: lower case, French accents off
fn plain(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .map(|c| match c {
            'à' | 'â' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'î' | 'ï' => 'i',
            'ô' | 'ö' => 'o',
            'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            c => c,
        })
        .collect()
}

/// The search over a fixed library (host shots, TV-less runs): its titles whose name holds the text, each once.
pub fn in_fixture(library: &[Shelf], text: &str) -> Found {
    let words = plain(text);
    let mut seen = std::collections::HashSet::new();
    let cards: Vec<Card> = library.iter().flat_map(|s| &s.cards).filter(|c| plain(&c.title).contains(&words) && seen.insert(c.key.clone())).cloned().collect();
    Found::Rows(if cards.is_empty() { Vec::new() } else { vec![Shelf { id: "results".into(), label: RESULTS.into(), cards }] })
}

// ---------- drawing ----------

/// The field and, while it has the focus, the keyboard under it; else the field as a pill on the tabs' line.
pub fn draw(d: &mut Draw, layout: &mut Layout, s: &Search, typing: bool) {
    let placeholder = t("Films and series, yours or to request");
    if !typing {
        let text = if s.keyboard.typed.is_empty() { placeholder } else { &s.keyboard.typed };
        d.fill(EDGE, PILL_TOP, PILL_W, PILL_H, PILL_H / 2.0, [1.0, 1.0, 1.0, 0.1]);
        let line = layout.fit(&d.fonts, text, &PILL, PILL_W - 60.0);
        if let Some(words) = d.text(&line, &PILL) {
            words.draw(d, EDGE + 30.0, PILL_TOP + 44.0, if s.keyboard.typed.is_empty() { 0.55 } else { 0.9 });
        }
        return;
    }
    let width = keys_width();
    draw_field(d, layout, &s.keyboard.typed, placeholder, EDGE, FIELD_TOP, width);
    draw_keys(d, &s.keyboard, EDGE, KEYS_TOP, width, |c| (if c == 2 { t_as("Clear (keyboard)", KEY_ACTIONS[c]) } else { t(KEY_ACTIONS[c]) }).to_string());
    let hint = t("Arrows and OK type · Down reaches the results");
    let left = EDGE + width + 60.0;
    let line = layout.fit(&d.fonts, hint, &HINT, crate::gfx::DESIGN_W - left - EDGE);
    if let Some(words) = d.text(&line, &HINT) {
        words.draw(d, left, FIELD_TOP + 40.0, 0.6);
    }
}

/// The keyboard's width: its first row's keys
pub fn keys_width() -> f32 {
    KEY_ROWS[0].chars().count() as f32 * (KEY_W + KEY_GAP) - KEY_GAP
}

/// The white field with what is typed (its end, when it is longer than the field) and the caret, or the placeholder
pub fn draw_field(d: &mut Draw, layout: &mut Layout, typed: &str, placeholder: &str, x: f32, top: f32, width: f32) {
    d.fill(x, top, width, FIELD_H, FIELD_H / 2.0, [1.0, 1.0, 1.0, 1.0]);
    let room = width - 60.0;
    let mut shown = typed.to_string();
    while !shown.is_empty() && layout.width(&d.fonts, &shown, &FIELD) > room {
        shown.remove(0);
    }
    let baseline = top + 43.0;
    let mut caret_x = x + 30.0;
    if shown.is_empty() {
        let line = layout.fit(&d.fonts, placeholder, &FIELD, room);
        if let Some(words) = d.text(&line, &FIELD) {
            words.draw(d, x + 30.0, baseline, 0.45);
        }
    } else if let Some(words) = d.text(&shown, &FIELD) {
        words.draw(d, x + 30.0, baseline, 1.0);
        caret_x += words.advance + 3.0;
    }
    d.fill(caret_x, top + 13.0, 3.0, FIELD_H - 26.0, 1.5, [0.067, 0.067, 0.067, 1.0]);
}

/// The keys from `top`, the focused one grown over its neighbours; `action` names a key of the action row
pub fn draw_keys(d: &mut Draw, k: &Keyboard, x: f32, top: f32, width: f32, action: impl Fn(usize) -> String) {
    let wide = (width - (k.actions() - 1) as f32 * KEY_GAP) / k.actions() as f32;
    let mut keys: Vec<(usize, usize, f32, f32, f32)> = Vec::new();
    for r in 0..=k.action_row() {
        let (kw, n) = if r < k.action_row() { (KEY_W, k.width(r)) } else { (wide, k.actions()) };
        for c in 0..n {
            keys.push((r, c, x + c as f32 * (kw + KEY_GAP), top + r as f32 * (KEY_H + KEY_GAP), kw));
        }
    }
    // the focused key last, so it grows over its neighbours
    keys.sort_by_key(|key| (key.0, key.1) == k.at);
    for (r, c, x, y, w) in keys {
        let focused = (r, c) == k.at;
        let scale = if focused { 1.08 } else { 1.0 };
        let (bw, bh) = (w * scale, KEY_H * scale);
        let (bx, by) = (x - (bw - w) / 2.0, y - (bh - KEY_H) / 2.0);
        d.fill(bx, by, bw, bh, 20.0 * scale, if focused { [1.0, 1.0, 1.0, 1.0] } else { [1.0, 1.0, 1.0, 0.1] });
        let label = k.letter(r, c).unwrap_or_else(|| action(c));
        let style = if focused { &KEY_FOCUSED } else { &KEY };
        if let Some(words) = d.text(&label, style) {
            words.draw(d, x + (w - words.advance) / 2.0, y + 43.0, if focused { 1.0 } else { 0.94 });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(s: &mut Search, text: &str, now: u32) {
        s.keyboard.typed = text.into();
        s.edited(now);
    }

    fn film(id: &str, tmdb: Option<&str>) -> MediaItem {
        MediaItem { id: id.into(), title: id.into(), tmdb_id: tmdb.map(str::to_string), ..MediaItem::default() }
    }

    fn title(tmdb: &str, kind: Kind) -> Title {
        Title { tmdb_id: tmdb.into(), kind, title: tmdb.into(), ..Title::default() }
    }

    fn keys(f: &Found) -> Vec<String> {
        match f {
            Found::Rows(rows) => rows.iter().flat_map(|r| r.cards.iter().map(|c| c.key.clone())).collect(),
            Found::Down(name) => vec![format!("down:{name}")],
        }
    }

    #[test]
    fn a_search_goes_400_ms_after_the_last_key_and_not_before() {
        let mut s = Search::default();
        typed(&mut s, "du", 1000);
        assert_eq!(s.wait_ms(1100), Some(300));
        typed(&mut s, "dun", 1300);
        assert_eq!(s.due(1600), None);
        assert_eq!(s.empty_text(), "Searching…");
        assert_eq!(s.due(1700), Some((1, "dun".into())));
        assert_eq!((s.due(2000), s.wait_ms(2000)), (None, None));
    }

    #[test]
    fn fewer_than_two_letters_ask_nothing_and_drop_the_answer_on_its_way() {
        let mut s = Search::default();
        typed(&mut s, "dune", 0);
        let (seq, _) = s.due(500).unwrap();
        typed(&mut s, " d ", 600);
        assert_eq!((s.due(2000), s.empty_text()), (None, "Type a title".to_string()));
        assert!(!s.came(seq, Found::Rows(vec![Shelf::default()])));
        assert!(s.shelves().is_empty());
    }

    #[test]
    fn an_older_answer_that_comes_late_is_dropped() {
        let mut s = Search::default();
        typed(&mut s, "al", 0);
        let (first, _) = s.due(400).unwrap();
        typed(&mut s, "ali", 500);
        let (second, text) = s.due(900).unwrap();
        assert_eq!(text, "ali");
        let rows = vec![Shelf { id: "results".into(), ..Shelf::default() }];
        assert!(!s.came(first, Found::Rows(vec![])));
        assert!(s.came(second, Found::Rows(rows)));
        assert_eq!(s.shelves().len(), 1);
        // and none is taken while keys are still coming
        typed(&mut s, "alie", 1000);
        assert!(!s.came(second, Found::Down("Jellyfin".into())));
    }

    #[test]
    fn the_library_copy_of_a_title_wins_over_the_catalogs() {
        let mine = Ok(vec![film("a", Some("603")), film("b", None)]);
        let theirs = Ok(vec![title("603", Kind::Movie), title("603", Kind::Tv), title("7", Kind::Movie)]);
        let found = merge(mine, Some(("Ciné Pierro", theirs)), None);
        assert_eq!(keys(&found), ["jf:a", "jf:b", "t:tv603", "t:movie7"]);
        let Found::Rows(rows) = found else { panic!() };
        assert_eq!((rows.len(), rows[0].label.as_str()), (1, "Results"));
    }

    #[test]
    fn without_a_plugin_jellyfin_alone_and_signed_out_is_not_a_failure() {
        assert_eq!(keys(&merge(Ok(vec![film("a", None)]), None, None)), ["jf:a"]);
        assert_eq!(merge(Err(PluginError::with_code("sign-in", "no")), None, None), Found::Rows(vec![]));
        assert_eq!(merge(Err(PluginError::with_code("network", "no")), None, None), Found::Down("Jellyfin".into()));
    }

    #[test]
    fn a_failing_server_is_named_only_when_nothing_came_the_plugin_first() {
        // the plugin failed, Jellyfin answered: its titles, no complaint
        assert_eq!(keys(&merge(Ok(vec![film("a", None)]), Some(("Ciné Pierro", Err(PluginError::new("off")))), None)), ["jf:a"]);
        // Jellyfin failed, the plugin answered
        assert_eq!(keys(&merge(Err(PluginError::new("off")), Some(("Ciné Pierro", Ok(vec![title("1", Kind::Movie)]))), None)), ["t:movie1"]);
        // both failed: the plugin is named
        let both = merge(Err(PluginError::new("off")), Some(("Ciné Pierro", Err(PluginError::new("off")))), None);
        assert_eq!(both, Found::Down("Ciné Pierro".into()));
        let mut s = Search::default();
        typed(&mut s, "xy", 0);
        let (seq, _) = s.due(400).unwrap();
        s.came(seq, both);
        assert_eq!(s.empty_text(), "{name} is not answering".replace("{name}", "Ciné Pierro"));
        // nothing matched anywhere
        assert_eq!(merge(Ok(vec![]), Some(("Ciné Pierro", Ok(vec![]))), None), Found::Rows(vec![]));
    }

    #[test]
    fn the_keyboard_types_spaces_deletes_and_leaves_by_its_edges() {
        let mut s = Search::default();
        // q, then down to « a », OK
        assert_eq!(s.key(Key::Ok, 0), Leave::Stay);
        s.key(Key::Down, 10);
        s.key(Key::Ok, 20);
        assert_eq!(s.keyboard.typed, "qa");
        assert!(s.wait_ms(20).is_some());
        // the action row: Space, Delete, Clear
        s.key(Key::Down, 30);
        s.key(Key::Down, 40);
        assert_eq!(s.keyboard.at, (4, 0));
        s.key(Key::Ok, 50);
        s.key(Key::Ok, 60);
        assert_eq!(s.keyboard.typed, "qa ");
        s.key(Key::Right, 70);
        s.key(Key::Ok, 80);
        assert_eq!(s.keyboard.typed, "qa");
        // no results yet: Down stays, Back closes
        assert_eq!(s.key(Key::Down, 90), Leave::Stay);
        assert_eq!(s.key(Key::Back, 100), Leave::Close);
        let (seq, _) = s.due(1000).unwrap();
        s.came(seq, Found::Rows(vec![Shelf { id: "results".into(), ..Shelf::default() }]));
        assert_eq!(s.key(Key::Down, 1100), Leave::Results);
        assert_eq!(s.key(Key::Back, 1200), Leave::Results);
        s.key(Key::Right, 1300);
        s.key(Key::Ok, 1400);
        assert_eq!(s.keyboard.typed, "");
        for _ in 0..4 {
            s.key(Key::Up, 1500);
        }
        assert_eq!(s.key(Key::Up, 1600), Leave::Tabs);
    }

    #[test]
    fn on_the_screen_the_keyboard_sits_between_the_tabs_and_the_results() {
        use super::super::screen::{FilmsScreen, Outcome, Tab, Zone};
        use lumen_plugin_api::MediaItem;
        let card = |id: &str, name: &str| Card::of_item(&MediaItem { id: id.into(), title: name.into(), ..MediaItem::default() }, None);
        let mut f = FilmsScreen::fixed(vec![Shelf { id: "a".into(), label: "A".into(), cards: vec![card("1", "Dune"), card("2", "Amélie")] }]);
        f.tick(0);
        for (k, at) in [(Key::Up, 10), (Key::Up, 20), (Key::Right, 30), (Key::Right, 40), (Key::Down, 50)] {
            f.key(k, at);
        }
        assert_eq!((f.tab(), f.zone()), (Tab::Search, Zone::Keyboard));
        // nothing typed: the keyboard keeps Down
        f.key(Key::Down, 60);
        f.key(Key::Down, 70);
        f.key(Key::Down, 80);
        f.key(Key::Down, 90);
        assert_eq!(f.zone(), Zone::Keyboard);
        f.key(Key::Up, 100);
        f.key(Key::Up, 110);
        // « d », « u » (row 2, col 2; row 1, col 6): Up from Space lands on « x », the key over its middle
        f.key(Key::Right, 130);
        f.key(Key::Ok, 140);
        f.key(Key::Up, 150);
        for at in 0..4 {
            f.key(Key::Right, 160 + at);
        }
        f.key(Key::Ok, 200);
        assert!(f.shelves().is_empty());
        assert_eq!(f.typed(), "du");
        assert!(!f.tick(500));
        assert!(f.tick(600));
        assert_eq!(f.shelves()[0].cards[0].title, "Dune");
        // the sheet waits for the focus to reach the results
        f.tick(2000);
        assert!(f.hero().is_none());
        for at in 0..3 {
            f.key(Key::Down, 2100 + at);
        }
        f.key(Key::Down, 2200);
        assert_eq!(f.zone(), Zone::Rows);
        f.tick(2300);
        assert_eq!(f.hero().unwrap().title, "Dune");
        // Up: the title's buttons, then the keyboard; Back from it returns to the results, Back there closes
        f.key(Key::Up, 2400);
        assert_eq!(f.zone(), Zone::Buttons);
        f.key(Key::Up, 2500);
        assert_eq!(f.zone(), Zone::Keyboard);
        f.key(Key::Back, 2600);
        assert_eq!(f.zone(), Zone::Rows);
        assert_eq!(f.key(Key::Back, 2700), Outcome::Close);
    }

    #[test]
    fn the_fixture_search_finds_titles_without_their_accents_once_each() {
        let card = |id: &str, name: &str| Card { key: id.into(), title: name.into(), ..Card::default() };
        let lib = vec![
            Shelf { id: "a".into(), label: "A".into(), cards: vec![card("1", "Dune : deuxième partie"), card("2", "Amélie")] },
            Shelf { id: "b".into(), label: "B".into(), cards: vec![card("1", "Dune : deuxième partie")] },
        ];
        assert_eq!(keys(&in_fixture(&lib, "DEUXIEME")), ["1"]);
        assert_eq!(keys(&in_fixture(&lib, "zzz")), Vec::<String>::new());
    }
}
