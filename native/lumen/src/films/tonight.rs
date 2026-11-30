// « Ce soir ? » (docs/plans/native-films.md, U7): the remote's Disney+ key on the web Lumen draws three titles to watch now. Here it is a
// view of its own over the Films screen: three cards, each with its length and « ends at 23 h 09 » on the TV's clock (what is left of a
// title begun), a mood to choose (short, light, intense) and another draw.
//
// Keys: Left/Right along the cards, OK plays the focused one; Up reaches the moods and Another draw, where OK chooses (OK on the chosen
// mood drops it); Down comes back to the cards; Back closes the view.
//
// Where the titles come from: the first plugin's `LibrarySource::tonight` (drawn afresh at each call, so Another draw asks it again and
// what it gave before stays in the pool), else Jellyfin's « Not watched yet » and Resume. A chosen mood is the plugin's to fit (plugin API
// v2: `tonight` takes it, and the pool starts again with its draw); with titles from Jellyfin it is chosen here, from the titles' genres
// and lengths, among what the pool holds.
//
// Until lot I1 wires the remote's key, the view opens only from the dev view {"view":"tonight"} and the host shot `films tonight`.
use super::images::{Images, Kind as PictureKind};
use super::library::{self, Card};
use super::screen::{FilmsScreen, Outcome, Press};
use super::sheet::{end_clock, left_line, runtime, Now};
use crate::draw::{Draw, Style};
use crate::gfx::{Tex, DESIGN_H, DESIGN_W};
use crate::home::Key;
use crate::i18n::{t, t_as};
use crate::layout::Layout;
use crate::{note, post, App};
use lumen_plugin_api::{ItemKind, MediaItem, PluginError};

pub const PICKS: usize = 3;
/// a title this long or shorter is « short » (what is left of it, when begun)
pub const SHORT_MINUTES: u32 = 100;

const LEFT: f32 = 120.0;
const CARD_W: f32 = 520.0;
const CARD_H: f32 = 292.0;
const CARD_GAP: f32 = 40.0;
const CARDS_TOP: f32 = 420.0;
const PILLS_TOP: f32 = 220.0;
const PILL_H: f32 = 58.0;
const PILL_PAD: f32 = 30.0;
const PILL_GAP: f32 = 16.0;
const FOCUS_SCALE: f32 = 1.05;

const INK: [f32; 3] = [1.0, 1.0, 1.0];
const DARK: [f32; 3] = [0.067, 0.067, 0.067];
const HEADING: Style = Style { px: 64, weight: "700", spacing_em: -0.02, feature: "", ink: INK, shadows: &[] };
const PILL: Style = Style { px: 26, weight: "600", spacing_em: 0.0, feature: "", ink: INK, shadows: &[] };
const PILL_FOCUSED: Style = Style { ink: DARK, ..PILL };
const NAME: Style = Style { px: 30, weight: "700", spacing_em: 0.0, feature: "", ink: INK, shadows: &[] };
const META: Style = Style { px: 24, weight: "500", spacing_em: 0.0, feature: "", ink: [0.82, 0.82, 0.85], shadows: &[] };
const ENDS: Style = Style { px: 24, weight: "600", spacing_em: 0.0, feature: "", ink: [1.0, 0.824, 0.478], shadows: &[] };
const EMPTY: Style = Style { px: 28, weight: "500", spacing_em: 0.0, feature: "", ink: [0.85, 0.85, 0.87], shadows: &[] };
const CARD_BG: [f32; 4] = [0.18, 0.2, 0.29, 1.0];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mood {
    Short,
    Light,
    Intense,
}

pub const MOODS: [Mood; 3] = [Mood::Short, Mood::Light, Mood::Intense];

impl Mood {
    /// the plugin API's word for it
    pub fn api(self) -> lumen_plugin_api::Mood {
        match self {
            Mood::Short => lumen_plugin_api::Mood::Short,
            Mood::Light => lumen_plugin_api::Mood::Light,
            Mood::Intense => lumen_plugin_api::Mood::Intense,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Mood::Short => t_as("Short (mood)", "Short"),
            Mood::Light => t_as("Light (mood)", "Light"),
            Mood::Intense => t("Intense"),
        }
    }
}

