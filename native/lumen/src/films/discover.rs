// The Discover tab (docs/plans/native-films.md, U3), as the web's Media.tsx builds it from a plugin's catalog: For you (the day's picks,
// each with its reason line, which the sheet draws), the person's own list (« later ») under it, the catalog's first row, the platforms,
// then its other rows. The platforms are not first because only the first row reaches the title's buttons on the web; For you arriving
// moves every row down one, and the focus with it.
//
// The catalog streams its parts (`CatalogSource::discover` calls back with `Discovered::Rows` and `ForYou`), so rows show as they come:
// each part is posted to the draw thread on its own. A row coming again with an id already shown replaces it in place (a plugin may send
// every row each time, as the web's onRows does, or only the new ones). The platforms are a second call (`platforms`).
//
// A tile (a platform, a collection, a genre) opens its page: that is lot U4 (`open_tile` is its hook). Without a catalog plugin, the tab
// says so: Seerr is not ported (plan, Jellyfin and Seerr).
use super::images::{Images, Kind as PictureKind};
use super::library::{shelves_of_rows, Card, Shelf};
use super::rows::{Grid, FOCUS_SCALE, POSTER_H, POSTER_W};
use crate::draw::{Draw, Style};
use crate::gfx::Tex;
use crate::i18n::{later, t, ts};
use crate::layout::Layout;
use lumen_plugin_api::{Discovered, Row, Tile};

pub const FOR_YOU: &str = later("For you");
pub const PLATFORMS: &str = later("Platforms");
/// the person's own list, kept under For you (the web's `lead`)
const LATER_ID: &str = "later";
/// a plugin's rows' ids on this tab
const PREFIX: &str = "disc:";

const NAME: Style = Style { px: 24, weight: "700", spacing_em: 0.0, feature: "", ink: [1.0, 1.0, 1.0], shadows: &[] };
const CARD: [f32; 4] = [0.18, 0.2, 0.29, 1.0];

/// Where the tab is
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum State {
    /// not asked yet (the tab was never opened, or a host shot)
    #[default]
    Idle,
    Loading,
    /// no plugin gives a catalog
    NoCatalog,
    /// the catalog failed before any row came
    NotAnswering,
    Done,
}

/// A part of the tab, made into cards on the plugin's worker and posted to the draw thread
#[derive(Clone, Debug, PartialEq)]
pub enum Part {
    Rows(Vec<Shelf>),
    /// None: no picks today
    ForYou(Option<Shelf>),
    Platforms(Option<Shelf>),
    /// the discover call ended; false: it failed
    Ended(bool),
}

impl Part {
    /// a catalog part as cards
    pub fn of(d: Discovered) -> Part {
        match d {
            Discovered::Rows(rows) => Part::Rows(shelves_of_rows(&rows, PREFIX)),
            Discovered::ForYou(titles) => Part::ForYou(titles.filter(|l| !l.is_empty()).map(|l| Shelf {
                id: "foryou".into(),
                label: FOR_YOU.into(),
                cards: l.iter().map(Card::of_title).collect(),
            })),
        }
    }

    pub fn platforms(tiles: &[Tile]) -> Part {
        let row = Row { id: "platforms".into(), label: PLATFORMS.into(), titles: None, tiles: Some(tiles.to_vec()) };
        Part::Platforms(shelves_of_rows(&[row], "").into_iter().next())
    }
}

#[derive(Default)]
pub struct Discover {
    state: State,
    /// which load the parts belong to: a part of an older load (the screen closed and opened again) is dropped
    asked: u32,
    rows: Vec<Shelf>,
    for_you: Option<Shelf>,
    platforms: Option<Shelf>,
    shelves: Vec<Shelf>,
}

impl Discover {
    #[allow(dead_code)] // tests
    pub fn state(&self) -> State {
        self.state
    }

    /// the tab's rows, in the order drawn
    pub fn shelves(&self) -> &[Shelf] {
        &self.shelves
    }

