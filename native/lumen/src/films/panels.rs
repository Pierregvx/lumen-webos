// Panels over Films & series (docs/plans/native-films.md, U5), as the web's components: Rate (RatePanel, 1 to 10), the request's seasons
// (RequestPanel), its last step (QualityPanel: the pictures and « Right now » a catalog offers, or a plain confirmation), and a plugin's Form
// and Choice (FormPanel, ChoicePanel). A panel has the keys while it shows: Up/Down (Left/Right for Rate) move, OK acts, Back closes it.
//
// `Panel::key` only moves and ticks; what a panel does when it is done (`finish`) runs here too, with the app: the plugin calls go to the
// plugin's worker, their answers come back as a toast, a page, another panel or a reread of the title (`follow`).
//
// The Form's line of text is typed on the on-screen keyboard Search uses (crate::keyboard, its keys drawn by search.rs): OK on the line
// opens it in the panel, Done (or Down from its bottom row) keeps the text and goes to Send, Back leaves it as it was.
use super::library::Card;
use super::pages::{self, Place, Source};
use super::search;
use crate::draw::{Draw, Style};
use crate::gfx::{DESIGN_H, DESIGN_W};
use crate::home::Key;
use crate::i18n::{later, t, t_as};
use crate::keyboard::{Keyboard, Pressed};
use crate::layout::Layout;
use crate::plugins::{self, Outcome as Answer};
use crate::{post, App};
use lumen_plugin_api::{
    ActionResult, Availability, ChoiceSpec, FormSpec, ItemKind, Kind, NoteTone, RatedTitle, RequestFacts, RequestOffer, RequestOptions, RequestQuality,
    Requested, SourceLevel, Title, TitleRef,
};
use std::sync::Arc;

/// Rate: Left/Right pick 1 to 10, OK keeps it, Back cancels
pub struct Rate {
    pub target: RatedTitle,
    /// the card the score shows on
    pub card: String,
    pub score: u8,
    /// « You finished X »: asked after a play watched to the end (lot P4, `AfterPlay`); Back skips it, which the plugins hear
    pub finished: bool,
}

/// A series' seasons not here: « Every missing season », each season (OK ticks it), then « Request (n) »
pub struct Seasons {
    pub title: Title,
    pub open: Vec<u32>,
    pub picked: Vec<u32>,
    /// 0: every season, 1..=n: a season, n + 1: Request
    pub at: usize,
}

/// What each picture can expect, as it comes
#[derive(Clone, Debug, PartialEq)]
pub enum Facts {
    Looking,
    Known(Option<RequestFacts>),
}

/// The request's last step: one row per picture the catalog offers (or one Request row), then « Right now » when offered
pub struct Quality {
    pub title: Title,
    pub seasons: Option<Vec<u32>>,
    pub offer: Option<RequestOffer>,
    pub facts: Facts,
    pub now: bool,
    pub at: usize,
    moved: bool,
}

/// A plugin's form: its options, the line of text, Send
pub struct Form {
    pub plugin: &'static str,
    pub spec: FormSpec,
    pub option: String,
    pub text: String,
    pub at: usize,
    /// the keyboard over the form while the line of text is typed
    pub keyboard: Option<Keyboard>,
}

/// the keyboard's action row in a form: Space, Delete, Clear, Done
const FORM_ACTIONS: [&str; 4] = [later("Space"), later("Delete"), later("Clear"), later("Done")];

/// A plugin's short list
pub struct Choice {
    pub plugin: &'static str,
    pub spec: ChoiceSpec,
    pub at: usize,
}

pub enum Panel {
    Rate(Rate),
    Seasons(Seasons),
    Quality(Quality),
    Form(Form),
    Choice(Choice),
}

/// What a key did to a panel
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    Stay,
    /// Back: the panel goes, nothing is sent
    Close,
    /// OK on what sends: `finish` it
    Done,
}

fn moved(at: &mut usize, key: Key, last: usize) {
    match key {
        Key::Up => *at = at.saturating_sub(1),
        Key::Down => *at = (*at + 1).min(last),
        _ => {}
    }
}

impl Seasons {
    pub fn new(title: Title, only_aired: bool) -> Seasons {
        let open: Vec<u32> = title
            .seasons
            .iter()
            .flatten()
            .filter(|s| s.availability == Availability::None && !(only_aired && s.aired == Some(false)))
            .map(|s| s.number)
            .collect();
        let at = usize::from(!open.is_empty());
        Seasons { title, open, picked: Vec::new(), at }
    }

    fn all(&self) -> bool {
        !self.open.is_empty() && self.picked.len() == self.open.len()
    }
}

impl Quality {
    pub fn new(title: Title, seasons: Option<Vec<u32>>, offer: Option<RequestOffer>) -> Quality {
        let pictures = offer.as_ref().map(|o| o.qualities.clone()).unwrap_or_default();
        let at = pictures.iter().position(|q| *q == RequestQuality::Best).unwrap_or(0);
        let facts = if offer.is_some() { Facts::Looking } else { Facts::Known(None) };
        Quality { title, seasons, offer, facts, now: false, at, moved: false }
    }

    pub fn pictures(&self) -> &[RequestQuality] {
        self.offer.as_ref().map(|o| o.qualities.as_slice()).unwrap_or(&[])
    }

    fn with_now(&self) -> bool {
        self.offer.as_ref().is_some_and(|o| o.now)
    }

    fn count(&self) -> usize {
        self.pictures().len().max(1) + usize::from(self.with_now())
    }

    /// The facts came: the panel starts on the catalog's pick, unless the person has already moved
    pub fn facts_came(&mut self, facts: Option<RequestFacts>) {
        if let Some(i) = facts.as_ref().and_then(|f| f.pick).and_then(|p| self.pictures().iter().position(|q| *q == p)) {
            if !self.moved {
                self.at = i;
            }
        }
        self.facts = Facts::Known(facts);
    }

    /// what the request carries: the picture on the focused row, and « Right now » when ticked
    pub fn options(&self) -> RequestOptions {
        match self.pictures().get(self.at) {
            Some(q) => RequestOptions { quality: Some(*q), now: self.with_now() && self.now },
            None => RequestOptions::default(),
        }
    }
}