/// the genres' roots, in English and French (Jellyfin names them in the server's language)
const LIGHT: [&str; 8] = ["com", "anim", "famil", "roman", "music", "musique", "aventure", "adventure"];
const INTENSE: [&str; 11] = ["thrill", "horr", "crim", "guerre", "war", "action", "dram", "myst", "suspense", "policier", "judiciaire"];

/// How long it takes to watch from where it was left: what is left of a title begun, else its length
pub fn minutes_of(it: &MediaItem) -> Option<u32> {
    let card = Card { item: Some(it.clone()), ..Card::default() };
    super::sheet::minutes_left(&card).or(it.minutes.filter(|m| *m > 0))
}

pub fn fits(it: &MediaItem, mood: Mood) -> bool {
    let genre = |roots: &[&str]| it.genres.iter().any(|g| {
        let g = g.to_lowercase();
        roots.iter().any(|r| g.starts_with(r) || g.contains(&format!(" {r}")))
    });
    match mood {
        Mood::Short => minutes_of(it).is_some_and(|m| m <= SHORT_MINUTES),
        Mood::Light => genre(&LIGHT) && !genre(&["horr", "thrill", "guerre", "war"]),
        Mood::Intense => genre(&INTENSE),
    }
}

/// A small random draw (xorshift): Lumen has no random crate, and a draw needs no more
pub struct Dice(u64);

impl Dice {
    pub fn new(seed: u64) -> Dice {
        Dice(seed.max(1))
    }

    pub fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n.max(1) as u64) as usize
    }
}

/// Three titles of the pool that fit the mood, none of `shown` when there are enough others; fewer when the pool has fewer that fit.
/// Each title once (an episode and its series count once).
pub fn pick(pool: &[Card], mood: Option<Mood>, shown: &[String], dice: &mut Dice) -> Vec<Card> {
    let id = |c: &Card| c.item.as_ref().map(|i| if i.kind == ItemKind::Episode { i.series_id.clone().unwrap_or(i.id.clone()) } else { i.id.clone() }).unwrap_or_default();
    let fit: Vec<&Card> = pool.iter().filter(|c| c.item.as_ref().is_some_and(|i| mood.is_none_or(|m| fits(i, m)))).collect();
    let (mut fresh, mut again): (Vec<&Card>, Vec<&Card>) = fit.into_iter().partition(|c| !shown.contains(&c.key));
    let mut out: Vec<Card> = Vec::new();
    for list in [&mut fresh, &mut again] {
        while out.len() < PICKS && !list.is_empty() {
            let c = list.remove(dice.below(list.len()));
            if !out.iter().any(|o| id(o) == id(c)) {
                out.push(c.clone());
            }
        }
    }
    out
}

/// What the view shows
#[derive(Clone, Debug, PartialEq)]
pub enum State {
    Loading,
    Failed,
    Ready,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zone {
    Moods,
    Cards,
}

pub struct Tonight {
    state: State,
    pool: Vec<Card>,
    picks: Vec<Card>,
    mood: Option<Mood>,
    zone: Zone,
    /// in Moods: 0..3 a mood, 3 Another draw
    pill: usize,
    card: usize,
    /// the plugin draws afresh: Another draw asks it again
    from_plugin: bool,
    asked: u32,
    dice: Dice,
    live: bool,
}

impl Tonight {
    fn new(live: bool, seed: u64) -> Tonight {
        Tonight { state: State::Loading, pool: Vec::new(), picks: Vec::new(), mood: None, zone: Zone::Cards, pill: 0, card: 0, from_plugin: false, asked: 0, dice: Dice::new(seed), live }
    }

    /// over a fixed pool (host shots, tests)
    pub fn fixed(pool: Vec<Card>, seed: u64) -> Tonight {
        let mut n = Tonight::new(false, seed);
        n.came(0, Ok((pool, false)));
        n
    }

    #[allow(dead_code)] // tests
    pub fn picks(&self) -> &[Card] {
        &self.picks
    }

