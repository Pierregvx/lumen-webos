// Native Films & series (docs/plans/native-films.md, U1 and U2): the tabs Library, Discover and Search over rows of posters, with the
// focused title large above them (sheet.rs), as the web's screens/Media.tsx.
//
// Keys, as on the web: Left/Right and Up/Down move along the rows; OK on a poster (or Up from the first row) reaches the title's buttons,
// Play first, so OK twice plays; Back from them returns to the row; Up from the buttons reaches the tabs, where Left/Right switch tab. Back
// from the rows closes the screen.
//
// The sheet follows the focus once it rests for HERO_AFTER_MS, so only the picture of the title stopped on is fetched. Discover's rows
// come from discover.rs (U3); « Ce soir ? » is tonight.rs (U7), drawn over the screen. Search (U6) is search.rs, with its keyboard as a
// zone of its own between the tabs and the results.
//
// Until lot I1 rewires the home tile, the screen opens only from the dev view {"view":"films-native"} (and the host shot `films`).
use super::discover::{self, Discover};
use super::images::{Images, Kind as PictureKind};
use super::library::{self, Card, Missing, Shelf};
use super::rows::{self, Grid, Moved, EDGE, LABEL_PX, POSTERS_DOWN, ROWS_TOP, ROW_STEP};
use super::search::{self, Leave, Search};
use super::sheet::{self, Button, Now};
use super::tonight::Tonight;
use super::{poster, WEB_LUMEN};
use crate::draw::{Draw, Style};
use crate::ffi::*;
use crate::gfx::{Gfx, Tex, DESIGN_H, DESIGN_W};
use crate::home::Key;
use crate::i18n::{t, ts};
use crate::layout::Layout;
use crate::plugins::{self, Outcome as Answer};
use crate::{note, post, ticks, App, APP_ID};
use lumen_plugin_api::{ActionResult, Availability, Chip, ItemKind, Kind, Score, Title, TitleAction, TitleRef};
use serde_json::{json, Value};
use std::collections::HashMap;

pub const HERO_AFTER_MS: u32 = 250;
const YOUTUBE: &str = "youtube.leanback.v4";
const BG: [f32; 3] = [0.133, 0.149, 0.227];
const SHADE: [f32; 3] = [5.0 / 255.0, 7.0 / 255.0, 15.0 / 255.0];
const SHADE_W: usize = 96;
const SHADE_H: usize = 54;
const TABS_TOP: f32 = 44.0;
const TAB_H: f32 = 56.0;
const TAB_PAD: f32 = 30.0;

const TAB: Style = Style { px: 26, weight: "500", spacing_em: 0.0, feature: "", ink: [1.0, 1.0, 1.0], shadows: &[] };
const TAB_ON: Style = Style { weight: "600", ..TAB };
const TAB_FOCUSED: Style = Style { weight: "600", ink: [0.067, 0.067, 0.067], ..TAB };
const LABEL: Style = Style { px: 26, weight: "600", spacing_em: 0.0, feature: "", ink: [0.92, 0.92, 0.94], shadows: &[] };
const EMPTY: Style = Style { px: 28, weight: "500", spacing_em: 0.0, feature: "", ink: [0.85, 0.85, 0.87], shadows: &[] };
const RETRY: Style = Style { px: 24, ..EMPTY };

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Library,
    Discover,
    Search,
}

const TABS: [Tab; 3] = [Tab::Library, Tab::Discover, Tab::Search];

