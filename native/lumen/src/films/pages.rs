// Pages over the tabs (docs/plans/native-films.md, U4), as the web's Media.tsx « places »: a platform's, a person's, a genre's or a
// collection's titles, « More like this », a saga, a title's cast. A page opens from a tile on a row (a genre, a platform, a person), from
// the sheet's Cast button, from a plugin's action that answers with a page, or from `FilmsScreen::open_page` (Discover's tiles, lot U3).
//
// Pages stack: each one keeps the rows' focus of what it covers (`under`), so Back closes it and the focus is where it was. A page with films
// and series both offers All, Films and Series in place of the tabs (Left/Right there switch, as the tabs do). Its rows come from the plugin's
// catalog on its worker; while they load the page says Loading…, and a page that fails is closed with « … did not answer ».
//
// A plugin's page may carry one button for some of its titles (« Request the missing ones », its `PageAction`): the sheet shows it on the
// titles it `applies` to, before Cast.
use super::images::{Images, Kind as PictureKind};
use super::library::{shelves_of_rows, Card, Shelf};
use super::rows::{Grid, EDGE};
use crate::draw::{Draw, Style};
use crate::gfx::Tex;
use crate::i18n::{later, t};
use crate::layout::Layout;
use crate::plugins::{self, Hook, Outcome as Answer};
use crate::post;
use lumen_plugin_api::{Availability, Job, Kind, LoadPage, Page, PageAction, PageRef, Person, Tile};
use std::panic::{catch_unwind, AssertUnwindSafe};

pub const CAST: &str = later("Cast");
const LOGO_W: f32 = 260.0;
const LOGO_H: f32 = 64.0;

/// What a page with films and series both keeps in its rows
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Show {
    All,
    Films,
    Series,
}

pub const SHOWS: [Show; 3] = [Show::All, Show::Films, Show::Series];

impl Show {
    pub fn name(self) -> &'static str {
        match self {
            Show::All => t("All"),
            Show::Films => t("Films"),
            Show::Series => t("Series"),
        }
    }

    /// the web keeps only the catalog's titles of that kind (a library title or a tile has no kind there)
    fn keeps(self, card: &Card) -> bool {
        match self {
            Show::All => true,
            Show::Films => card.catalog.as_ref().is_some_and(|k| k.kind == Kind::Movie),
            Show::Series => card.catalog.as_ref().is_some_and(|k| k.kind == Kind::Tv),
        }
    }
}

/// A page over the tabs
pub struct Place {
    pub key: String,
    pub name: String,
    /// a platform's logo, drawn in the top left corner
    pub logo: Option<String>,
    /// a person's photo and a few lines on them (plugin API v2), drawn in the top left corner when there is no logo
    pub photo: Option<String>,
    pub about: Option<String>,
    /// none while it loads
    rows: Option<Vec<Shelf>>,
    /// the rows `show` keeps
    shown: Vec<Shelf>,
    pub show: Show,
    /// the plugin's button for some of the page's titles
    pub action: Option<PageAction>,
    /// the plugin the page and its button are from
    pub plugin: Option<&'static str>,
    /// the focus of the rows under it, given back when it closes
    under: Grid,
}

impl Place {
    /// a page with its rows now (`Some`), or Loading… until `came`
    pub fn new(key: impl Into<String>, name: impl Into<String>, rows: Option<Vec<Shelf>>, plugin: Option<&'static str>) -> Place {
        let mut p = Place { key: key.into(), name: name.into(), logo: None, photo: None, about: None, rows, shown: Vec::new(), show: Show::All, action: None, plugin, under: Grid::new() };
        p.refilter();
        p
    }

    pub fn loading(&self) -> bool {
        self.rows.is_none()
    }

    pub fn shelves(&self) -> &[Shelf] {
        &self.shown
    }

    /// films and series both: All, Films and Series are offered
    pub fn both(&self) -> bool {
        let has = |k: Kind| self.rows.iter().flatten().any(|sh| sh.cards.iter().any(|c| c.catalog.as_ref().is_some_and(|x| x.kind == k)));
        has(Kind::Movie) && has(Kind::Tv)
    }

    /// The plugin's page came: its rows, and its name, logo and button when it gives them
    pub fn came(&mut self, page: Page) {
        if !page.name.is_empty() {
            self.name = page.name;
        }
        if page.logo.is_some() {
            self.logo = page.logo;
        }
        if page.photo.is_some() {
            self.photo = page.photo;
        }
        self.about = page.about.filter(|a| !a.trim().is_empty());
        self.action = page.action;
        self.rows = Some(shelves_of_rows(&page.rows, ""));
        self.refilter();
    }