    #[allow(dead_code)] // tests
    pub fn mood(&self) -> Option<Mood> {
        self.mood
    }

    #[allow(dead_code)] // tests
    pub fn zone(&self) -> Zone {
        self.zone
    }

    #[allow(dead_code)] // tests
    pub fn state(&self) -> &State {
        &self.state
    }

    /// the card the backdrop follows
    pub fn focused(&self) -> Option<&Card> {
        self.picks.get(self.card)
    }

    /// titles came from load `asked`: added to the pool (a title already there is kept once), then three drawn
    pub fn came(&mut self, asked: u32, read: Result<(Vec<Card>, bool), ()>) {
        if asked != self.asked {
            return;
        }
        match read {
            Ok((cards, from_plugin)) => {
                self.from_plugin = from_plugin;
                for c in cards {
                    if !self.pool.iter().any(|p| p.key == c.key) {
                        self.pool.push(c);
                    }
                }
                self.state = State::Ready;
                self.draw_again();
            }
            Err(()) if self.pool.is_empty() => self.state = State::Failed,
            Err(()) => self.draw_again(),
        }
    }

    /// the plugin draws for the mood itself (its pool is only what fits)
    fn mood_by_plugin(&self) -> bool {
        self.live && self.from_plugin
    }

    fn draw_again(&mut self) {
        let shown: Vec<String> = self.picks.iter().map(|c| c.key.clone()).collect();
        let mood = if self.mood_by_plugin() { None } else { self.mood };
        self.picks = pick(&self.pool, mood, &shown, &mut self.dice);
        self.card = self.card.min(self.picks.len().saturating_sub(1));
    }

    fn reroll(&mut self) {
        if self.mood_by_plugin() {
            self.asked = self.asked.wrapping_add(1);
            load(self.asked, self.mood);
        } else {
            self.draw_again();
        }
    }

    pub fn key(&mut self, key: Key) -> Outcome {
        match (self.zone, key) {
            (_, Key::Back) => return Outcome::Close,
            (Zone::Cards, Key::Left) => self.card = self.card.saturating_sub(1),
            (Zone::Cards, Key::Right) => self.card = (self.card + 1).min(self.picks.len().saturating_sub(1)),
            (Zone::Cards, Key::Up) => self.zone = Zone::Moods,
            (Zone::Cards, Key::Ok) => {
                if let Some(c) = self.focused() {
                    return Outcome::Press(Press::Play(c.clone()));
                }
                if self.state == State::Failed && self.live {
                    self.state = State::Loading;
                    self.asked = self.asked.wrapping_add(1);
                    load(self.asked, self.mood);
                }
            }
            (Zone::Moods, Key::Left) => self.pill = self.pill.saturating_sub(1),
            (Zone::Moods, Key::Right) => self.pill = (self.pill + 1).min(MOODS.len()),
            (Zone::Moods, Key::Down) if !self.picks.is_empty() => self.zone = Zone::Cards,
            (Zone::Moods, Key::Ok) => match MOODS.get(self.pill) {
                Some(m) => {
                    self.mood = if self.mood == Some(*m) { None } else { Some(*m) };
                    self.picks.clear();
                    self.card = 0;
                    if self.mood_by_plugin() {
                        // the plugin draws for the mood: its earlier titles may not fit it
                        self.pool.clear();
                        self.state = State::Loading;
                        self.asked = self.asked.wrapping_add(1);
                        load(self.asked, self.mood);
                    } else {
                        self.draw_again();
                    }
                }
                None => self.reroll(),
            },
            _ => {}
        }
        Outcome::Stay
    }

    fn empty_text(&self) -> &'static str {
        match self.state {
            State::Loading => t("Loading…"),
            State::Failed => t("Couldn't draw tonight's titles"),
            State::Ready => t("Nothing to watch tonight"),
        }
    }