impl Tab {
    fn name(self) -> &'static str {
        match self {
            Tab::Library => t("Library"),
            Tab::Discover => t("Discover"),
            Tab::Search => t("Search"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zone {
    Tabs,
    Buttons,
    Rows,
    /// the Search tab's keyboard
    Keyboard,
}

/// What a button asks the app to do
#[derive(Clone, Debug, PartialEq)]
pub enum Press {
    Play(Card),
    Request(Card),
    Status(String),
    Trailer(String),
    Rate(Card),
    /// a plugin's button: its place in `actions`
    Action(usize),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    Stay,
    Close,
    Press(Press),
    /// read the library again (OK under « … is not answering »)
    Retry,
}

/// What a library title is played as: its Jellyfin id (an episode or a film; a series, its id) and where it was left.
pub fn play_params(card: &Card) -> Option<Value> {
    let (id, ticks) = match (&card.item, card.known()) {
        (Some(it), _) => (it.id.clone(), it.resume_ticks.unwrap_or(0)),
        (None, Some(t)) => (t.jellyfin_id.clone()?, 0),
        _ => return None,
    };
    let hex = id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit());
    hex.then(|| json!({"play": {"id": id.to_ascii_lowercase(), "ticks": ticks}, "from": APP_ID}))
}

/// What a plugin is told of a title (the web's refOf)
pub fn title_ref(card: &Card) -> Option<TitleRef> {
    if card.tile.is_some() {
        return None;
    }
    if let Some(it) = &card.item {
        let episode = it.kind == ItemKind::Episode;
        return Some(TitleRef {
            kind: if it.kind == ItemKind::Movie { Kind::Movie } else { Kind::Tv },
            title: it.title.clone(),
            year: it.year,
            tmdb_id: if episode { card.record.as_ref().map(|r| r.tmdb_id.clone()) } else { it.tmdb_id.clone() },
            jellyfin_id: if episode { it.series_id.clone() } else { Some(it.id.clone()) },
            file_id: (it.kind != ItemKind::Series).then(|| it.id.clone()),
            here: true,
            details: card.record.clone(),
        });
    }
    let k = card.catalog.as_ref()?;
    Some(TitleRef {
        kind: k.kind,
        title: k.title.clone(),
        year: k.year,
        tmdb_id: Some(k.tmdb_id.clone()),
        jellyfin_id: k.jellyfin_id.clone(),
        file_id: None,
        here: k.availability == Availability::Available,
        details: card.record.clone(),
    })
}

/// The shade over the backdrop (theme/tokens.css --media-shade): dark on the left and along the foot, as a small picture stretched over
/// the screen, so it costs one quad.
fn shade_picture() -> Vec<u8> {
    let across = |stops: &[(f32, f32)], v: f32| {
        for pair in stops.windows(2) {
            let ((t0, a0), (t1, a1)) = (pair[0], pair[1]);
            if v <= t1 {
                return a0 + (a1 - a0) * ((v - t0) / (t1 - t0)).clamp(0.0, 1.0);
            }
        }
        stops[stops.len() - 1].1
    };
    let mut rgba = Vec::with_capacity(SHADE_W * SHADE_H * 4);
    for y in 0..SHADE_H {
        for x in 0..SHADE_W {
            let left = across(&[(0.0, 0.92), (0.45, 0.55), (0.75, 0.1), (1.0, 0.1)], (x as f32 + 0.5) / SHADE_W as f32);
            let bottom = across(&[(0.0, 0.95), (0.42, 0.6), (0.62, 0.0), (1.0, 0.0)], 1.0 - (y as f32 + 0.5) / SHADE_H as f32);
            let a = 1.0 - (1.0 - left) * (1.0 - bottom);
            rgba.extend(SHADE.iter().map(|c| (c * a * 255.0) as u8).chain([(a * 255.0) as u8]));
        }
    }
    rgba
}

pub struct FilmsScreen {
    tab: Tab,
    zone: Zone,
    /// None while it loads
    library: Option<Result<Vec<Shelf>, Missing>>,
    grid: Grid,
    hero: Option<Card>,
    moved_at: u32,
    button: usize,
    button_scroll: f32,
    actions: Vec<(&'static str, TitleAction)>,
    actions_for: (String, u64),
    records: HashMap<String, (Title, Vec<Chip>, Vec<Score>)>,
    images: Images<Tex>,
    layout: Layout,
    shade: Tex,
    /// the plugins and the network are used (not in a host shot)
    live: bool,
    pictures_waiting: bool,
    /// the Discover tab's rows (U3)
    pub(super) discover: Discover,
    /// « Ce soir ? » over the screen (U7)
    pub(super) tonight: Option<Tonight>,
    search: Search,
}

impl FilmsScreen {
    fn new(library: Option<Result<Vec<Shelf>, Missing>>, live: bool) -> FilmsScreen {
        let mut s = FilmsScreen {
            tab: Tab::Library,
            zone: Zone::Rows,
            library,
            grid: Grid::new(),
            hero: None,
            moved_at: 0,
            button: 0,
            button_scroll: 0.0,
            actions: Vec::new(),
            actions_for: (String::new(), u64::MAX),
            records: HashMap::new(),
            images: Images::new(),
            layout: Layout::new(),
            shade: Tex::default(),
            live,
            pictures_waiting: false,
            discover: Discover::default(),
            tonight: None,
            search: Search::default(),
        };
        s.grid.settle(shelves_of(s.tab, &s.library, &s.discover, &s.search));
        s
    }

    /// The screen over the library read from a plugin, else Jellyfin (it shows Loading… until it comes)
    pub fn live() -> FilmsScreen {
        load();
        FilmsScreen::new(None, true)
    }

    /// The screen over a fixed library (host shots, tests)
    pub fn fixed(shelves: Vec<Shelf>) -> FilmsScreen {
        FilmsScreen::new(Some(Ok(shelves)), false)
    }

    pub fn library_came(&mut self, read: Result<Vec<Shelf>, Missing>) {
        self.library = Some(read);
        self.grid.settle(shelves_of(self.tab, &self.library, &self.discover, &self.search));
    }

    pub fn shelves(&self) -> &[Shelf] {
        shelves_of(self.tab, &self.library, &self.discover, &self.search)
    }

    /// a part of Discover came: the focus stays on its row
    pub fn discover_came(&mut self, asked: u32, part: discover::Part) {
        let was_on = self.grid.focus(self.shelves()).map(|(r, _)| self.shelves()[r].id.clone());
        self.discover.came(asked, part);
        if self.tab == Tab::Discover {
            discover::keep_focus(&mut self.grid, was_on.as_deref(), self.discover.shelves());
        }
    }

    pub fn focused(&self) -> Option<&Card> {
        let (r, c) = self.grid.focus(self.shelves())?;
        self.shelves().get(r)?.cards.get(c)
    }

    pub fn hero(&self) -> Option<&Card> {
        self.hero.as_ref()
    }

    pub fn zone(&self) -> Zone {
        self.zone
    }

    pub fn tab(&self) -> Tab {
        self.tab
    }

    pub fn button(&self) -> usize {
        self.button
    }

    pub fn buttons(&self) -> Vec<Button> {
        self.hero.as_ref().map(|h| sheet::buttons(h, self.actions.len())).unwrap_or_default()
    }

    fn set_hero(&mut self, card: Option<Card>) {
        let same = card.as_ref().map(|c| &c.key) == self.hero.as_ref().map(|h| &h.key);
        self.hero = card.map(|mut c| {
            if let Some((rec, chips, scores)) = self.records.get(&c.key) {
                apply_record(&mut c, rec.clone(), chips.clone(), scores.clone());
            }
            c
        });
        if !same {
            self.button = 0;
            self.button_scroll = 0.0;
            self.read_record();
        }
    }

    /// The sheet follows the focus once it has rested; true when it changed
    pub fn tick(&mut self, now: u32) -> bool {
        if self.search_tick(now) {
            return true;
        }
        let focused = self.focused().cloned();
        if focused.as_ref().map(|c| &c.key) == self.hero.as_ref().map(|h| &h.key) {
            return false;
        }
        let rested = self.hero.is_none() || now.wrapping_sub(self.moved_at) >= HERO_AFTER_MS;
        if !rested || matches!(self.zone, Zone::Buttons | Zone::Keyboard) {
            return false;
        }
        self.set_hero(focused);
        true
    }

    /// How long until the sheet follows the focus, or until pictures that came are drawn
    pub fn wait_ms(&self, now: u32) -> Option<u32> {
        let pending = self.focused().map(|c| &c.key) != self.hero.as_ref().map(|h| &h.key) && !matches!(self.zone, Zone::Buttons | Zone::Keyboard);
        let rest = pending.then(|| HERO_AFTER_MS.saturating_sub(now.wrapping_sub(self.moved_at)).max(1));
        let pictures = self.pictures_waiting.then_some(16);
        rest.into_iter().chain(pictures).chain(self.search.wait_ms(now)).min()
    }

    pub fn moving(&self, now: u32) -> bool {
        self.grid.moving(now)
    }

    pub fn key(&mut self, key: Key, now: u32) -> Outcome {
        if let Some(n) = self.tonight.as_mut() {
            return n.key(key);
        }
        let has_buttons = !self.buttons().is_empty();
        let has_rows = !self.shelves().is_empty();
        let searching = self.tab == Tab::Search;
        match (self.zone, key) {
            (Zone::Keyboard, _) => match self.search.key(key, now) {
                Leave::Stay => {}
                Leave::Tabs => self.zone = Zone::Tabs,
                Leave::Results => self.zone = Zone::Rows,
                Leave::Close => return Outcome::Close,
            },
            (Zone::Buttons, Key::Back) if has_rows => self.zone = Zone::Rows,
            (_, Key::Back) => return Outcome::Close,
            (Zone::Tabs, Key::Left | Key::Right) => {
                let at = TABS.iter().position(|x| *x == self.tab).unwrap_or(0);
                let next = if key == Key::Right { (at + 1).min(TABS.len() - 1) } else { at.saturating_sub(1) };
                if TABS[next] != self.tab {
                    self.tab = TABS[next];
                    if self.tab == Tab::Discover {
                        self.discover.open(self.live);
                    }
                    self.grid.reset();
                    self.set_hero(None);
                    self.moved_at = now;
                }
            }
            (Zone::Tabs, Key::Down) if searching => self.zone = Zone::Keyboard,
            (Zone::Tabs, Key::Down) => self.zone = if has_buttons { Zone::Buttons } else { Zone::Rows },
            (Zone::Tabs, _) => {}
            (Zone::Buttons, Key::Up) => self.zone = if searching { Zone::Keyboard } else { Zone::Tabs },
            (Zone::Buttons, Key::Down) => self.zone = if has_rows { Zone::Rows } else { Zone::Buttons },
            (Zone::Buttons, Key::Left) => self.button = self.button.saturating_sub(1),
            (Zone::Buttons, Key::Right) => self.button = (self.button + 1).min(self.buttons().len().saturating_sub(1)),
            (Zone::Buttons, Key::Ok) => return self.press(),
            (Zone::Rows, Key::Ok) if !has_rows => {
                if matches!(self.library, Some(Err(Missing::NotAnswering))) && self.tab == Tab::Library {
                    self.library = None;
                    return Outcome::Retry;
                }
                if self.tab == Tab::Discover {
                    self.discover.retry(self.live);
                }
            }
            (Zone::Rows, Key::Ok) if self.focused().is_some_and(|c| c.tile.is_some()) => {
                // a tile opens its page (U4)
                if let Some(tile) = self.focused().and_then(|c| c.tile.clone()) {
                    discover::open_tile(&tile);
                }
            }
            (Zone::Rows, Key::Ok) => {
                // OK on a poster: its buttons, Play first (OK twice plays)
                let item = self.focused().cloned();
                self.set_hero(item);
                self.button = 0;
                if !self.buttons().is_empty() {
                    self.zone = Zone::Buttons;
                }
            }
            (Zone::Rows, Key::Up) => {
                if self.grid.up_down(shelves_of(self.tab, &self.library, &self.discover, &self.search), false, now) == Moved::OffTop {
                    self.button = 0;
                    self.zone = if has_buttons { Zone::Buttons } else if searching { Zone::Keyboard } else { Zone::Tabs };
                }
                self.moved_at = now;
            }
            (Zone::Rows, Key::Down) => {
                self.grid.up_down(shelves_of(self.tab, &self.library, &self.discover, &self.search), true, now);
                self.moved_at = now;
            }
            (Zone::Rows, Key::Left | Key::Right) => {
                self.grid.left_right(shelves_of(self.tab, &self.library, &self.discover, &self.search), key == Key::Right, now);
                self.moved_at = now;
            }
            (_, Key::Digit(_)) => {}
        }
        Outcome::Stay
    }

    fn press(&self) -> Outcome {
        let Some(hero) = self.hero.clone() else { return Outcome::Stay };
        let Some(b) = self.buttons().get(self.button).cloned() else { return Outcome::Stay };
        Outcome::Press(match b {
            Button::Play { .. } => Press::Play(hero),
            Button::Request => Press::Request(hero),
            Button::Status(s) => Press::Status(s),
            Button::Trailer(id) => Press::Trailer(id),
            Button::Rate => Press::Rate(hero),
            Button::Action(i) => Press::Action(i),
        })
    }

    /// the catalog's record of the hero (its cast, chips, scores, the score given), read on the plugin's worker; kept while the screen is
    /// open, so coming back to a title asks nothing
    fn read_record(&mut self) {
        if !self.live {
            return;
        }
        let Some(card) = self.hero.as_ref() else { return };
        if self.records.contains_key(&card.key) {
            return;
        }
        let (Some(r), Some(reg)) = (title_ref(card), plugins::registry()) else { return };
        let key = card.key.clone();
        reg.catalog(
            "title",
            move |cat, cx| {
                let rec = cat.title(cx, &r)?;
                let full = TitleRef { tmdb_id: r.tmdb_id.clone().or_else(|| Some(rec.tmdb_id.clone())), details: Some(rec.clone()), ..r };
                let chips = cat.chips(cx, &full, &rec).unwrap_or_default();
                let scores = cat.scores(cx, &full, &rec).unwrap_or_default();
                Ok((rec, chips, scores))
            },
            move |outcome| {
                if let Answer::Done((rec, chips, scores)) = outcome {
                    post(move |app| {
                        if let Some(f) = app.films.as_mut() {
                            f.record_came(key, rec, chips, scores);
                        }
                        app.redraw = true;
                    });
                }
            },
        );
    }

    /// Sends the search once the keys rested: to the plugin and Jellyfin, or (not live) into the fixed library. True when it went.
    fn search_tick(&mut self, now: u32) -> bool {
        let Some((seq, text)) = self.search.due(now) else { return false };
        if !self.live {
            let found = search::in_fixture(shelves_of(Tab::Library, &self.library, &self.discover, &self.search), &text);
            self.search_came(seq, found);
            return true;
        }
        search::run(text, move |found| {
            post(move |app| {
                if let Some(f) = app.films.as_mut() {
                    f.search_came(seq, found);
                }
                app.redraw = true;
            })
        });
        true
    }

    pub fn search_came(&mut self, seq: u64, found: search::Found) {
        if self.search.came(seq, found) && self.tab == Tab::Search {
            self.grid.reset();
            self.grid.settle(self.search.shelves());
        }
    }

    pub fn typed(&self) -> &str {
        &self.search.keyboard.typed
    }

    /// Text from LG's keyboard (SDL text input, behind search::SDL_TEXT_INPUT)
    pub fn typed_text(&mut self, text: &str, now: u32) {
        if self.tab == Tab::Search && self.zone == Zone::Keyboard {
            self.search.typed_text(text, now);
        }
    }

    /// The host shot's typing: the field holds `text` and its search is sent
    pub fn type_for_shot(&mut self, text: &str, now: u32) {
        self.search.keyboard.typed = text.into();
        self.search.edited(now);
        self.search_tick(now + search::SEARCH_AFTER_MS);
    }

    pub fn record_came(&mut self, key: String, rec: Title, chips: Vec<Chip>, scores: Vec<Score>) {
        if let Some(h) = self.hero.as_mut().filter(|h| h.key == key) {
            apply_record(h, rec.clone(), chips.clone(), scores.clone());
            self.actions_for.0.clear();
        }
        self.records.insert(key, (rec, chips, scores));
    }

    /// a plugin's button asked to read the title again
    pub fn forget_record(&mut self) {
        if let Some(h) = self.hero.as_ref() {
            self.records.remove(&h.key);
        }
        self.read_record();
    }

    /// the plugins' buttons on the hero, asked again when the hero, its record or a plugin's data changes (draw thread: they do not wait)
    fn refresh_actions(&mut self) {
        let key = self.hero.as_ref().map(|h| format!("{}:{}", h.key, h.record.is_some())).unwrap_or_default();
        let at = plugins::changes();
        if self.actions_for == (key.clone(), at) {
            return;
        }
        self.actions_for = (key, at);
        self.actions = match (self.live, plugins::registry(), self.hero.as_ref().and_then(title_ref)) {
            (true, Some(reg), Some(r)) => reg.title_actions(&r),
            _ => Vec::new(),
        };
        self.button = self.button.min(self.buttons().len().saturating_sub(1));
    }

    pub fn action(&self, i: usize) -> Option<(&'static str, TitleAction)> {
        self.actions.get(i).cloned()
    }

    fn shade(&mut self, gfx: &Gfx) -> Tex {
        if self.shade.tex == 0 {
            self.shade = gfx.upload_rgba(&shade_picture(), SHADE_W as i32, SHADE_H as i32);
        }
        self.shade
    }

    /// Lumen went to the background, the player opened, or the screen closed: every picture leaves the GPU
    pub fn let_go(&mut self, gfx: &mut Gfx) {
        self.images.let_go_all(gfx);
        gfx.free(&mut self.shade);
        self.search.want_text_input(false);
    }

    fn empty_text(&self) -> (String, bool) {
        match (self.tab, &self.library) {
            (Tab::Library, None) => (t("Loading…").into(), false),
            (Tab::Library, Some(Err(Missing::SignIn))) => (t("Sign in to Jellyfin in Settings > Films & series").into(), false),
            (Tab::Library, Some(Err(Missing::NotAnswering))) => (t("{name} is not answering").replace("{name}", "Jellyfin"), true),
            (Tab::Library, Some(Ok(_))) => (t("Nothing found").into(), false),
            (Tab::Discover, _) => self.discover.empty_text(),
            (Tab::Search, _) => (self.search.empty_text(), false),
        }
    }

    pub fn draw(&mut self, d: &mut Draw, now: u32, clock: Now) {
        self.refresh_actions();
        d.gfx.into_screen();
        unsafe {
            glClearColor(BG[0], BG[1], BG[2], 1.0);
            glClear(GL_COLOR_BUFFER_BIT);
            glEnable(GL_BLEND);
            glBlendFuncSeparate(GL_ONE, GL_ONE_MINUS_SRC_ALPHA, GL_ZERO, GL_ONE);
        }
        if self.tonight.is_some() {
            let shade = self.shade(&d.gfx);
            if let Some(n) = self.tonight.as_mut() {
                n.draw(d, &mut self.layout, &mut self.images, shade, clock);
            }
            self.pictures_waiting = self.images.frame_done(&mut d.gfx);
            return;
        }
        if let Some(url) = self.hero.as_ref().and_then(|h| h.backdrop.clone()) {
            if let Some(pic) = self.images.get(&url, PictureKind::Backdrop, DESIGN_W, DESIGN_H, 1.0) {
                d.picture(pic, 0.0, 0.0, DESIGN_W, DESIGN_H, 1.0);
            }
        }
        let shade = self.shade(&d.gfx);
        d.picture(shade, 0.0, 0.0, DESIGN_W, DESIGN_H, 1.0);

        self.draw_tabs(d);
        let typing = self.tab == Tab::Search && self.zone == Zone::Keyboard;
        self.search.want_text_input(typing);
        if self.tab == Tab::Search {
            search::draw(d, &mut self.layout, &self.search, typing);
        }
        if let Some(hero) = self.hero.clone().filter(|_| !typing) {
            let lines = sheet::lines(&hero, clock, crate::i18n::french());
            let buttons = self.buttons();
            let words: Vec<String> = buttons.iter().map(|b| sheet::button_text(b, &hero, &|i| self.actions.get(i).map(|(_, a)| t(&a.label).to_string()).unwrap_or_default())).collect();
            if self.zone == Zone::Buttons {
                let widths = sheet::button_widths(d, &mut self.layout, &words);
                self.button_scroll = sheet::button_scroll(&widths, self.button, self.button_scroll);
            }
            let primary = matches!(buttons.first(), Some(Button::Play { .. } | Button::Request));
            let s = sheet::Sheet { card: &hero, lines: &lines, buttons: &words, primary, focused: (self.zone == Zone::Buttons).then_some(self.button) };
            sheet::draw(d, &mut self.layout, &mut self.images, &s, self.button_scroll);
        }
        self.draw_rows(d, now);
        self.pictures_waiting = self.images.frame_done(&mut d.gfx);
    }

    fn draw_tabs(&mut self, d: &mut Draw) {
        let widths: Vec<f32> = TABS.iter().map(|x| self.layout.width(&d.fonts, x.name(), &TAB_ON) + 2.0 * TAB_PAD).collect();
        let total: f32 = widths.iter().sum::<f32>() + 12.0;
        let mut x = (DESIGN_W - total) / 2.0;
        d.fill(x, TABS_TOP, total, TAB_H + 12.0, (TAB_H + 12.0) / 2.0, [1.0, 1.0, 1.0, 0.1]);
        x += 6.0;
        for (tab, w) in TABS.iter().zip(widths) {
            let on = *tab == self.tab;
            let focused = on && self.zone == Zone::Tabs;
            let (scale, style) = if focused { (1.08, &TAB_FOCUSED) } else if on { (1.0, &TAB_ON) } else { (1.0, &TAB) };
            let (bw, bh) = (w * scale, TAB_H * scale);
            let (bx, by) = (x - (bw - w) / 2.0, TABS_TOP + 6.0 - (bh - TAB_H) / 2.0);
            if focused {
                d.fill(bx, by, bw, bh, bh / 2.0, [1.0, 1.0, 1.0, 1.0]);
            } else if on {
                d.fill(bx, by, bw, bh, bh / 2.0, [1.0, 1.0, 1.0, 0.22]);
            }
            if let Some(text) = d.text(tab.name(), style) {
                text.draw(d, x + (w - text.advance) / 2.0, TABS_TOP + 6.0 + 37.0, if on { 1.0 } else { 0.75 });
            }
            x += w;
        }
    }

    fn draw_rows(&mut self, d: &mut Draw, now: u32) {
        // the rows are lent out of the screen for the frame, so the pictures and the layout can be used beside them
        let library = self.library.take();
        let found = std::mem::take(&mut self.discover);
        let searched = std::mem::take(&mut self.search);
        let shelves = shelves_of(self.tab, &library, &found, &searched);
        if shelves.is_empty() {
            self.library = library;
            self.discover = found;
            self.search = searched;
            let (text, retry) = self.empty_text();
            let line = self.layout.fit(&d.fonts, &text, &EMPTY, DESIGN_W - 2.0 * EDGE);
            if let Some(words) = d.text(&line, &EMPTY) {
                words.draw(d, (DESIGN_W - words.advance) / 2.0, 670.0, 1.0);
            }
            if retry {
                if let Some(words) = d.text(t("OK to try again"), &RETRY) {
                    words.draw(d, (DESIGN_W - words.advance) / 2.0, 716.0, 1.0);
                }
            }
            return;
        }
        let focus = self.grid.focus(shelves).filter(|_| self.zone == Zone::Rows);
        let offset = self.grid.row_offset(now);
        d.clip(Some((0.0, ROWS_TOP, DESIGN_W, DESIGN_H - ROWS_TOP)));
        for r in self.grid.rows_drawn(shelves.len(), now) {
            let sh = &shelves[r];
            let top = ROWS_TOP + (r as f32 - offset) * ROW_STEP;
            let label = self.layout.fit(&d.fonts, t(&sh.label), &LABEL, DESIGN_W - 2.0 * EDGE);
            if let Some(words) = d.text(&label, &LABEL) {
                words.draw(d, EDGE, top + LABEL_PX, 0.9);
            }
            let cols = self.grid.col_offset(shelves, r, now);
            let shown = rows::window(sh.cards.len(), cols);
            // the focused poster last, so it grows over its neighbours
            let focused_col = focus.filter(|(fr, _)| *fr == r).map(|(_, c)| c);
            for k in shown.filter(|k| Some(*k) != focused_col).chain(focused_col) {
                let x = EDGE + (k as f32 - cols) * rows::POSTER_STEP;
                let grown = if Some(k) == focused_col { 1.0 } else { 0.0 };
                let draw = if sh.cards[k].tile.is_some() { discover::draw_tile } else { poster::draw };
                draw(d, &mut self.layout, &mut self.images, &sh.cards[k], x, top + POSTERS_DOWN, grown);
            }
        }
        d.clip(None);
        self.library = library;
        self.discover = found;
        self.search = searched;
    }
}

fn shelves_of<'a>(
    tab: Tab,
    library: &'a Option<Result<Vec<Shelf>, Missing>>,
    discover: &'a Discover,
    search: &'a Search,
) -> &'a [Shelf] {
    match (tab, library) {
        (Tab::Library, Some(Ok(list))) => list,
        (Tab::Discover, _) => discover.shelves(),
        (Tab::Search, _) => search.shelves(),
        _ => &[],
    }
}

fn apply_record(card: &mut Card, rec: Title, chips: Vec<Chip>, scores: Vec<Score>) {
    if card.logo.is_none() {
        card.logo = rec.logo_url.clone();
    }
    if card.backdrop.is_none() {
        card.backdrop = rec.backdrop_url.clone();
    }
    card.record = Some(rec);
    if !chips.is_empty() {
        card.chips = chips;
    }
    if !scores.is_empty() {
        card.scores = scores;
    }
}

/// Reads the library and hands it to the open screen
fn load() {
    library::load(|read| {
        post(move |app| {
            if let Some(f) = app.films.as_mut() {
                f.library_came(read);
            }
            app.redraw = true;
        })
    });
}

/// TODO(P1, I1): the native player (another branch) opens here, through the plugin's `PlaySource`, else Jellyfin's. Until it is
/// merged, the web Lumen plays the title, as the home screen's Resume row does.
pub fn open_player(card: &Card) {
    let Some(params) = play_params(card) else {
        return crate::toast(t("This title is not in the library").to_string(), true);
    };
    note!("films: play {} in the web Lumen", params["play"]["id"]);
    crate::bus::call(crate::LAUNCH, json!({"id": WEB_LUMEN, "params": params}), 6000, |reply| {
        if let Err(why) = reply {
            note!("films: play: {why}");
            crate::toast(t("Lumen did not open").to_string(), true);
        }
    });
}

fn open_trailer(id: &str) {
    crate::bus::call(crate::LAUNCH, json!({"id": YOUTUBE, "params": {"contentTarget": format!("v={id}")}}), 6000, |reply| {
        if let Err(why) = reply {
            note!("films: trailer: {why}");
            crate::toast(t("Couldn't open YouTube").to_string(), true);
        }
    });
}

/// What a plugin's button asked for: a toast, or reading the title again; pages, forms and lists come with lots U4 and U5.
fn follow(app: &mut App, label: &str, r: ActionResult) {
    if let Some(e) = &r.error {
        crate::toast(t(e).to_string(), true);
    } else if let Some(text) = &r.toast {
        crate::toast(t(text).to_string(), false);
    }
    if r.page.is_some() || r.form.is_some() || r.choice.is_some() {
        crate::toast(ts("%s is not built yet", label), false);
    }
    if r.reload {
        if let Some(f) = app.films.as_mut() {
            f.forget_record();
        }
    }
}

fn clock_now(app: &App) -> Now {
    let at = crate::clock::local(if app.home.unix_now > 0 { app.home.unix_now } else { crate::clock::unix_now() });
    Now { hour: at.hour, minute: at.minute, twenty_four: app.home.twenty_four_hour }
}

impl App {
    /// the dev view {"view":"films-native"}: native Films over the real library (a TV-less run with LUMEN_FIXTURES: the fixture's)
    pub fn open_films(&mut self) {
        if self.films.is_none() {
            self.films = Some(match std::env::var("LUMEN_FIXTURES") {
                Ok(dir) if cfg!(not(feature = "webos")) => FilmsScreen::fixed(library::fixture(&format!("{dir}/films"))),
                _ => FilmsScreen::live(),
            });
            note!("films: open");
        }
        self.redraw = true;
    }