impl Form {
    pub fn new(plugin: &'static str, spec: FormSpec) -> Form {
        let option = spec.options.first().map(|o| o.id.clone()).unwrap_or_default();
        Form { plugin, spec, option, text: String::new(), at: 0, keyboard: None }
    }
    fn text_row(&self) -> usize {
        self.spec.options.len()
    }

    /// A key while the keyboard is open: Done or Down from its bottom row keeps the text, Back leaves the line as it was
    fn type_key(&mut self, key: Key) {
        let Some(k) = self.keyboard.as_mut() else { return };
        match k.key(key) {
            Pressed::Action(0) => {
                if !k.typed.is_empty() && !k.typed.ends_with(' ') {
                    k.typed.push(' ');
                }
            }
            Pressed::Action(1) => k.delete(),
            Pressed::Action(2) => k.typed.clear(),
            Pressed::Action(_) | Pressed::OffBottom => {
                self.text = k.typed.trim().to_string();
                self.keyboard = None;
                self.at = self.text_row() + 1;
            }
            Pressed::None if key == Key::Back => self.keyboard = None,
            _ => {}
        }
    }
}

impl Panel {
    pub fn key(&mut self, key: Key) -> Step {
        if let Panel::Form(f) = self {
            if f.keyboard.is_some() {
                f.type_key(key);
                return Step::Stay;
            }
        }
        if key == Key::Back {
            return Step::Close;
        }
        match self {
            Panel::Rate(r) => match key {
                Key::Left => r.score = r.score.saturating_sub(1).max(1),
                Key::Right => r.score = (r.score + 1).min(10),
                Key::Ok => return Step::Done,
                _ => {}
            },
            Panel::Seasons(s) => {
                let last = s.open.len() + 1;
                if key != Key::Ok {
                    moved(&mut s.at, key, last);
                } else if s.at == 0 {
                    s.picked = if s.all() { Vec::new() } else { s.open.clone() };
                } else if s.at == last {
                    if !s.picked.is_empty() {
                        return Step::Done;
                    }
                } else {
                    let n = s.open[s.at - 1];
                    match s.picked.iter().position(|x| *x == n) {
                        Some(i) => {
                            s.picked.remove(i);
                        }
                        None => {
                            s.picked.push(n);
                            s.picked.sort_unstable();
                        }
                    }
                }
            }
            Panel::Quality(q) => {
                let last = q.count() - 1;
                if key != Key::Ok {
                    if matches!(key, Key::Up | Key::Down) {
                        q.moved = true;
                    }
                    moved(&mut q.at, key, last);
                } else if q.with_now() && q.at == last {
                    q.now = !q.now;
                } else {
                    return Step::Done;
                }
            }
            Panel::Form(f) => {
                let (text, send) = (f.text_row(), f.text_row() + 1);
                if key != Key::Ok {
                    moved(&mut f.at, key, send);
                } else if f.at < text {
                    f.option = f.spec.options[f.at].id.clone();
                    f.at = text;
                } else if f.at == text {
                    let mut k = Keyboard::new(&search::KEY_ROWS, FORM_ACTIONS.len());
                    k.reset(&f.text);
                    f.keyboard = Some(k);
                } else {
                    return Step::Done;
                }
            }
            Panel::Choice(c) => {
                if key == Key::Ok {
                    return if c.spec.rows.is_empty() { Step::Close } else { Step::Done };
                }
                moved(&mut c.at, key, c.spec.rows.len().saturating_sub(1));
            }
        }
        Step::Stay
    }
}

// ---------- what a panel does ----------

/// What a title's score is kept as (the web's rateTarget): a library film or series by its Jellyfin id (an episode rates its series), a
/// catalog title by its TMDB id as Ciné Pierro keeps it (tmdb:<movie|tv>:<id>)
pub fn rate_target(card: &Card) -> Option<RatedTitle> {
    if card.tile.is_some() {
        return None;
    }
    if let Some(it) = &card.item {
        return match it.kind {
            ItemKind::Episode => it.series_id.clone().map(|id| RatedTitle { id, kind: ItemKind::Series, title: it.title.clone(), year: None }),
            kind => Some(RatedTitle { id: it.id.clone(), kind, title: it.title.clone(), year: it.year }),
        };
    }
    let k = card.catalog.as_ref()?;
    Some(RatedTitle {
        id: format!("tmdb:{}:{}", k.kind.as_str(), k.tmdb_id),
        kind: if k.kind == Kind::Tv { ItemKind::Series } else { ItemKind::Movie },
        title: k.title.clone(),
        year: k.year,
    })
}

pub fn rate(card: &Card) -> Option<Panel> {
    let target = rate_target(card)?;
    let score = card.mine().map(|s| s.round().clamp(1.0, 10.0) as u8).unwrap_or(7);
    Some(Panel::Rate(Rate { target, card: card.key.clone(), score, finished: false }))
}

fn set_panel(app: &mut App, panel: Panel) {
    if let Some(f) = app.films.as_mut() {
        f.set_panel(Some(panel));
    }
    app.redraw = true;
}

fn no_catalog() {
    crate::toast(t("No plugin gives a catalog").to_string(), true);
}

/// The Request button: a film goes to its last step, a series first to its seasons (which only its full record has)
pub fn ask(app: &mut App, card: &Card) {
    let Some(title) = card.known().cloned() else { return };
    if title.kind == Kind::Movie {
        return choose(app, title, None);
    }
    if title.seasons.is_some() {
        return seasons_or_choose(app, title);
    }
    let Some(reg) = plugins::registry() else { return no_catalog() };
    let r = TitleRef { kind: title.kind, title: title.title.clone(), year: title.year, tmdb_id: Some(title.tmdb_id.clone()), ..TitleRef::default() };
    let asked = reg.catalog(
        "title",
        move |cat, cx| cat.title(cx, &r),
        |outcome| {
            post(move |app| {
                match outcome {
                    Answer::Done(full) => seasons_or_choose(app, full),
                    _ => crate::toast(t("The plugin did not answer").to_string(), true),
                }
                app.redraw = true;
            })
        },
    );
    if !asked {
        no_catalog();
    }
}