    /// Draws the view (the screen has drawn the shade); `shade` is laid over the focused card's backdrop
    pub fn draw(&mut self, d: &mut Draw, layout: &mut Layout, images: &mut Images<Tex>, shade: Tex, now: Now) {
        if let Some(url) = self.focused().and_then(|c| c.backdrop.clone()) {
            if let Some(pic) = images.get(&url, PictureKind::Backdrop, DESIGN_W, DESIGN_H, 1.0) {
                d.picture(pic, 0.0, 0.0, DESIGN_W, DESIGN_H, 1.0);
            }
        }
        d.picture(shade, 0.0, 0.0, DESIGN_W, DESIGN_H, 1.0);
        if let Some(text) = d.text(t("Tonight?"), &HEADING) {
            text.draw(d, LEFT, 160.0, 1.0);
        }
        self.draw_pills(d, layout);
        if self.picks.is_empty() {
            let line = layout.fit(&d.fonts, self.empty_text(), &EMPTY, DESIGN_W - 2.0 * LEFT);
            if let Some(words) = d.text(&line, &EMPTY) {
                words.draw(d, (DESIGN_W - words.advance) / 2.0, CARDS_TOP + CARD_H / 2.0, 1.0);
            }
            return;
        }
        let n = self.picks.len() as f32;
        let mut x = (DESIGN_W - (n * CARD_W + (n - 1.0) * CARD_GAP)) / 2.0;
        let french = crate::i18n::french();
        for (k, card) in self.picks.clone().iter().enumerate() {
            let focused = self.zone == Zone::Cards && k == self.card;
            draw_card(d, layout, images, card, x, focused, now, french);
            x += CARD_W + CARD_GAP;
        }
    }

    fn draw_pills(&mut self, d: &mut Draw, layout: &mut Layout) {
        let mut x = LEFT;
        let words: Vec<String> = MOODS.iter().map(|m| m.name().to_string()).chain([format!("↻ {}", t("Another draw"))]).collect();
        for (k, w) in words.iter().enumerate() {
            let width = layout.width(&d.fonts, w, &PILL) + 2.0 * PILL_PAD;
            let focused = self.zone == Zone::Moods && self.pill == k;
            let chosen = MOODS.get(k).is_some_and(|m| self.mood == Some(*m));
            let ink = if focused { [1.0, 1.0, 1.0, 1.0] } else if chosen { [1.0, 1.0, 1.0, 0.32] } else { [1.0, 1.0, 1.0, 0.12] };
            d.fill(x, PILLS_TOP, width, PILL_H, PILL_H / 2.0, ink);
            if let Some(text) = d.text(w, if focused { &PILL_FOCUSED } else { &PILL }) {
                text.draw(d, x + PILL_PAD, PILLS_TOP + 39.0, 1.0);
            }
            x += width + PILL_GAP;
        }
    }
}

/// « 1 h 52 min · ends at 23 h 09 », or « 40 min left · ends at 22 h 00 » for a title begun
pub fn ends_line(card: &Card, now: Now, french: bool) -> Option<String> {
    if let Some(line) = left_line(card, now, french) {
        return Some(line);
    }
    let m = card.minutes().filter(|m| *m > 0)?;
    Some(format!("{} · {} {}", runtime(m), t("ends at"), end_clock(now, m, french)))
}

/// An episode's « S2 E4 · Its name », else the year and two genres
pub fn about_line(card: &Card) -> String {
    let Some(it) = card.item.as_ref() else { return String::new() };
    if let Some(sub) = it.subtitle.clone().filter(|_| it.kind == ItemKind::Episode) {
        return sub;
    }
    it.year.map(|y| y.to_string()).into_iter().chain((!it.genres.is_empty()).then(|| it.genres.iter().take(2).cloned().collect::<Vec<_>>().join(", "))).collect::<Vec<_>>().join(" · ")
}