    pub fn close_films(&mut self) {
        if let Some(mut f) = self.films.take() {
            f.let_go(&mut self.draw.gfx);
            note!("films: closed, its pictures let go");
        }
        self.redraw = true;
    }

    pub fn films_key(&mut self, key: Key) {
        let now = ticks();
        let Some(f) = self.films.as_mut() else { return };
        self.redraw = true;
        match f.key(key, now) {
            Outcome::Stay => {}
            Outcome::Close => self.close_films(),
            Outcome::Retry => load(),
            Outcome::Press(p) => self.films_press(p),
        }
    }

    fn films_press(&mut self, p: Press) {
        match p {
            Press::Play(card) => {
                if let Some(f) = self.films.as_mut() {
                    f.let_go(&mut self.draw.gfx);
                }
                open_player(&card);
            }
            Press::Trailer(id) => open_trailer(&id),
            Press::Status(text) => crate::toast(text, false),
            // the request and rating panels are lot U5
            Press::Request(_) => crate::toast(ts("%s is not built yet", t("Request")), false),
            Press::Rate(_) => crate::toast(ts("%s is not built yet", t("Rate")), false),
            Press::Action(i) => {
                let (Some((plugin, action)), Some(reg)) = (self.films.as_ref().and_then(|f| f.action(i)), plugins::registry()) else { return };
                let label = t(&action.label).to_string();
                reg.run(plugin, &action.id, action.run.clone(), move |outcome| {
                    post(move |app| {
                        match outcome {
                            Answer::Done(r) => follow(app, &label, r),
                            Answer::Refused(why) => crate::toast(t(&why.message).to_string(), true),
                            Answer::Failed(_) => crate::toast(t("The plugin did not answer").to_string(), true),
                        }
                        app.redraw = true;
                    })
                });
            }
        }
    }