/// a series Seerr gives no season to ask for: all of it, after the last step
fn seasons_or_choose(app: &mut App, title: Title) {
    let panel = Seasons::new(title, false);
    if panel.open.is_empty() {
        choose(app, panel.title, None);
    } else {
        set_panel(app, Panel::Seasons(panel));
    }
}

/// « + Missing seasons »: a series partly here, its seasons out and not here
pub fn more(app: &mut App, card: &Card) {
    let Some(title) = card.record.clone() else { return };
    set_panel(app, Panel::Seasons(Seasons::new(title, true)));
}

/// The seasons a series' record says are out and not here, nor asked (the sheet's « + Missing seasons »)
pub fn missing_seasons(card: &Card) -> bool {
    card.record.as_ref().is_some_and(|r| r.kind == Kind::Tv && r.seasons.iter().flatten().any(|s| s.availability == Availability::None && s.aired != Some(false)))
}

/// The request's last step: what the catalog offers (draw thread: no waiting), and each picture's sources read on its worker; without an
/// offer, a series' seasons go at once (they were confirmed by their own panel) and a film is confirmed by one Request row
pub fn choose(app: &mut App, title: Title, seasons: Option<Vec<u32>>) {
    let (Some(reg), Some(id)) = (plugins::registry(), pages::catalog_plugin()) else { return no_catalog() };
    let t2 = title.clone();
    let offer = reg.guard(id, "request_offer", move |p, cx| p.catalog().and_then(|c| c.request_offer(cx, &t2)), None);
    if offer.is_none() && seasons.as_ref().is_some_and(|s| !s.is_empty()) {
        return send(app, title, seasons, RequestOptions::default());
    }
    if offer.is_some() {
        let (t2, s2, key) = (title.clone(), seasons.clone(), title.tmdb_id.clone());
        reg.catalog(
            "request_facts",
            move |cat, cx| cat.request_facts(cx, &t2, s2.as_deref()),
            move |outcome| {
                let facts = outcome.ok().flatten();
                post(move |app| {
                    if let Some(Panel::Quality(q)) = app.films.as_mut().and_then(|f| f.panel_mut()) {
                        if q.title.tmdb_id == key {
                            q.facts_came(facts);
                        }
                    }
                    app.redraw = true;
                })
            },
        );
    }
    set_panel(app, Panel::Quality(Quality::new(title, seasons, offer)));
}

/// Sends the request; every row showing the title says Requested once it is taken
fn send(_app: &mut App, title: Title, seasons: Option<Vec<u32>>, options: RequestOptions) {
    let Some(reg) = plugins::registry() else { return no_catalog() };
    let (t2, s2) = (title.clone(), seasons.clone());
    let asked = reg.catalog(
        "request",
        move |cat, cx| cat.request(cx, &t2, s2.as_deref(), options),
        move |outcome| {
            post(move |app| {
                match outcome {
                    Answer::Done(Requested::Done) => {
                        if let Some(f) = app.films.as_mut() {
                            f.requested(title.kind, &title.tmdb_id);
                        }
                        let one = seasons.as_ref().filter(|s| s.len() == 1).map(|s| format!(" · {} {}", t("Season"), s[0])).unwrap_or_default();
                        crate::toast(format!("{} · {}{one}", t("Requested"), title.title), false);
                    }
                    Answer::Done(Requested::Said(why)) => crate::toast(t(&why).to_string(), true),
                    Answer::Refused(why) => crate::toast(t(&why.message).to_string(), true),
                    Answer::Failed(_) => crate::toast(t("The plugin did not answer").to_string(), true),
                }
                app.redraw = true;
            })
        },
    );
    if !asked {
        no_catalog();
    }
}

/// A panel's OK on what sends
pub fn finish(app: &mut App, panel: Panel) {
    match panel {
        Panel::Rate(r) => {
            if let Some(reg) = plugins::registry() {
                reg.rated(&r.target, Some(r.score));
            }
            if let Some(f) = app.films.as_mut() {
                f.rated(&r.card, r.score);
            }
            crate::toast(format!("{} · {}/10", r.target.title, r.score), false);
        }
        Panel::Seasons(s) => choose(app, s.title, Some(s.picked)),
        Panel::Quality(q) => {
            let options = q.options();
            send(app, q.title, q.seasons, options)
        }
        Panel::Form(f) => {
            let (send, option, text) = (f.spec.send.clone(), f.option.clone(), f.text.trim().to_string());
            run(f.plugin, "send", Arc::new(move |cx| send(cx, &option, &text)));
        }
        Panel::Choice(c) => {
            let (pick, at) = (c.spec.pick.clone(), c.at);
            run(c.plugin, "pick", Arc::new(move |cx| pick(cx, at)));
        }
    }
    app.redraw = true;
}

/// Runs a plugin's closure on its worker, and follows what it answers
pub fn run(plugin: &'static str, what: &str, f: lumen_plugin_api::Run) {
    let Some(reg) = plugins::registry() else { return };
    let label = what.to_string();
    reg.run(plugin, what, f, move |outcome| {
        post(move |app| {
            match outcome {
                Answer::Done(r) => follow(app, plugin, &label, r),
                Answer::Refused(why) => crate::toast(t(&why.message).to_string(), true),
                Answer::Failed(_) => crate::toast(t("The plugin did not answer").to_string(), true),
            }
            app.redraw = true;
        })
    });
}