#[allow(clippy::too_many_arguments)]
fn draw_card(d: &mut Draw, layout: &mut Layout, images: &mut Images<Tex>, card: &Card, x: f32, focused: bool, now: Now, french: bool) {
    let scale = if focused { FOCUS_SCALE } else { 1.0 };
    let (w, h) = (CARD_W * scale, CARD_H * scale);
    let (cx, cy) = (x - (w - CARD_W) / 2.0, CARDS_TOP - (h - CARD_H) / 2.0);
    if focused {
        d.fill(cx - 5.0, cy - 5.0, w + 10.0, h + 10.0, 22.0, [1.0, 1.0, 1.0, 1.0]);
    }
    d.fill(cx, cy, w, h, 18.0, CARD_BG);
    let url = card.backdrop.clone().or_else(|| card.poster.clone());
    match url.and_then(|u| images.get(&u, PictureKind::Still, CARD_W, CARD_H, FOCUS_SCALE)) {
        Some(pic) => d.picture(pic, cx, cy, w, h, 1.0),
        None => {
            let lines = layout.wrap(&d.fonts, &card.title, &NAME, w - 48.0, 3);
            let top = cy + h / 2.0 - lines.len() as f32 * 18.0;
            for (k, line) in lines.iter().enumerate() {
                if let Some(text) = d.text(line, &NAME) {
                    text.draw(d, cx + (w - text.advance) / 2.0, top + 26.0 + k as f32 * 36.0, 1.0);
                }
            }
        }
    }
    if let Some(p) = card.progress() {
        d.fill(cx + 16.0, cy + h - 22.0, w - 32.0, 6.0, 3.0, [1.0, 1.0, 1.0, 0.3]);
        d.fill(cx + 16.0, cy + h - 22.0, (w - 32.0) * p.clamp(0.0, 1.0), 6.0, 3.0, [1.0, 1.0, 1.0, 1.0]);
    }
    let mut y = CARDS_TOP + CARD_H + 24.0;
    let name = layout.fit(&d.fonts, &card.title, &NAME, CARD_W);
    if let Some(text) = d.text(&name, &NAME) {
        text.draw(d, x, y + 30.0, 1.0);
    }
    y += 44.0;
    let about = about_line(card);
    if !about.is_empty() {
        let line = layout.fit(&d.fonts, &about, &META, CARD_W);
        if let Some(text) = d.text(&line, &META) {
            text.draw(d, x, y + 24.0, 1.0);
        }
        y += 36.0;
    }
    if let Some(ends) = ends_line(card, now, french) {
        let line = layout.fit(&d.fonts, &ends, &ENDS, CARD_W);
        if let Some(text) = d.text(&line, &ENDS) {
            text.draw(d, x, y + 24.0, 1.0);
        }
    }
}

/// Asks the first library plugin for tonight's titles; when it offers none (or fails, or there is no plugin), Jellyfin's « Not watched
/// yet » and Resume. The cards are made on the worker and posted to the open view.
fn load(asked: u32, mood: Option<Mood>) {
    fn send(asked: u32, read: Result<(Vec<Card>, bool), ()>) {
        post(move |app| {
            if let Some(n) = app.films.as_mut().and_then(|f| f.tonight.as_mut()) {
                n.came(asked, read);
            }
            app.redraw = true;
        });
    }
    fn from_jellyfin(asked: u32) {
        std::thread::spawn(move || {
            let cx = crate::jellyfin::context();
            let j = crate::jellyfin::sign_in();
            let mut items = crate::jellyfin::unwatched(&cx).unwrap_or_default();
            items.extend(crate::jellyfin::resume(&cx).unwrap_or_default());
            note!("films: tonight from jellyfin, {} titles", items.len());
            let cards: Vec<Card> = items.iter().map(|it| Card::of_item(it, j.as_ref())).collect();
            send(asked, if cards.is_empty() { Err(()) } else { Ok((cards, false)) });
        });
    }
    let reg = crate::plugins::registry().filter(|r| r.first(crate::plugins::Hook::Library).is_some());
    let Some(reg) = reg else { return from_jellyfin(asked) };
    reg.library(
        "tonight",
        move |src, cx| src.tonight(cx, mood.map(Mood::api)).unwrap_or_else(|| Err(PluginError::with_code("off", "no tonight"))),
        move |outcome| match outcome {
            crate::plugins::Outcome::Done(items) if !items.is_empty() => {
                let j = crate::jellyfin::sign_in();
                send(asked, Ok((items.iter().map(|it| Card::of_item(it, j.as_ref())).collect(), true)));
            }
            _ => from_jellyfin(asked),
        },
    );
}