    fn refilter(&mut self) {
        let show = self.show;
        self.shown = self
            .rows
            .iter()
            .flatten()
            .map(|sh| Shelf { cards: sh.cards.iter().filter(|c| show.keeps(c)).cloned().collect(), ..sh.clone() })
            .filter(|sh| !sh.cards.is_empty())
            .collect();
    }

    /// Left/Right on the page's All, Films and Series; true when it switched
    pub fn switch(&mut self, right: bool) -> bool {
        if !self.both() {
            return false;
        }
        let at = SHOWS.iter().position(|s| *s == self.show).unwrap_or(0);
        let next = if right { (at + 1).min(SHOWS.len() - 1) } else { at.saturating_sub(1) };
        if SHOWS[next] == self.show {
            return false;
        }
        self.show = SHOWS[next];
        self.refilter();
        true
    }

    /// The page's button, when it is for this title (`applies` is the plugin's code: a panic says no)
    pub fn action_for(&self, card: &Card) -> Option<&PageAction> {
        let a = self.action.as_ref()?;
        let title = card.catalog.as_ref()?;
        catch_unwind(AssertUnwindSafe(|| (a.applies)(title))).unwrap_or(false).then_some(a)
    }

    /// A title was requested: it says so on this page
    pub fn mark_requested(&mut self, kind: Kind, tmdb: &str) {
        if let Some(rows) = self.rows.as_mut() {
            mark_requested(rows, kind, tmdb);
        }
        self.refilter();
    }
}

/// The pages open, the last one showing
#[derive(Default)]
pub struct Pages {
    list: Vec<Place>,
}

impl Pages {
    pub fn top(&self) -> Option<&Place> {
        self.list.last()
    }