/// What a plugin's button (or form, or choice) asked for: say something, open a page, a form or a list, read the title again
pub fn follow(app: &mut App, plugin: &'static str, name: &str, r: ActionResult) {
    if let Some(e) = &r.error {
        crate::toast(t(e).to_string(), true);
    } else if let Some(text) = &r.toast {
        crate::toast(t(text).to_string(), false);
    }
    let Some(f) = app.films.as_mut() else { return };
    if let Some(load) = r.page {
        let title = f.hero().map(|h| h.title.clone()).unwrap_or_else(|| name.to_string());
        let key = format!("pg:{plugin}:{name}:{}", crate::ticks());
        f.push_page(Place::new(key.clone(), title, None, Some(plugin)));
        pages::load(key, Source::Load(plugin, load));
    }
    if let Some(form) = r.form {
        f.set_panel(Some(Panel::Form(Form::new(plugin, form))));
    } else if let Some(choice) = r.choice {
        f.set_panel(Some(Panel::Choice(Choice { plugin, spec: choice, at: 0 })));
    }
    if r.reload {
        f.forget_record();
    }
}

// ---------- drawing ----------

const BOX_W: f32 = 900.0;
const PAD: f32 = 48.0;
const ROW_H: f32 = 66.0;
const ROW_GAP: f32 = 8.0;
/// the rows shown at once; a longer list scrolls inside the box (South Park has 30 seasons)
const ROWS_SHOWN: usize = 8;
const INK: [f32; 3] = [1.0, 1.0, 1.0];
const DARK: [f32; 3] = [0.067, 0.067, 0.067];
const ASK: Style = Style { px: 24, weight: "500", spacing_em: 0.0, feature: "", ink: [0.75, 0.76, 0.8], shadows: &[] };
const TITLE: Style = Style { px: 40, weight: "700", spacing_em: -0.01, feature: "", ink: INK, shadows: &[] };
const ROW: Style = Style { px: 28, weight: "500", spacing_em: 0.0, feature: "", ink: INK, shadows: &[] };
const ROW_ON: Style = Style { weight: "600", ink: DARK, ..ROW };
const SIDE: Style = Style { px: 22, weight: "500", spacing_em: 0.0, feature: "", ink: [0.75, 0.76, 0.8], shadows: &[] };
const SIDE_ON: Style = Style { ink: [0.3, 0.3, 0.33], ..SIDE };
const NUMBER: Style = Style { px: 34, weight: "600", spacing_em: 0.0, feature: "", ink: INK, shadows: &[] };
const NUMBER_ON: Style = Style { ink: DARK, ..NUMBER };
const OK_INK: [f32; 3] = [0.29, 0.87, 0.5];
const BUSY_INK: [f32; 3] = [0.98, 0.75, 0.36];

/// A row as drawn: its words, what sits on its right (a tick, the sources), dimmed (nothing to send yet), the right side's colour
struct Line {
    text: String,
    side: String,
    off: bool,
    tone: Option<[f32; 3]>,
}

fn line(text: impl Into<String>, side: impl Into<String>) -> Line {
    Line { text: text.into(), side: side.into(), off: false, tone: None }
}

fn tick(on: bool) -> &'static str {
    if on {
        "✓"
    } else {
        ""
    }
}

fn quality_name(q: RequestQuality) -> &'static str {
    match q {
        RequestQuality::Best => t("Best available"),
        RequestQuality::P2160 => "4K",
        RequestQuality::P1080 => "1080p",
        RequestQuality::P720 => "720p",
    }
}

fn level_name(l: SourceLevel) -> &'static str {
    match l {
        SourceLevel::Fast => t("Fast download"),
        SourceLevel::Ok => t("Downloadable"),
        SourceLevel::Slow => t("Slow: few sources"),
        SourceLevel::None => t("Not found for now"),
    }
}

fn level_ink(l: SourceLevel) -> Option<[f32; 3]> {
    match l {
        SourceLevel::Fast | SourceLevel::Ok => Some(OK_INK),
        SourceLevel::Slow => Some(BUSY_INK),
        SourceLevel::None => None,
    }
}

// ---------- « You finished X », after the player (lot P4) ----------

/// The rating asked once a play watched to the end has closed, as the web asks over its home and Films (App.tsx toRateNow): the player
/// leaves the title in `slot` (from its worker, when the source's stop says « watched to the end »), and the panel shows over whatever
/// is under the player (native Films or the home) as soon as the player is gone. OK sends the score to the plugins (`rated`), Back a
/// skip (`rated` with none), as the web's RatePanel.
#[derive(Default)]
pub struct AfterPlay {
    pub slot: std::sync::Arc<std::sync::Mutex<Option<RatedTitle>>>,
    pub panel: Option<Panel>,
    layout: Layout,
}

/// the panel for a title just finished: 7 to start, as the web's
pub fn finished(target: RatedTitle) -> Panel {
    Panel::Rate(Rate { card: format!("jf:{}", target.id), target, score: 7, finished: true })
}

impl App {
    /// Once the player has closed: the title it left to rate, if any, becomes the panel.
    pub fn after_play_tick(&mut self) {
        if self.player.is_some() || self.after_play.panel.is_some() {
            return;
        }
        let Some(target) = self.after_play.slot.lock().ok().and_then(|mut s| s.take()) else { return };
        crate::note!("rate: {} finished", target.title);
        self.after_play.panel = Some(finished(target));
        self.redraw = true;
    }

    /// The keys while « You finished » shows (it comes first, over Films and the home). False when it does not show.
    pub fn after_play_key(&mut self, key: Key) -> bool {
        let Some(panel) = self.after_play.panel.as_mut() else { return false };
        self.redraw = true;
        match panel.key(key) {
            Step::Stay => {}
            Step::Close => {
                if let Some(Panel::Rate(r)) = self.after_play.panel.take() {
                    if let Some(reg) = plugins::registry() {
                        reg.rated(&r.target, None);
                    }
                }
            }
            Step::Done => {
                if let Some(p) = self.after_play.panel.take() {
                    finish(self, p);
                }
            }
        }
        true
    }

    /// Draws it over the frame just drawn under it.
    pub fn draw_after_play(&mut self) {
        if let Some(panel) = &self.after_play.panel {
            draw(&mut self.draw, &mut self.after_play.layout, panel);
        }
    }
}

/// « 4.2 GB », « 700 MB »
pub fn size_text(bytes: u64) -> String {
    if bytes >= 1_000_000_000 {
        format!("{:.1} GB", bytes as f64 / 1e9)
    } else {
        format!("{} MB", (bytes as f64 / 1e6).round() as u64)
    }
}