/// The pool of a host shot: the fixture library's titles that have a length
pub fn fixture_pool(dir: &str) -> Vec<Card> {
    let mut pool: Vec<Card> = Vec::new();
    for c in library::fixture(dir).into_iter().flat_map(|s| s.cards) {
        if c.item.as_ref().is_some_and(|i| i.minutes.is_some()) && !pool.iter().any(|p| p.title == c.title) {
            pool.push(c);
        }
    }
    pool
}

impl FilmsScreen {
    /// « Ce soir ? » alone: Back closes the whole screen, as the web's view goes back home
    pub fn tonight_view(live: bool) -> FilmsScreen {
        let mut f = FilmsScreen::fixed(Vec::new());
        let mut n = Tonight::new(live, crate::clock::unix_now() as u64 ^ crate::ticks() as u64);
        if live {
            n.asked = 1;
            load(1, None);
        }
        f.tonight = Some(n);
        f
    }
}

impl App {
    /// the dev view {"view":"tonight"} (lot I1 gives it the remote's Disney+ key); a TV-less run with LUMEN_FIXTURES draws from the fixture
    pub fn open_tonight(&mut self) {
        if let Some(mut f) = self.films.take() {
            f.let_go(&mut self.draw.gfx);
        }
        self.films = Some(match std::env::var("LUMEN_FIXTURES") {
            Ok(dir) if cfg!(not(feature = "webos")) => {
                let mut f = FilmsScreen::tonight_view(false);
                f.tonight = Some(Tonight::fixed(fixture_pool(&format!("{dir}/films")), 7));
                f
            }
            _ => FilmsScreen::tonight_view(true),
        });
        note!("films: tonight");
        self.redraw = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_plugin_api::testing::FakeHost;
    use lumen_plugin_api::{Context, LibraryRows, LibrarySource, Result};

    fn item(id: &str, minutes: u32, genres: &[&str]) -> MediaItem {
        MediaItem { id: id.into(), title: id.into(), minutes: Some(minutes), genres: genres.iter().map(|g| g.to_string()).collect(), ..MediaItem::default() }
    }

    fn cards(items: &[MediaItem]) -> Vec<Card> {
        items.iter().map(|it| Card::of_item(it, None)).collect()
    }

    fn pool() -> Vec<Card> {
        cards(&[
            item("comedy", 95, &["Comédie"]),
            item("horror", 88, &["Horreur", "Thriller"]),
            item("epic", 180, &["Drame", "Guerre"]),
            item("cartoon", 82, &["Animation", "Familial"]),
            item("romcom", 118, &["Romance", "Comedy"]),
            item("doc", 70, &["Documentaire"]),
        ])
    }

    const NOW: Now = Now { hour: 21, minute: 17, twenty_four: true };

    /// A library plugin that draws its titles afresh at each call, as Ciné Pierro's tonight does
    struct Drawing(std::sync::atomic::AtomicU32);

    impl LibrarySource for Drawing {
        fn read(&self, _: &Context) -> Result<LibraryRows> {
            Ok(LibraryRows::default())
        }
        fn tonight(&self, _: &Context, _: Option<lumen_plugin_api::Mood>) -> Option<Result<Vec<MediaItem>>> {
            let n = self.0.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            Some(Ok((0..3).map(|k| item(&format!("d{n}{k}"), 100, &["Drame"])).collect()))
        }
    }

    #[test]
    fn three_titles_are_drawn_each_once() {
        let picks = pick(&pool(), None, &[], &mut Dice::new(3));
        assert_eq!(picks.len(), PICKS);
        let mut keys: Vec<&str> = picks.iter().map(|c| c.key.as_str()).collect();
        keys.dedup();
        assert_eq!(keys.len(), PICKS);
    }

    #[test]
    fn a_mood_keeps_the_titles_that_fit_it() {
        let only = |m| {
            let mut k: Vec<String> = pick(&pool(), Some(m), &[], &mut Dice::new(5)).into_iter().map(|c| c.title).collect();
            k.sort();
            k
        };
        assert_eq!(only(Mood::Light), ["cartoon", "comedy", "romcom"]);
        assert_eq!(only(Mood::Intense), ["epic", "horror"]);
        // four fit (95, 88, 82, 70 minutes): three of them are drawn
        let picks = pick(&pool(), Some(Mood::Short), &[], &mut Dice::new(5));
        assert_eq!(picks.len(), 3);
        assert!(picks.iter().all(|c| c.minutes().unwrap() <= SHORT_MINUTES));
    }

    #[test]
    fn what_is_left_of_a_title_begun_is_what_counts_as_short() {
        let mut long = item("begun", 150, &[]);
        long.resume_ticks = Some(120 * 600_000_000);
        assert_eq!(minutes_of(&long), Some(30));
        assert!(fits(&long, Mood::Short));
    }

    #[test]
    fn another_draw_avoids_the_titles_just_shown_when_it_can() {
        let mut n = Tonight::fixed(pool(), 11);
        let first: Vec<String> = n.picks().iter().map(|c| c.key.clone()).collect();
        n.key(Key::Up);
        for _ in 0..3 {
            n.key(Key::Right);
        }
        n.key(Key::Ok);
        let again: Vec<String> = n.picks().iter().map(|c| c.key.clone()).collect();
        assert_eq!(again.len(), 3);
        // six titles: the three others come first
        assert!(again.iter().all(|k| !first.contains(k)), "{first:?} then {again:?}");
    }

    #[test]
    fn choosing_a_mood_draws_again_and_choosing_it_again_drops_it() {
        let mut n = Tonight::fixed(pool(), 2);
        n.key(Key::Up);
        n.key(Key::Right);
        n.key(Key::Ok);
        assert_eq!(n.mood(), Some(Mood::Light));
        assert!(n.picks().iter().all(|c| fits(c.item.as_ref().unwrap(), Mood::Light)));
        n.key(Key::Ok);
        assert_eq!(n.mood(), None);
        n.key(Key::Down);
        assert_eq!(n.zone(), Zone::Cards);
    }

    #[test]
    fn ok_on_a_card_plays_it_and_back_closes() {
        let mut n = Tonight::fixed(pool(), 4);
        n.key(Key::Right);
        let second = n.picks()[1].key.clone();
        assert!(matches!(n.key(Key::Ok), Outcome::Press(Press::Play(c)) if c.key == second));
        assert_eq!(n.key(Key::Back), Outcome::Close);
        let mut empty = Tonight::fixed(Vec::new(), 1);
        assert_eq!(empty.key(Key::Ok), Outcome::Stay);
        assert_eq!(empty.empty_text(), "Nothing to watch tonight");
    }

    #[test]
    fn each_card_says_when_it_ends() {
        let c = Card::of_item(&item("x", 112, &["Drame"]), None);
        assert_eq!(ends_line(&c, NOW, false).unwrap(), "1 h 52 min · ends at 23:09");
        let mut begun = item("y", 100, &[]);
        begun.progress = Some(0.6);
        assert_eq!(ends_line(&Card::of_item(&begun, None), NOW, false).unwrap(), "40 min left · ends at 21:57");
        assert_eq!(ends_line(&Card::default(), NOW, false), None);
    }

    #[test]
    fn a_plugins_fresh_draws_add_to_the_pool() {
        let host = FakeHost::new();
        let cx = host.context("cine");
        let src = Drawing(Default::default());
        let mut n = Tonight::new(false, 9);
        for _ in 0..2 {
            let items = src.tonight(&cx, None).unwrap().unwrap();
            n.came(0, Ok((cards(&items), true)));
        }
        assert_eq!(n.pool.len(), 6);
        // a failure after titles came keeps them
        n.came(0, Err(()));
        assert_eq!((n.state(), n.picks().len()), (&State::Ready, 3));
        // an answer to an older ask is dropped
        n.came(5, Ok((cards(&[item("late", 90, &[])]), true)));
        assert_eq!(n.pool.len(), 6);
    }

    #[test]
    fn the_fixture_pool_has_titles_to_draw() {
        let p = fixture_pool(concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/films"));
        assert!(p.len() >= PICKS, "{}", p.len());
    }
}