    pub fn films_text(&mut self, text: &str) {
        if let Some(f) = self.films.as_mut() {
            f.typed_text(text, ticks());
            self.redraw = true;
        }
    }

    pub fn draw_films(&mut self, now: u32) {
        let clock = clock_now(self);
        self.draw.pictures.next_frame();
        if let Some(f) = self.films.as_mut() {
            f.tick(now);
            f.draw(&mut self.draw, now, clock);
        }
        self.home.toast_over(&mut self.draw, now);
    }

    pub fn films_moving(&self, now: u32) -> Option<bool> {
        Some(self.films.as_ref()?.moving(now) || self.home.toast_showing(now))
    }

    /// the sheet follows the focus once it rests: wake for it
    pub fn films_wait_ms(&mut self, now: u32) -> Option<u32> {
        let f = self.films.as_mut()?;
        if f.tick(now) {
            self.redraw = true;
        }
        f.wait_ms(now)
    }
}

// ---------- the host shot ----------

/// `host-shot.sh out.png films [keys…]`: the screen over fixtures/films/library.json, keys pressed 400 ms apart, then the sheet rested
/// and every picture settled. The log gives the GPU memory the screen holds.
pub fn shot(d: &mut Draw, out: Option<&str>, args: &[String]) -> i32 {
    let Some(out) = out else { return 2 };
    let dir = std::env::var("LUMEN_FIXTURES").unwrap_or_else(|_| "fixtures".into());
    let mut f = FilmsScreen::fixed(library::fixture(&format!("{dir}/films")));
    // `films discover …`: the Discover tab over fixtures/films/discover.json; `films tonight …`: « Ce soir ? » over the fixture's titles
    match args.first().map(String::as_str) {
        Some("discover") => {
            f.discover = discover::fixture(&format!("{dir}/films"));
            f.tab = Tab::Discover;
            f.grid.settle(f.discover.shelves());
        }
        Some("tonight") => f.tonight = Some(super::tonight::Tonight::fixed(super::tonight::fixture_pool(&format!("{dir}/films")), 7)),
        _ => {}
    }
    let clock = Now { hour: 21, minute: 17, twenty_four: true };
    let mut now = 1000;
    f.tick(now);
    for arg in args {
        now += 400;
        if let Some(text) = arg.strip_prefix("type=") {
            f.type_for_shot(&text.replace('_', " "), now);
            now += search::SEARCH_AFTER_MS;
            continue;
        }
        let Some(key) = crate::key_named(arg) else { continue };
        if f.key(key, now) == Outcome::Close {
            println!("closed");
            return 0;
        }
        f.tick(now);
    }
    now += 1000;
    f.tick(now);
    let began = std::time::Instant::now();
    loop {
        f.draw(d, now, clock);
        d.pictures.next_frame();
        if !f.pictures_waiting || began.elapsed().as_secs() > 10 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    for _ in 0..8 {
        f.draw(d, now, clock);
    }
    unsafe { glFinish() };
    let (posters, backdrops) = f.images.bytes();
    note!("films: {} pictures, posters {} kB, backdrops {} kB", f.images.count(), posters / 1024, backdrops / 1024);
    let shot = d.gfx.read_screen();
    let saved = !shot.is_null() && unsafe { IMG_SavePNG(shot, std::ffi::CString::new(out).unwrap_or_default().as_ptr()) } == 0;
    println!("{} {}", if saved { "saved" } else { "could not save" }, out);
    f.let_go(&mut d.gfx);
    note!("films: let go, {} pictures left", f.images.count());
    if saved {
        0
    } else {
        1
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_plugin_api::MediaItem;

    const ID: &str = "0123456789abcdef0123456789abcdef";

    fn card(id: &str) -> Card {
        let it = MediaItem { id: id.into(), title: id.into(), trailer_youtube_id: Some("yt".into()), ..MediaItem::default() };
        Card::of_item(&it, None)
    }

    fn shelf(id: &str, n: usize) -> Shelf {
        Shelf { id: id.into(), label: id.into(), cards: (0..n).map(|k| card(&format!("{id}{k}"))).collect() }
    }

    fn screen() -> FilmsScreen {
        let mut f = FilmsScreen::fixed(vec![shelf("a", 6), shelf("b", 4)]);
        f.tick(0);
        f
    }

    #[test]
    fn the_sheet_follows_the_focus_once_it_rests() {
        let mut f = screen();
        assert_eq!(f.hero().unwrap().key, "jf:a0");
        f.key(Key::Right, 1000);
        f.key(Key::Right, 1100);
        assert!(!f.tick(1200));
        assert_eq!(f.hero().unwrap().key, "jf:a0");
        assert_eq!(f.wait_ms(1200), Some(150));
        assert!(f.tick(1100 + HERO_AFTER_MS));
        assert_eq!(f.hero().unwrap().key, "jf:a2");
        assert_eq!(f.wait_ms(2000), None);
    }

    #[test]
    fn ok_on_a_poster_reaches_its_buttons_and_ok_again_plays() {
        let mut f = screen();
        f.key(Key::Down, 10);
        // at once, without waiting for the rest
        assert_eq!(f.key(Key::Ok, 20), Outcome::Stay);
        assert_eq!((f.zone(), f.hero().unwrap().key.as_str()), (Zone::Buttons, "jf:b0"));
        assert!(matches!(f.key(Key::Ok, 30), Outcome::Press(Press::Play(c)) if c.key == "jf:b0"));
        f.key(Key::Right, 40);
        assert_eq!(f.key(Key::Ok, 50), Outcome::Press(Press::Trailer("yt".into())));
        f.key(Key::Right, 60);
        f.key(Key::Right, 70);
        assert_eq!(f.button(), 2);
        assert!(matches!(f.key(Key::Ok, 80), Outcome::Press(Press::Rate(_))));
        // Back returns to the row, Back again closes
        assert_eq!(f.key(Key::Back, 90), Outcome::Stay);
        assert_eq!(f.zone(), Zone::Rows);
        assert_eq!(f.key(Key::Back, 100), Outcome::Close);
    }

    #[test]
    fn up_from_the_first_row_reaches_the_buttons_then_the_tabs_which_switch() {
        let mut f = screen();
        f.key(Key::Up, 10);
        assert_eq!(f.zone(), Zone::Buttons);
        f.key(Key::Up, 20);
        assert_eq!(f.zone(), Zone::Tabs);
        f.key(Key::Right, 30);
        assert_eq!(f.tab(), Tab::Discover);
        assert!(f.shelves().is_empty() && f.hero().is_none());
        // nothing under Discover yet: Down stays on the empty rows, Up comes back
        f.key(Key::Down, 40);
        assert_eq!(f.zone(), Zone::Rows);
        f.key(Key::Up, 50);
        assert_eq!(f.zone(), Zone::Tabs);
        f.key(Key::Left, 60);
        f.key(Key::Left, 70);
        assert_eq!(f.tab(), Tab::Library);
        f.key(Key::Down, 80);
        assert_eq!(f.zone(), Zone::Rows);
        assert_eq!(f.focused().unwrap().key, "jf:a0");
    }

    #[test]
    fn a_library_that_did_not_answer_is_read_again_on_ok() {
        let mut f = FilmsScreen::new(Some(Err(Missing::NotAnswering)), false);
        assert!(f.empty_text().1);
        assert_eq!(f.key(Key::Ok, 0), Outcome::Retry);
        assert_eq!(f.empty_text(), ("Loading…".to_string(), false));
        f.library_came(Ok(vec![shelf("a", 2)]));
        f.tick(10);
        assert_eq!(f.hero().unwrap().key, "jf:a0");
        let signed_out = FilmsScreen::new(Some(Err(Missing::SignIn)), false);
        assert_eq!(signed_out.empty_text().0, "Sign in to Jellyfin in Settings > Films & series");
    }

    #[test]
    fn play_launches_the_web_lumen_with_the_jellyfin_id_and_where_it_was_left() {
        let mut c = card(ID);
        c.item.as_mut().unwrap().resume_ticks = Some(18_000_000_000);
        assert_eq!(play_params(&c), Some(json!({"play": {"id": ID, "ticks": 18_000_000_000u64}, "from": APP_ID})));
        assert_eq!(play_params(&card("not-a-jellyfin-id")), None);
        let t = Title { tmdb_id: "1".into(), jellyfin_id: Some(ID.into()), availability: Availability::Available, ..Title::default() };
        assert_eq!(play_params(&Card::of_title(&t)).unwrap()["play"]["ticks"], json!(0));
    }

    #[test]
    fn a_plugin_is_told_an_episode_as_its_series() {
        let ep = MediaItem { id: "e".into(), kind: ItemKind::Episode, series_id: Some("s".into()), title: "S".into(), ..MediaItem::default() };
        let r = title_ref(&Card::of_item(&ep, None)).unwrap();
        assert_eq!((r.kind, r.jellyfin_id.as_deref(), r.file_id.as_deref(), r.here), (Kind::Tv, Some("s"), Some("e"), true));
        let t = Title { tmdb_id: "9".into(), kind: Kind::Tv, ..Title::default() };
        let r = title_ref(&Card::of_title(&t)).unwrap();
        assert_eq!((r.tmdb_id.as_deref(), r.here, r.file_id), (Some("9"), false, None));
    }

    #[test]
    fn the_shade_is_dark_on_the_left_and_at_the_foot_and_clear_top_right() {
        let p = shade_picture();
        let alpha = |x: usize, y: usize| p[(y * SHADE_W + x) * 4 + 3];
        assert!(alpha(0, 0) > 220);
        assert!(alpha(SHADE_W - 1, SHADE_H - 1) > 230);
        assert!(alpha(SHADE_W - 1, 0) < 40);
    }
}