/// a picture's row's right side: its level, sources and size, once the catalog has looked
pub fn facts_text(facts: &Facts, q: RequestQuality) -> (String, Option<[f32; 3]>) {
    let known = match facts {
        Facts::Looking => return (t("Looking…").to_string(), None),
        Facts::Known(None) => return (String::new(), None),
        Facts::Known(Some(k)) => k,
    };
    let Some(f) = known.levels.iter().find(|l| l.quality == q) else { return (String::new(), None) };
    let parts = [Some(level_name(f.level).to_string()), f.seeders.filter(|n| *n > 0).map(|n| format!("{n} {}", t("sources"))), f.size.map(size_text)];
    (parts.into_iter().flatten().collect::<Vec<_>>().join(" · "), level_ink(f.level))
}

/// The panel's words: what is asked (small), its title, its rows, the focused row, the lines under it
struct Shown {
    ask: Option<String>,
    title: String,
    note: Option<String>,
    rows: Vec<Line>,
    at: usize,
    foot: Vec<(String, Option<[f32; 3]>)>,
}

fn shown(panel: &Panel) -> Shown {
    match panel {
        Panel::Rate(r) if r.finished => Shown {
            ask: Some(t("You finished").into()),
            title: r.target.title.clone(),
            note: None,
            rows: Vec::new(),
            at: 0,
            // the web's words are long in French: one line for OK, one for Back
            foot: t("OK rates it out of 10 for your picks · Back skips").split(" · ").map(|line| (line.to_string(), None)).collect(),
        },
        Panel::Rate(r) => Shown {
            ask: Some(t("Your rating").into()),
            title: r.target.title.clone(),
            note: None,
            rows: Vec::new(),
            at: 0,
            foot: vec![(t("OK keeps it for your picks · Back cancels").into(), None)],
        },
        Panel::Seasons(s) => {
            let last = if s.picked.is_empty() { t("Tick the seasons to request").to_string() } else { format!("{} ({})", t("Request"), s.picked.len()) };
            let mut rows = vec![line(t("Every missing season"), tick(s.all()))];
            rows.extend(s.open.iter().map(|n| line(format!("{} {n}", t("Season")), tick(s.picked.contains(n)))));
            rows.push(Line { off: s.picked.is_empty(), ..line(last, "") });
            Shown { ask: None, title: s.title.title.clone(), note: None, rows, at: s.at, foot: Vec::new() }
        }
        Panel::Quality(q) => {
            let what = match q.seasons.as_deref() {
                Some([one]) => format!(" · {} {one}", t("Season")),
                Some(list) if !list.is_empty() => format!(" · {} {}", list.len(), t("seasons")),
                _ => String::new(),
            };
            let mut rows: Vec<Line> = if q.pictures().is_empty() {
                vec![line(format!("+ {}", t("Request")), "")]
            } else {
                q.pictures()
                    .iter()
                    .map(|p| {
                        let (side, tone) = facts_text(&q.facts, *p);
                        Line { tone, ..line(quality_name(*p), side) }
                    })
                    .collect()
            };
            if q.with_now() {
                rows.push(line(t("Right now"), if q.now { "✓" } else { t("Off-peak hours") }));
            }
            let note = match &q.facts {
                Facts::Known(Some(k)) => k.note.clone().map(|n| (n, None)),
                _ => None,
            };
            Shown {
                ask: None,
                title: if q.pictures().is_empty() { t("Request it?") } else { t("Which picture?") }.into(),
                note: Some(format!("{}{what}", q.title.title)),
                rows,
                at: q.at,
                foot: note.into_iter().collect(),
            }
        }
        Panel::Form(f) => {
            let mut rows: Vec<Line> = f.spec.options.iter().map(|o| {
                let words = match &o.hint {
                    Some(h) => format!("{} · {}", t(&o.label), t(h)),
                    None => t(&o.label).to_string(),
                };
                line(words, tick(o.id == f.option))
            }).collect();
            let typed = if f.text.is_empty() { Line { off: true, ..line(t(&f.spec.placeholder), "") } } else { line(f.text.clone(), "") };
            rows.push(typed);
            rows.push(line(t("Send"), ""));
            let foot = f.spec.notes.iter().take(3).map(|n| (n.text.clone(), n.tone.map(|x| if x == NoteTone::Ok { OK_INK } else { BUSY_INK }))).collect();
            Shown { ask: Some(t(&f.spec.heading).into()), title: f.spec.title.clone(), note: None, rows, at: f.at, foot }
        }
        Panel::Choice(c) => Shown {
            ask: None,
            title: t(&c.spec.title).into(),
            note: c.spec.note.as_ref().map(|n| t(n).to_string()),
            rows: c.spec.rows.iter().map(|r| line(t(r), "")).collect(),
            at: c.at,
            foot: Vec::new(),
        },
    }
}

/// The first row drawn, so the focused one stays in view
pub fn first_shown(count: usize, at: usize) -> usize {
    if count <= ROWS_SHOWN {
        0
    } else {
        at.saturating_sub(ROWS_SHOWN - 2).min(count - ROWS_SHOWN)
    }
}