    /// The tab was opened: the catalog is asked once (again after a failure, with OK)
    pub fn open(&mut self, live: bool) {
        if !live || !matches!(self.state, State::Idle | State::NotAnswering) {
            return;
        }
        self.asked = self.asked.wrapping_add(1);
        self.state = if load(self.asked) { State::Loading } else { State::NoCatalog };
    }

    /// a part from load `asked`
    pub fn came(&mut self, asked: u32, part: Part) {
        if asked == self.asked {
            self.apply(part);
        }
    }

    pub fn apply(&mut self, part: Part) {
        match part {
            Part::Rows(list) => {
                for sh in list {
                    match self.rows.iter_mut().find(|r| r.id == sh.id) {
                        Some(r) => *r = sh,
                        None => self.rows.push(sh),
                    }
                }
            }
            Part::ForYou(row) => self.for_you = row,
            Part::Platforms(row) => self.platforms = row,
            Part::Ended(ok) => {
                self.state = if ok || !self.rows.is_empty() || self.for_you.is_some() { State::Done } else { State::NotAnswering };
            }
        }
        self.shelves = order(self.for_you.as_ref(), &self.rows, self.platforms.as_ref());
    }

    /// what the tab says when it has no rows, and whether OK tries again
    pub fn empty_text(&self) -> (String, bool) {
        match self.state {
            State::Idle | State::Loading => (t("Loading…").into(), false),
            State::NoCatalog => (t("Turn on a catalog plugin in Settings > Plugins").into(), false),
            State::NotAnswering => (t("{name} is not answering").replace("{name}", &catalog_name()), true),
            State::Done => (t("Nothing found").into(), false),
        }
    }

    /// OK under « … is not answering »: ask again
    pub fn retry(&mut self, live: bool) -> bool {
        if self.state != State::NotAnswering {
            return false;
        }
        self.open(live);
        true
    }
}

/// For you, the person's list, the first row, the platforms, then the other rows (the web's order)
pub fn order(for_you: Option<&Shelf>, rows: &[Shelf], platforms: Option<&Shelf>) -> Vec<Shelf> {
    let later_id = format!("{PREFIX}{LATER_ID}");
    let lead = rows.iter().filter(|r| r.id == later_id);
    let mut rest = rows.iter().filter(|r| r.id != later_id);
    let first = rest.next();
    for_you.into_iter().chain(lead).chain(first).chain(platforms).chain(rest).filter(|s| !s.cards.is_empty()).cloned().collect()
}

/// The focus stays on the row it was on when rows come above it (For you arriving moves it down one)
pub fn keep_focus(grid: &mut Grid, was_on: Option<&str>, shelves: &[Shelf]) {
    if let Some(at) = was_on.and_then(|id| shelves.iter().position(|s| s.id == id)) {
        grid.row = at;
    }
    grid.settle(shelves);
}

/// the catalog plugin's name, for « Ciné Pierro is not answering »
fn catalog_name() -> String {
    let reg = crate::plugins::registry();
    let id = reg.and_then(|r| r.first(crate::plugins::Hook::Catalog));
    reg.zip(id).and_then(|(r, id)| r.list().into_iter().find(|p| p.id == id).map(|p| p.name.to_string())).unwrap_or_else(|| t("The plugin").into())
}

/// Asks the first catalog for Discover's parts and its platforms, on its worker; each part is posted as it comes. False: no catalog.
fn load(asked: u32) -> bool {
    let Some(reg) = crate::plugins::registry() else { return false };
    fn send(asked: u32, part: Part) {
        crate::post(move |app| {
            if let Some(f) = app.films.as_mut() {
                f.discover_came(asked, part);
            }
            app.redraw = true;
        });
    }
    let started = reg.catalog(
        "discover",
        move |cat, cx| cat.discover(cx, &mut |d| send(asked, Part::of(d))),
        move |outcome| {
            if let crate::plugins::Outcome::Failed(why) | crate::plugins::Outcome::Refused(lumen_plugin_api::PluginError { message: why, .. }) = &outcome {
                crate::note!("films: discover: {why}");
            }
            send(asked, Part::Ended(matches!(outcome, crate::plugins::Outcome::Done(_))));
        },
    );
    if started {
        reg.catalog("platforms", |cat, cx| cat.platforms(cx), move |outcome| send(asked, Part::platforms(&outcome.ok().unwrap_or_default())));
    }
    started
}