    pub fn top_mut(&mut self) -> Option<&mut Place> {
        self.list.last_mut()
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    pub fn len(&self) -> usize {
        self.list.len()
    }

    pub fn find_mut(&mut self, key: &str) -> Option<&mut Place> {
        self.list.iter_mut().find(|p| p.key == key)
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut Place> {
        self.list.iter_mut()
    }

    /// Opens a page over what shows: `grid` (the focus of the rows under it) is kept in the page, and starts afresh for it. The same page
    /// already on top is left as it is (false).
    pub fn push(&mut self, mut place: Place, grid: &mut Grid) -> bool {
        if self.top().is_some_and(|p| p.key == place.key) {
            return false;
        }
        place.under = std::mem::take(grid);
        grid.settle(place.shelves());
        self.list.push(place);
        true
    }

    /// Closes the page on top and gives the rows under it their focus back; false when none is open.
    pub fn pop(&mut self, grid: &mut Grid) -> bool {
        let Some(place) = self.list.pop() else { return false };
        *grid = place.under;
        true
    }

    /// Closes a page wherever it is (one that failed to load): the page over it takes the focus it kept. True when it was on top.
    pub fn remove(&mut self, key: &str, grid: &mut Grid) -> bool {
        let Some(at) = self.list.iter().position(|p| p.key == key) else { return false };
        if at + 1 == self.list.len() {
            return self.pop(grid);
        }
        let gone = self.list.remove(at);
        self.list[at].under = gone.under;
        false
    }
}

/// A title was requested: every card of it on these rows says Requested
pub fn mark_requested(shelves: &mut [Shelf], kind: Kind, tmdb: &str) {
    for card in shelves.iter_mut().flat_map(|sh| sh.cards.iter_mut()) {
        mark_card(card, kind, tmdb);
    }
}

pub fn mark_card(card: &mut Card, kind: Kind, tmdb: &str) {
    for t in card.catalog.iter_mut().chain(card.record.iter_mut()) {
        if t.kind == kind && t.tmdb_id == tmdb && t.availability == Availability::None {
            t.availability = Availability::Requested;
            t.declined = false;
        }
    }
}

/// A person as a card: their photo, their name; OK opens their page
pub fn person_card(p: &Person) -> Card {
    let job = match p.job {
        Some(Job::Director) => ":director",
        Some(Job::Creator) => ":creator",
        None => "",
    };
    let key = format!("pp:{}{job}", p.id);
    let tile = Tile { key: key.clone(), name: p.name.clone(), image: p.photo_url.clone(), logo: false, page: PageRef::Person(p.clone()) };
    Card { key, title: p.name.clone(), poster: p.photo_url.clone(), tile: Some(tile), ..Card::default() }
}

/// The title's Cast page, from its catalog record (who made it, then the actors); none when the record lists nobody
pub fn cast_place(card: &Card) -> Option<Place> {
    let cast = card.record.as_ref().and_then(|r| r.cast.as_ref()).filter(|c| !c.is_empty())?;
    let shelf = Shelf { id: "cast".into(), label: CAST.into(), cards: cast.iter().map(person_card).collect() };
    Some(Place::new(format!("cast:{}", card.key), card.title.clone(), Some(vec![shelf]), None))
}

/// A page's key, so opening the same one twice does not stack it
pub fn key_of(page: &PageRef) -> String {
    match page {
        PageRef::Platform { id } => format!("pf:{id}"),
        PageRef::Person(p) => format!("pp:{}", p.id),
        PageRef::Tile { id } => format!("tl:{id}"),
    }
}

/// Where a page's rows come from
pub enum Source {
    /// the catalog's page (a platform, a person, a tile)
    Ref(PageRef),
    /// what a plugin's button answered, read on that plugin's worker
    Load(&'static str, LoadPage),
}

/// The plugin a catalog page comes from (the first active catalog), or none: no page can open
pub fn catalog_plugin() -> Option<&'static str> {
    plugins::registry()?.first(Hook::Catalog)
}

/// Reads a page on the plugin's worker and gives it to the open screen (`FilmsScreen::page_came`)
pub fn load(key: String, source: Source) {
    let Some(reg) = plugins::registry() else { return deliver(key, Err(t("No plugin gives a catalog").into())) };
    let then = |key: String| {
        move |outcome: Answer<Page>| {
            let read = match outcome {
                Answer::Done(page) => Ok(page),
                Answer::Refused(why) => Err(t(&why.message).to_string()),
                Answer::Failed(_) => Err(t("The plugin did not answer").to_string()),
            };
            deliver(key, read)
        }
    };
    match source {
        Source::Ref(page) => {
            if !reg.catalog("page", move |cat, cx| cat.page(cx, &page), then(key.clone())) {
                deliver(key, Err(t("No plugin gives a catalog").into()));
            }
        }
        Source::Load(plugin, read) => reg.call(plugin, "page", move |_, cx| read(cx), then(key)),
    }
}

fn deliver(key: String, read: Result<Page, String>) {
    post(move |app| {
        if let Some(f) = app.films.as_mut() {
            f.page_came(&key, read);
        }
        app.redraw = true;
    });
}

const TAB: Style = Style { px: 26, weight: "500", spacing_em: 0.0, feature: "", ink: [1.0, 1.0, 1.0], shadows: &[] };
const TAB_ON: Style = Style { weight: "600", ..TAB };
const TAB_FOCUSED: Style = Style { weight: "600", ink: [0.067, 0.067, 0.067], ..TAB };
const TAB_PAD: f32 = 30.0;
const TAB_H: f32 = 56.0;

/// The page's bar in place of the tabs: its name alone, or its name (when it has no logo) beside All, Films and Series
pub fn draw_tabs(d: &mut Draw, layout: &mut Layout, images: &mut Images<Tex>, place: &Place, focused: bool, top: f32) {
    let both = place.both();
    // (words, the one on, a name only shown)
    let mut parts: Vec<(String, bool, bool)> = Vec::new();
    if !both {
        parts.push((place.name.clone(), true, false));
    } else {
        if place.logo.is_none() {
            parts.push((place.name.clone(), false, true));
        }
        parts.extend(SHOWS.iter().map(|s| (s.name().to_string(), *s == place.show, false)));
    }
    let words: Vec<String> = parts.iter().map(|(w, _, _)| layout.fit(&d.fonts, w, &TAB_ON, 520.0)).collect();
    let widths: Vec<f32> = words.iter().map(|w| layout.width(&d.fonts, w, &TAB_ON) + 2.0 * TAB_PAD).collect();
    let total: f32 = widths.iter().sum::<f32>() + 12.0;
    let mut x = (crate::gfx::DESIGN_W - total) / 2.0;
    if place.logo.is_none() {
        draw_person(d, layout, images, place, top, x - 40.0);
    }
    d.fill(x, top, total, TAB_H + 12.0, (TAB_H + 12.0) / 2.0, [1.0, 1.0, 1.0, 0.1]);
    x += 6.0;
    for ((w, (_, on, name)), text) in widths.iter().zip(&parts).zip(&words) {
        let lit = *on && focused;
        let (scale, style) = if lit { (1.08, &TAB_FOCUSED) } else if *on { (1.0, &TAB_ON) } else { (1.0, &TAB) };
        let (bw, bh) = (w * scale, TAB_H * scale);
        let (bx, by) = (x - (bw - w) / 2.0, top + 6.0 - (bh - TAB_H) / 2.0);
        if lit {
            d.fill(bx, by, bw, bh, bh / 2.0, [1.0, 1.0, 1.0, 1.0]);
        } else if *on {
            d.fill(bx, by, bw, bh, bh / 2.0, [1.0, 1.0, 1.0, 0.22]);
        }
        if let Some(words) = d.text(text, style) {
            words.draw(d, x + (w - words.advance) / 2.0, top + 6.0 + 37.0, if *on || *name { 1.0 } else { 0.75 });
        }
        x += w;
    }
    if let Some(pic) = place.logo.as_deref().and_then(|url| images.get(url, PictureKind::Logo, LOGO_W, LOGO_H, 1.0)) {
        d.picture(pic, EDGE, top + 6.0 + (TAB_H - pic.h as f32) / 2.0, pic.w as f32, pic.h as f32, 1.0);
    }
}

const PHOTO_W: f32 = 64.0;
const PHOTO_H: f32 = 96.0;
const ABOUT: Style = Style { px: 20, weight: "500", spacing_em: 0.0, feature: "", ink: [0.85, 0.85, 0.87], shadows: &[] };

/// A person's photo in the top left corner, and the lines on them beside it up to `room_end` (the tabs' left edge)
fn draw_person(d: &mut Draw, layout: &mut Layout, images: &mut Images<Tex>, place: &Place, top: f32, room_end: f32) {
    let mut x = EDGE;
    if let Some(pic) = place.photo.as_deref().and_then(|url| images.get(url, PictureKind::Poster, PHOTO_W, PHOTO_H, 1.0)) {
        d.picture(pic, x, top, PHOTO_W, PHOTO_H, 1.0);
        x += PHOTO_W + 20.0;
    } else if place.photo.is_some() {
        d.fill(x, top, PHOTO_W, PHOTO_H, 6.0, [1.0, 1.0, 1.0, 0.08]);
        x += PHOTO_W + 20.0;
    }
    let width = (room_end - x).min(520.0);
    if let Some(about) = place.about.as_deref().filter(|_| width >= 240.0) {
        layout.draw_wrapped(d, about, &ABOUT, x, top + 22.0, 26.0, width, 3, 1.0);
    }
}

/// A page over the fixture's library, for the host shot `films page`: its catalog titles (films and series) and a button for those not
/// asked for yet
pub fn fixture(shelves: &[Shelf]) -> Place {
    use std::sync::Arc;
    let titles: Vec<Card> = shelves.iter().flat_map(|sh| sh.cards.iter()).filter(|c| c.catalog.is_some()).cloned().collect();
    let mut films: Vec<Card> = titles.iter().filter(|c| Show::Films.keeps(c)).cloned().collect();
    // a film nobody asked for, so the page has both kinds and its button shows
    films.push(Card::of_title(&lumen_plugin_api::Title {
        tmdb_id: "900".into(),
        kind: Kind::Movie,
        title: "Les Choses humaines".into(),
        year: Some(2021),
        overview: Some("Un fils de bonne famille est accusé de viol ; le procès retourne chaque version des faits.".into()),
        ..lumen_plugin_api::Title::default()
    }));
    let series: Vec<Card> = titles.iter().filter(|c| Show::Series.keeps(c)).cloned().collect();
    let rows = vec![Shelf { id: "series".into(), label: "Series".into(), cards: series }, Shelf { id: "films".into(), label: "Films".into(), cards: films }];
    let mut p = Place::new("pf:fixture", "Arte", Some(rows.into_iter().filter(|s| !s.cards.is_empty()).collect()), None);
    p.action = Some(PageAction {
        label: "📋 Request the missing ones".into(),
        applies: Arc::new(|t| t.availability == Availability::None),
        run: Arc::new(|_| Ok(lumen_plugin_api::ActionResult::default())),
    });
    p
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_plugin_api::{Row, Title};
    use std::sync::Arc;

    fn title(id: &str, kind: Kind) -> Title {
        Title { tmdb_id: id.into(), kind, title: id.into(), ..Title::default() }
    }

    fn page() -> Page {
        Page {
            name: "Villeneuve".into(),
            logo: None,
            photo: Some("http://cine.example/p.jpg".into()),
            about: Some("Réalisateur québécois.".into()),
            rows: vec![
                Row { id: "films".into(), label: "Films".into(), titles: Some(vec![title("1", Kind::Movie), title("2", Kind::Movie)]), tiles: None },
                Row { id: "series".into(), label: "Series".into(), titles: Some(vec![title("3", Kind::Tv)]), tiles: None },
            ],
            action: None,
        }
    }

    #[test]
    fn a_page_loads_then_switches_between_all_films_and_series() {
        let mut p = Place::new("pp:1", "Denis", None, Some("cine"));
        assert!(p.loading() && p.shelves().is_empty() && !p.both());
        p.came(page());
        assert_eq!(p.name, "Villeneuve");
        assert_eq!((p.photo.as_deref(), p.about.as_deref()), (Some("http://cine.example/p.jpg"), Some("Réalisateur québécois.")));
        assert!(!p.loading() && p.both());
        assert_eq!(p.shelves().len(), 2);
        assert!(!p.switch(false));
        assert!(p.switch(true));
        assert_eq!(p.show, Show::Films);
        assert_eq!(p.shelves().iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["films"]);
        assert!(p.switch(true));
        assert_eq!(p.shelves()[0].cards[0].key, "t:tv3");
        assert!(!p.switch(true));
        // a page of one kind has nothing to switch
        let mut one = Place::new("x", "x", Some(vec![]), None);
        assert!(!one.switch(true));
    }

    #[test]
    fn pages_stack_and_give_back_the_focus_under_them() {
        let mut grid = Grid::new();
        grid.row = 3;
        let mut pages = Pages::default();
        assert!(pages.push(Place::new("a", "A", None, None), &mut grid));
        assert_eq!(grid.row, 0);
        grid.row = 1;
        assert!(!pages.push(Place::new("a", "A", None, None), &mut grid), "the same page is not stacked twice");
        assert!(pages.push(Place::new("b", "B", None, None), &mut grid));
        // a page under the top one fails: the top one takes the focus it kept
        assert!(!pages.remove("a", &mut grid));
        assert_eq!(pages.len(), 1);
        assert!(pages.pop(&mut grid));
        assert_eq!(grid.row, 3);
        assert!(!pages.pop(&mut grid));
    }

    #[test]
    fn the_pages_button_is_on_the_titles_it_applies_to() {
        let mut p = Place::new("pg", "P", None, Some("cine"));
        let mut pg = page();
        pg.action = Some(PageAction { label: "Request the missing ones".into(), applies: Arc::new(|t| t.tmdb_id == "1"), run: Arc::new(|_| Ok(Default::default())) });
        p.came(pg);
        let cards = p.shelves()[0].cards.clone();
        assert!(p.action_for(&cards[0]).is_some());
        assert!(p.action_for(&cards[1]).is_none());
        // a panic in the plugin's test says no
        p.action.as_mut().unwrap().applies = Arc::new(|_| panic!("boom"));
        assert!(p.action_for(&cards[0]).is_none());
    }

    #[test]
    fn a_request_marks_the_title_on_every_page() {
        let mut p = Place::new("pg", "P", None, None);
        p.came(page());
        p.mark_requested(Kind::Movie, "2");
        let c = &p.shelves()[0].cards[1];
        assert_eq!(c.catalog.as_ref().unwrap().availability, Availability::Requested);
        // the same id as a series is another title
        p.mark_requested(Kind::Tv, "1");
        assert_eq!(p.shelves()[0].cards[0].catalog.as_ref().unwrap().availability, Availability::None);
    }

    #[test]
    fn a_cast_is_a_page_of_people_who_open_their_own() {
        let mut c = Card::of_title(&title("9", Kind::Movie));
        assert!(cast_place(&c).is_none());
        let mut rec = title("9", Kind::Movie);
        rec.cast = Some(vec![
            Person { id: "7".into(), name: "Denis Villeneuve".into(), job: Some(Job::Director), ..Person::default() },
            Person { id: "8".into(), name: "Zendaya".into(), character: Some("Chani".into()), ..Person::default() },
        ]);
        c.record = Some(rec);
        let p = cast_place(&c).unwrap();
        let people = &p.shelves()[0].cards;
        assert_eq!((people[0].key.as_str(), people[1].title.as_str()), ("pp:7:director", "Zendaya"));
        assert!(matches!(&people[1].tile.as_ref().unwrap().page, PageRef::Person(x) if x.id == "8"));
        assert_eq!(key_of(&people[1].tile.as_ref().unwrap().page), "pp:8");
    }
}