/// Draws the panel over the screen: a shade, then its box in the middle
pub fn draw(d: &mut Draw, layout: &mut Layout, panel: &Panel) {
    d.fill(0.0, 0.0, DESIGN_W, DESIGN_H, 0.0, [0.0, 0.0, 0.0, 0.7]);
    if let Panel::Form(f) = panel {
        if let Some(k) = &f.keyboard {
            return draw_typing(d, layout, f, k);
        }
    }
    let s = shown(panel);
    let inner = BOX_W - 2.0 * PAD;
    let first = first_shown(s.rows.len(), s.at);
    let rows_drawn = s.rows.len().min(ROWS_SHOWN);
    let mut h = PAD + 52.0;
    h += if s.ask.is_some() { 40.0 } else { 0.0 } + if s.note.is_some() { 40.0 } else { 0.0 };
    h += match panel {
        Panel::Rate(_) => 24.0 + 80.0,
        _ => 20.0 + rows_drawn as f32 * (ROW_H + ROW_GAP),
    };
    h += s.foot.len() as f32 * 36.0 + if s.foot.is_empty() { 0.0 } else { 16.0 } + PAD;
    let (x, mut y) = ((DESIGN_W - BOX_W) / 2.0, ((DESIGN_H - h) / 2.0).max(40.0));
    d.fill(x, y, BOX_W, h, 32.0, [0.098, 0.106, 0.157, 0.97]);
    y += PAD;
    if let Some(ask) = &s.ask {
        let words = layout.fit(&d.fonts, ask, &ASK, inner);
        if let Some(text) = d.text(&words, &ASK) {
            text.draw(d, x + PAD, y + 24.0, 1.0);
        }
        y += 40.0;
    }
    let title = layout.fit(&d.fonts, &s.title, &TITLE, inner);
    if let Some(text) = d.text(&title, &TITLE) {
        text.draw(d, x + PAD, y + 40.0, 1.0);
    }
    y += 52.0;
    if let Some(note) = &s.note {
        let words = layout.fit(&d.fonts, note, &ASK, inner);
        if let Some(text) = d.text(&words, &ASK) {
            text.draw(d, x + PAD, y + 30.0, 1.0);
        }
        y += 40.0;
    }
    if let Panel::Rate(r) = panel {
        y += 24.0;
        let step = inner / 10.0;
        for n in 1..=10u8 {
            let cx = x + PAD + (n - 1) as f32 * step;
            let on = n == r.score;
            d.fill(cx + 4.0, y, step - 8.0, 72.0, 18.0, if on { [1.0, 1.0, 1.0, 1.0] } else { [1.0, 1.0, 1.0, 0.1] });
            if let Some(text) = d.text(&n.to_string(), if on { &NUMBER_ON } else { &NUMBER }) {
                text.draw(d, cx + (step - text.advance) / 2.0, y + 48.0, 1.0);
            }
        }
        y += 80.0;
    } else {
        y += 20.0;
        for (i, row) in s.rows.iter().enumerate().skip(first).take(ROWS_SHOWN) {
            let on = i == s.at;
            if on {
                d.fill(x + PAD - 16.0, y, inner + 32.0, ROW_H, ROW_H / 2.0, [1.0, 1.0, 1.0, 1.0]);
            }
            let side_style = if on { &SIDE_ON } else { &SIDE };
            let side_tone = row.tone.filter(|_| !on).map(|ink| Style { ink, ..SIDE });
            let side_style = side_tone.as_ref().unwrap_or(side_style);
            let side = layout.fit(&d.fonts, &row.side, side_style, inner * 0.7);
            let side_w = if side.is_empty() { 0.0 } else { layout.width(&d.fonts, &side, side_style) + 16.0 };
            let words = layout.fit(&d.fonts, &row.text, &ROW, inner - side_w);
            let alpha = if row.off && !on { 0.55 } else { 1.0 };
            if let Some(text) = d.text(&words, if on { &ROW_ON } else { &ROW }) {
                text.draw(d, x + PAD, y + 43.0, alpha);
            }
            if let Some(text) = d.text(&side, side_style) {
                text.draw(d, x + BOX_W - PAD - text.advance, y + 42.0, 1.0);
            }
            y += ROW_H + ROW_GAP;
        }
    }
    if !s.foot.is_empty() {
        y += 16.0;
    }
    for (words, tone) in &s.foot {
        let style = tone.map(|ink| Style { ink, ..ASK });
        let style = style.as_ref().unwrap_or(&ASK);
        let fitted = layout.fit(&d.fonts, words, style, inner);
        if let Some(text) = d.text(&fitted, style) {
            text.draw(d, x + PAD, y + 26.0, 1.0);
        }
        y += 36.0;
    }
}

/// A form's line of text being typed: the form's heading and title, the field, the keyboard
fn draw_typing(d: &mut Draw, layout: &mut Layout, f: &Form, k: &Keyboard) {
    let keys = search::keys_width();
    let rows = (k.action_row() + 1) as f32;
    let h = PAD + 40.0 + 52.0 + 20.0 + search::FIELD_H + 26.0 + rows * (search::KEY_H + search::KEY_GAP) - search::KEY_GAP + PAD;
    let w = keys + 2.0 * PAD;
    let (x, mut y) = ((DESIGN_W - w) / 2.0, ((DESIGN_H - h) / 2.0).max(40.0));
    d.fill(x, y, w, h, 32.0, [0.098, 0.106, 0.157, 0.97]);
    y += PAD;
    let ask = layout.fit(&d.fonts, t(&f.spec.heading), &ASK, keys);
    if let Some(text) = d.text(&ask, &ASK) {
        text.draw(d, x + PAD, y + 24.0, 1.0);
    }
    y += 40.0;
    let title = layout.fit(&d.fonts, &f.spec.title, &TITLE, keys);
    if let Some(text) = d.text(&title, &TITLE) {
        text.draw(d, x + PAD, y + 40.0, 1.0);
    }
    y += 52.0 + 20.0;
    search::draw_field(d, layout, &k.typed, t(&f.spec.placeholder), x + PAD, y, keys);
    y += search::FIELD_H + 26.0;
    search::draw_keys(d, k, x + PAD, y, keys, |c| (if c == 2 { t_as("Clear (keyboard)", FORM_ACTIONS[c]) } else { t(FORM_ACTIONS[c]) }).to_string());
}