/// TODO(U4): a tile's page (a platform's, a collection's, a genre's) opens over the tabs with lot U4's pages.rs; until then it says so.
pub fn open_tile(tile: &Tile) {
    crate::note!("films: tile {} asks for its page (U4)", tile.key);
    crate::toast(ts("%s is not built yet", &tile.name), false);
}

/// Draws a tile where a poster goes: a logo whole on a card (a platform), else its picture filling the card with the name along its foot,
/// or the name alone. `focus` 0..1 grows it, as a poster.
pub fn draw_tile(d: &mut Draw, layout: &mut Layout, images: &mut Images<Tex>, card: &Card, x: f32, y: f32, focus: f32) {
    let Some(tile) = card.tile.as_ref() else { return };
    let scale = 1.0 + (FOCUS_SCALE - 1.0) * focus;
    let (w, h) = (POSTER_W * scale, POSTER_H * scale);
    let (x, y) = (x - (w - POSTER_W) / 2.0, y - (h - POSTER_H) / 2.0);
    if focus > 0.0 {
        d.fill(x - 4.0, y - 4.0, w + 8.0, h + 8.0, 20.0, [1.0, 1.0, 1.0, focus]);
    }
    d.fill(x, y, w, h, 16.0, CARD);
    let name = |d: &mut Draw, layout: &mut Layout, baseline: f32| {
        let line = layout.fit(&d.fonts, &tile.name, &NAME, w - 24.0);
        if let Some(text) = d.text(&line, &NAME) {
            text.draw(d, x + (w - text.advance) / 2.0, baseline, 1.0);
        }
    };
    match tile.image.as_deref() {
        Some(url) if tile.logo => {
            let (bw, bh) = (POSTER_W - 40.0, POSTER_H * 0.4);
            match images.get(url, PictureKind::Logo, bw, bh, FOCUS_SCALE) {
                Some(pic) => {
                    let fit = (bw * scale / pic.w.max(1) as f32).min(bh * scale / pic.h.max(1) as f32).min(scale);
                    let (pw, ph) = (pic.w as f32 * fit, pic.h as f32 * fit);
                    d.picture(pic, x + (w - pw) / 2.0, y + (h - ph) / 2.0, pw, ph, 1.0);
                }
                None => name(d, layout, y + h / 2.0 + 8.0),
            }
        }
        Some(url) => {
            if let Some(pic) = images.get(url, PictureKind::Poster, POSTER_W, POSTER_H, FOCUS_SCALE) {
                d.picture(pic, x, y, w, h, 1.0);
            }
            d.fill(x, y + h - 56.0, w, 56.0, 0.0, [0.02, 0.027, 0.059, 0.72]);
            name(d, layout, y + h - 20.0);
        }
        None => name(d, layout, y + h / 2.0 + 8.0),
    }
}

// ---------- the fixture (host shots) ----------