/// A panel over the fixture's titles, for the host shots `films rate|seasons|quality|form|choice`
pub fn fixture(name: &str, hero: Option<&Card>) -> Option<Panel> {
    use lumen_plugin_api::{FormNote, FormOption, LevelFacts, TitleSeason};
    let series = Title {
        tmdb_id: "1".into(),
        kind: Kind::Tv,
        title: "Severance".into(),
        seasons: Some((1..=4).map(|n| TitleSeason { number: n, availability: if n == 1 { Availability::Available } else { Availability::None }, aired: Some(n < 4), air_date: None }).collect()),
        ..Title::default()
    };
    Some(match name {
        "rate" => rate(hero?)?,
        "seasons" => {
            let mut s = Seasons::new(series, false);
            s.picked = vec![2];
            s.at = 2;
            Panel::Seasons(s)
        }
        "quality" => {
            let offer = RequestOffer { qualities: vec![RequestQuality::Best, RequestQuality::P2160, RequestQuality::P1080], now: true };
            let mut q = Quality::new(series, Some(vec![2, 3]), Some(offer));
            q.facts_came(Some(RequestFacts {
                levels: vec![
                    LevelFacts { quality: RequestQuality::P2160, level: SourceLevel::Slow, seeders: Some(3), size: Some(62_000_000_000) },
                    LevelFacts { quality: RequestQuality::P1080, level: SourceLevel::Fast, seeders: Some(214), size: Some(14_300_000_000) },
                ],
                pick: Some(RequestQuality::P1080),
                note: Some("La saison 3 n'est pas encore sortie partout.".into()),
            }));
            Panel::Quality(q)
        }
        "form" => Panel::Form(Form::new(
            "fixture",
            FormSpec {
                heading: "Report a problem".into(),
                title: hero?.title.clone(),
                options: vec![
                    FormOption { id: "subs".into(), label: "Subtitles".into(), hint: Some("out of sync, missing".into()) },
                    FormOption { id: "picture".into(), label: "Picture".into(), hint: None },
                    FormOption { id: "sound".into(), label: "Sound".into(), hint: None },
                ],
                placeholder: "What is wrong? (optional)".into(),
                notes: vec![FormNote { text: "Sent on 28 Nov: subtitles late".into(), tone: Some(NoteTone::Busy) }],
                send: Arc::new(|_, _, _| Ok(ActionResult::default())),
            },
        )),
        "choice" => Panel::Choice(Choice {
            plugin: "fixture",
            spec: ChoiceSpec {
                title: "⚡ Prepare".into(),
                note: Some("On the fast disk for 48 h".into()),
                rows: vec!["Now".into(), "Tonight".into()],
                pick: Arc::new(|_, _| Ok(ActionResult::default())),
            },
            at: 0,
        }),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_plugin_api::{FormOption, LevelFacts, MediaItem, TitleSeason};

    fn series(seasons: &[(u32, Availability, Option<bool>)]) -> Title {
        Title {
            tmdb_id: "5".into(),
            kind: Kind::Tv,
            title: "Severance".into(),
            seasons: Some(seasons.iter().map(|(n, a, aired)| TitleSeason { number: *n, availability: *a, aired: *aired, air_date: None }).collect()),
            ..Title::default()
        }
    }

    #[test]
    fn you_finished_asks_from_seven_on_the_title_s_card_and_back_skips() {
        let mut p = finished(RatedTitle { id: "m".into(), kind: ItemKind::Movie, title: "Dune".into(), year: None });
        let s = shown(&p);
        assert_eq!((s.ask.as_deref(), s.title.as_str()), (Some("You finished"), "Dune"));
        assert_eq!(s.foot.iter().map(|f| f.0.as_str()).collect::<Vec<_>>(), ["OK rates it out of 10 for your picks", "Back skips"]);
        let Panel::Rate(r) = &p else { panic!() };
        assert_eq!((r.score, r.card.as_str(), r.finished), (7, "jf:m", true));
        p.key(Key::Left);
        assert_eq!(p.key(Key::Ok), Step::Done);
        assert_eq!(p.key(Key::Back), Step::Close);
    }

    #[test]
    fn rate_picks_one_to_ten_from_the_score_given_and_back_cancels() {
        let it = MediaItem { id: "m".into(), title: "Dune".into(), year: Some(2024), ..MediaItem::default() };
        let mut card = Card::of_item(&it, None);
        let Some(Panel::Rate(r)) = rate(&card) else { panic!() };
        assert_eq!((r.score, r.target.id.as_str(), r.target.kind), (7, "m", ItemKind::Movie));
        card.record = Some(Title { mine: Some(lumen_plugin_api::Mine::Score(9.0)), ..Title::default() });
        let mut p = rate(&card).unwrap();
        assert_eq!(p.key(Key::Right), Step::Stay);
        p.key(Key::Right);
        let Panel::Rate(r) = &p else { panic!() };
        assert_eq!(r.score, 10);
        for _ in 0..12 {
            p.key(Key::Left);
        }
        let Panel::Rate(r) = &p else { panic!() };
        assert_eq!(r.score, 1);
        assert_eq!(p.key(Key::Ok), Step::Done);
        assert_eq!(p.key(Key::Back), Step::Close);
    }

    #[test]
    fn an_episode_rates_its_series_and_a_catalog_title_its_tmdb_id() {
        let ep = MediaItem { id: "e".into(), kind: ItemKind::Episode, series_id: Some("s".into()), title: "Harbour".into(), ..MediaItem::default() };
        let r = rate_target(&Card::of_item(&ep, None)).unwrap();
        assert_eq!((r.id.as_str(), r.kind), ("s", ItemKind::Series));
        let r = rate_target(&Card::of_title(&series(&[]))).unwrap();
        assert_eq!((r.id.as_str(), r.kind), ("tmdb:tv:5", ItemKind::Series));
        assert!(rate_target(&pages::person_card(&lumen_plugin_api::Person::default())).is_none());
    }

    #[test]
    fn seasons_start_on_the_first_one_and_two_oks_never_ask_for_all() {
        let t = series(&[(1, Availability::Available, Some(true)), (2, Availability::None, Some(true)), (3, Availability::None, Some(false))]);
        let mut p = Panel::Seasons(Seasons::new(t.clone(), false));
        assert_eq!(p.key(Key::Ok), Step::Stay);
        assert_eq!(p.key(Key::Ok), Step::Stay);
        let Panel::Seasons(s) = &p else { panic!() };
        assert_eq!((s.open.clone(), s.picked.clone(), s.at), (vec![2, 3], vec![], 1));
        // Request with nothing ticked does nothing
        for _ in 0..5 {
            p.key(Key::Down);
        }
        assert_eq!(p.key(Key::Ok), Step::Stay);
        // every missing season, then Request (2)
        for _ in 0..5 {
            p.key(Key::Up);
        }
        p.key(Key::Ok);
        let Panel::Seasons(s) = &p else { panic!() };
        assert_eq!(s.picked, vec![2, 3]);
        p.key(Key::Down);
        p.key(Key::Down);
        p.key(Key::Down);
        assert_eq!(p.key(Key::Ok), Step::Done);
        // « + Missing seasons » leaves out the seasons not out yet
        assert_eq!(Seasons::new(t, true).open, vec![2]);
    }

    #[test]
    fn the_last_step_starts_on_the_catalogs_pick_unless_moved_and_ticks_right_now() {
        let offer = RequestOffer { qualities: vec![RequestQuality::Best, RequestQuality::P2160, RequestQuality::P1080], now: true };
        let facts = RequestFacts {
            levels: vec![LevelFacts { quality: RequestQuality::P1080, level: SourceLevel::Fast, seeders: Some(12), size: Some(4_200_000_000) }],
            pick: Some(RequestQuality::P1080),
            note: None,
        };
        let mut q = Quality::new(series(&[]), None, Some(offer.clone()));
        assert_eq!((q.at, q.facts.clone()), (0, Facts::Looking));
        assert_eq!(facts_text(&q.facts, RequestQuality::P1080).0, "Looking…");
        q.facts_came(Some(facts.clone()));
        assert_eq!(q.at, 2);
        assert_eq!(facts_text(&q.facts, RequestQuality::P1080).0, "Fast download · 12 sources · 4.2 GB");
        let mut p = Panel::Quality(q);
        p.key(Key::Down);
        assert_eq!(p.key(Key::Ok), Step::Stay, "Right now is ticked, not sent");
        p.key(Key::Up);
        assert_eq!(p.key(Key::Ok), Step::Done);
        let Panel::Quality(q) = &p else { panic!() };
        assert_eq!(q.options(), RequestOptions { quality: Some(RequestQuality::P1080), now: true });
        // moved first: the pick does not take the focus
        let mut q = Quality::new(series(&[]), None, Some(offer));
        let mut p = Panel::Quality(std::mem::replace(&mut q, Quality::new(series(&[]), None, None)));
        p.key(Key::Down);
        let Panel::Quality(q) = &mut p else { panic!() };
        q.facts_came(Some(facts));
        assert_eq!(q.at, 1);
        // without an offer: one Request row, nothing in the options
        let mut plain = Panel::Quality(Quality::new(series(&[]), None, None));
        plain.key(Key::Down);
        assert_eq!(plain.key(Key::Ok), Step::Done);
        let Panel::Quality(q) = &plain else { panic!() };
        assert_eq!(q.options(), RequestOptions::default());
    }

    #[test]
    fn a_form_picks_an_option_then_sends_and_a_choice_picks_its_row() {
        let spec = FormSpec {
            heading: "Report".into(),
            title: "Dune".into(),
            options: vec![FormOption { id: "a".into(), label: "A".into(), hint: None }, FormOption { id: "b".into(), label: "B".into(), hint: None }],
            placeholder: "…".into(),
            notes: vec![],
            send: Arc::new(|_, _, _| Ok(ActionResult::default())),
        };
        let mut p = Panel::Form(Form::new("x", spec));
        p.key(Key::Down);
        assert_eq!(p.key(Key::Ok), Step::Stay);
        let Panel::Form(f) = &p else { panic!() };
        assert_eq!((f.option.as_str(), f.at), ("b", 2));
        // OK on the line opens the keyboard (on its second row's first key, « q »); Back leaves the line as it was
        assert_eq!(p.key(Key::Ok), Step::Stay);
        p.key(Key::Ok);
        p.key(Key::Back);
        let Panel::Form(f) = &p else { panic!() };
        assert!(f.keyboard.is_none() && f.text.is_empty() && f.at == 2);
        // typed again: « q », Space, then Done keeps « q » and goes to Send
        p.key(Key::Ok);
        p.key(Key::Ok);
        let Panel::Form(f) = &mut p else { panic!() };
        f.keyboard.as_mut().unwrap().at = (4, 0);
        p.key(Key::Ok);
        p.key(Key::Right);
        p.key(Key::Right);
        p.key(Key::Right);
        assert_eq!(p.key(Key::Ok), Step::Stay);
        let Panel::Form(f) = &p else { panic!() };
        assert_eq!((f.text.as_str(), f.at, f.keyboard.is_none()), ("q", 3, true));
        assert_eq!(p.key(Key::Ok), Step::Done);
        let mut c = Panel::Choice(Choice { plugin: "x", spec: ChoiceSpec { title: "T".into(), note: None, rows: vec!["Now".into(), "Tonight".into()], pick: Arc::new(|_, _| Ok(ActionResult::default())) }, at: 0 });
        c.key(Key::Down);
        c.key(Key::Down);
        let Panel::Choice(x) = &c else { panic!() };
        assert_eq!(x.at, 1);
        assert_eq!(c.key(Key::Ok), Step::Done);
    }

    #[test]
    fn a_long_list_scrolls_to_keep_the_focus_in_view() {
        assert_eq!(first_shown(5, 4), 0);
        assert_eq!(first_shown(32, 0), 0);
        assert_eq!(first_shown(32, 10), 4);
        assert_eq!(first_shown(32, 31), 24);
        assert_eq!(size_text(700_000_000), "700 MB");
    }

    #[test]
    fn missing_seasons_are_out_and_not_here() {
        let mut c = Card::of_title(&series(&[]));
        assert!(!missing_seasons(&c));
        c.record = Some(series(&[(1, Availability::Available, Some(true)), (2, Availability::None, Some(false))]));
        assert!(!missing_seasons(&c));
        c.record = Some(series(&[(1, Availability::Available, Some(true)), (2, Availability::None, None)]));
        assert!(missing_seasons(&c));
    }
}