/// fixtures/films/discover.json: a catalog's parts as they would come (`forYou`, `rows`, `platforms`), with pictures as files next to it
pub fn fixture(dir: &str) -> Discover {
    let mut out = Discover::default();
    let Ok(text) = std::fs::read_to_string(format!("{dir}/discover.json")) else { return out };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else { return out };
    let file = |v: &serde_json::Value, name: &str| v[name].as_str().map(|f| if f.contains("://") { f.to_string() } else { format!("{dir}/{f}") });
    let s = |v: &serde_json::Value, name: &str| v[name].as_str().map(str::to_string);
    let title = |v: &serde_json::Value| lumen_plugin_api::Title {
        tmdb_id: s(v, "tmdb").unwrap_or_default(),
        kind: if v["kind"] == "tv" { lumen_plugin_api::Kind::Tv } else { lumen_plugin_api::Kind::Movie },
        title: s(v, "title").unwrap_or_default(),
        year: v["year"].as_i64().map(|y| y as i32),
        overview: s(v, "overview"),
        rating: v["rating"].as_f64().map(|r| r as f32),
        poster_url: file(v, "poster"),
        backdrop_url: file(v, "backdrop"),
        logo_url: file(v, "logo"),
        reason: s(v, "reason"),
        release: s(v, "release"),
        minutes: v["minutes"].as_u64().map(|m| m as u32),
        availability: match v["availability"].as_str() {
            Some("available") => lumen_plugin_api::Availability::Available,
            Some("requested") => lumen_plugin_api::Availability::Requested,
            _ => lumen_plugin_api::Availability::None,
        },
        ..Default::default()
    };
    let tile = |v: &serde_json::Value| Tile {
        key: s(v, "key").unwrap_or_default(),
        name: s(v, "name").unwrap_or_default(),
        image: file(v, "image"),
        logo: v["logo"].as_bool().unwrap_or(false),
        page: lumen_plugin_api::PageRef::Tile { id: s(v, "key").unwrap_or_default() },
    };
    let list = |v: &serde_json::Value| v.as_array().cloned().unwrap_or_default();
    let for_you: Vec<_> = list(&v["forYou"]).iter().map(title).collect();
    out.apply(Part::of(Discovered::ForYou(Some(for_you))));
    let rows: Vec<Row> = list(&v["rows"])
        .iter()
        .map(|r| Row {
            id: s(r, "id").unwrap_or_default(),
            label: s(r, "label").unwrap_or_default(),
            titles: r["titles"].as_array().map(|l| l.iter().map(title).collect()),
            tiles: r["tiles"].as_array().map(|l| l.iter().map(tile).collect()),
        })
        .collect();
    out.apply(Part::of(Discovered::Rows(rows)));
    out.apply(Part::platforms(&list(&v["platforms"]).iter().map(tile).collect::<Vec<_>>()));
    out.apply(Part::Ended(true));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_plugin_api::testing::FakeHost;
    use lumen_plugin_api::{CatalogSource, Context, Page, PageRef, RequestOptions, Requested, Result, Title, TitleRef};

    fn title(id: &str) -> Title {
        Title { tmdb_id: id.into(), title: id.into(), reason: Some(format!("because {id}")), ..Title::default() }
    }

    fn row(id: &str, n: usize) -> Row {
        Row { id: id.into(), label: id.into(), titles: Some((0..n).map(|k| title(&format!("{id}{k}"))).collect()), tiles: None }
    }

    fn tile(key: &str) -> Tile {
        Tile { key: key.into(), name: key.into(), image: None, logo: true, page: PageRef::Platform { id: key.into() } }
    }

    /// A catalog that streams Discover in three calls, as Ciné Pierro does: its rows, For you, then one more row
    struct Streaming;

    impl CatalogSource for Streaming {
        fn discover(&self, _cx: &Context, out: &mut dyn FnMut(Discovered)) -> Result<()> {
            out(Discovered::Rows(vec![row("trending", 3), row("later", 2)]));
            out(Discovered::ForYou(Some(vec![title("pick")])));
            out(Discovered::Rows(vec![row("collections", 1), row("trending", 4)]));
            Ok(())
        }
        fn search(&self, _: &Context, _: &str) -> Result<Vec<Title>> {
            Ok(vec![])
        }
        fn title(&self, _: &Context, _: &TitleRef) -> Result<Title> {
            Ok(Title::default())
        }
        fn page(&self, _: &Context, _: &PageRef) -> Result<Page> {
            Ok(Page::default())
        }
        fn platforms(&self, _: &Context) -> Result<Vec<Tile>> {
            Ok(vec![tile("netflix"), tile("arte")])
        }
        fn request(&self, _: &Context, _: &Title, _: Option<&[u32]>, _: RequestOptions) -> Result<Requested> {
            Ok(Requested::Done)
        }
        fn requests_mine(&self, _: &Context) -> Result<Vec<Title>> {
            Ok(vec![])
        }
    }

    fn ids(d: &Discover) -> Vec<String> {
        d.shelves().iter().map(|s| s.id.clone()).collect()
    }

    #[test]
    fn rows_show_as_they_stream_in_the_webs_order() {
        let host = FakeHost::new();
        let cx = host.context("cine");
        let mut d = Discover::default();
        let mut seen = Vec::new();
        Streaming
            .discover(&cx, &mut |part| {
                d.apply(Part::of(part));
                seen.push(ids(&d));
            })
            .unwrap();
        // the person's list leads, before the first row
        assert_eq!(seen[0], ["disc:later", "disc:trending"]);
        // For you comes on top
        assert_eq!(seen[1], ["foryou", "disc:later", "disc:trending"]);
        // a row sent again is replaced in place, a new one goes after
        assert_eq!(seen[2], ["foryou", "disc:later", "disc:trending", "disc:collections"]);
        assert_eq!(d.shelves()[2].cards.len(), 4);
        d.apply(Part::platforms(&Streaming.platforms(&cx).unwrap()));
        assert_eq!(ids(&d), ["foryou", "disc:later", "disc:trending", "platforms", "disc:collections"]);
        assert_eq!(d.shelves()[3].label, PLATFORMS);
        assert!(d.shelves()[3].cards.iter().all(|c| c.tile.is_some()));
        d.apply(Part::Ended(true));
        assert_eq!(d.state(), State::Done);
    }

    #[test]
    fn for_you_keeps_its_reason_line_for_the_sheet() {
        let Part::ForYou(Some(sh)) = Part::of(Discovered::ForYou(Some(vec![title("x")]))) else { panic!() };
        assert_eq!(sh.label, FOR_YOU);
        let lines = super::super::sheet::lines(&sh.cards[0], super::super::sheet::Now { hour: 20, minute: 0, twenty_four: true }, false);
        assert_eq!(lines.reason.as_deref(), Some("because x"));
        // no picks today: no row
        assert_eq!(Part::of(Discovered::ForYou(None)), Part::ForYou(None));
        assert_eq!(Part::of(Discovered::ForYou(Some(vec![]))), Part::ForYou(None));
    }

    #[test]
    fn a_catalog_that_fails_before_any_row_can_be_asked_again() {
        let mut d = Discover::default();
        d.apply(Part::Ended(false));
        assert_eq!(d.state(), State::NotAnswering);
        assert!(d.empty_text().1);
        // rows that came before the failure stay
        let mut d = Discover::default();
        d.apply(Part::of(Discovered::Rows(vec![row("a", 1)])));
        d.apply(Part::Ended(false));
        assert_eq!(d.state(), State::Done);
        assert_eq!(Discover::default().empty_text(), ("Loading…".to_string(), false));
    }

    #[test]
    fn a_part_of_an_older_load_is_dropped() {
        let mut d = Discover { asked: 2, ..Discover::default() };
        d.came(1, Part::of(Discovered::Rows(vec![row("old", 1)])));
        assert!(d.shelves().is_empty());
        d.came(2, Part::of(Discovered::Rows(vec![row("new", 1)])));
        assert_eq!(ids(&d), ["disc:new"]);
    }

    #[test]
    fn the_focus_stays_on_its_row_when_for_you_comes_above() {
        let mut d = Discover::default();
        d.apply(Part::of(Discovered::Rows(vec![row("a", 2), row("b", 2)])));
        let mut g = Grid::new();
        g.up_down(d.shelves(), true, 0);
        assert_eq!(g.row, 1);
        let was = d.shelves()[g.row].id.clone();
        d.apply(Part::of(Discovered::ForYou(Some(vec![title("p")]))));
        keep_focus(&mut g, Some(&was), d.shelves());
        assert_eq!(d.shelves()[g.row].id, "disc:b");
    }

    #[test]
    fn the_fixture_reads() {
        let d = fixture(concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/films"));
        assert_eq!(d.shelves().first().map(|s| s.id.as_str()), Some("foryou"));
        assert!(d.shelves().iter().any(|s| s.id == "platforms"));
    }
}
