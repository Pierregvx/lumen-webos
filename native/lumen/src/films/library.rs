// The Library tab's rows (docs/plans/native-films.md, U1), as the web's Media.tsx loadLibrary reads them: the first plugin that gives a
// library is read first (its rows, then its own labelled rows such as « Tes séries reviennent »); when it fails, or none is on, Lumen
// reads Jellyfin itself (jellyfin.rs). « Not watched yet » comes from Jellyfin when the plugin leaves it out.
//
// The order on screen: Resume, the plugin's own rows, Not watched yet, Recently added, Films, Series. An empty row is left out. A plugin
// that gives its library as labelled rows (`LibraryRows::rows`, plugin API v2) has its own order, its `rows()` still after Resume.
//
// A row's titles become `Card`s here, on the worker: the pictures' addresses are made once, with the Jellyfin sign-in, so the draw
// thread only reads them.
use crate::i18n::later;
use crate::jellyfin::{self, Picture};
use lumen_plugin_api::{
    Availability, Chip, ItemKind, Jellyfin, Kind, LibraryRows, LibrarySource, MediaItem, MediaQuality, Mine, PluginError, Row, Score, Tile, Title,
};

pub const RESUME: &str = later("Resume");
pub const UNWATCHED: &str = later("Not watched yet");
pub const LATEST: &str = later("Recently added");
pub const MOVIES: &str = later("Films");
pub const SERIES: &str = later("Series");

/// A title on a row: from the library (`item`), from a plugin's catalog (`catalog`), or a tile that opens a page (`tile`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Card {
    /// unique on its row: `jf:<id>`, `t:<movie|tv><tmdb id>`, `tl:<key>`
    pub key: String,
    pub title: String,
    pub poster: Option<String>,
    pub backdrop: Option<String>,
    pub logo: Option<String>,
    pub item: Option<MediaItem>,
    pub catalog: Option<Title>,
    pub tile: Option<Tile>,
    /// the catalog's record, once read (the sheet's facts take it over the row's)
    pub record: Option<Title>,
    pub scores: Vec<Score>,
    pub chips: Vec<Chip>,
}

impl Card {
    pub fn of_item(it: &MediaItem, j: Option<&Jellyfin>) -> Card {
        let picture = |p: Picture| j.and_then(|j| jellyfin::picture_url(j, it, p, 0, 0));
        Card {
            key: format!("jf:{}", it.id),
            title: it.title.clone(),
            // a plugin's whole addresses first (its server sizes and signs them: `picture_headers`), else Jellyfin's
            poster: it.poster_url.clone().or_else(|| picture(Picture::Poster)),
            backdrop: it.backdrop_url.clone().or_else(|| picture(Picture::Backdrop)).or_else(|| {
                if it.kind == ItemKind::Episode {
                    it.still_url.clone().or_else(|| picture(Picture::Still))
                } else {
                    None
                }
            }),
            logo: it.logo_url.clone().or_else(|| picture(Picture::Logo)),
            item: Some(it.clone()),
            ..Card::default()
        }
    }

    pub fn of_title(t: &Title) -> Card {
        Card {
            key: format!("t:{}{}", t.kind.as_str(), t.tmdb_id),
            title: t.title.clone(),
            poster: t.poster_url.clone(),
            backdrop: t.backdrop_url.clone(),
            logo: t.logo_url.clone(),
            catalog: Some(t.clone()),
            ..Card::default()
        }
    }

    pub fn of_tile(x: &Tile) -> Card {
        Card { key: format!("tl:{}", x.key), title: x.name.clone(), poster: x.image.clone(), backdrop: if x.logo { None } else { x.image.clone() }, tile: Some(x.clone()), ..Card::default() }
    }

    /// the catalog's record when read, else the row's title
    pub fn known(&self) -> Option<&Title> {
        self.record.as_ref().or(self.catalog.as_ref())
    }

    pub fn year(&self) -> Option<i32> {
        self.item.as_ref().and_then(|i| i.year).or_else(|| self.known().and_then(|t| t.year))
    }

    pub fn minutes(&self) -> Option<u32> {
        self.item.as_ref().and_then(|i| i.minutes).or_else(|| self.known().and_then(|t| t.minutes))
    }

    pub fn overview(&self) -> Option<&str> {
        self.item.as_ref().and_then(|i| i.overview.as_deref()).or_else(|| self.known().and_then(|t| t.overview.as_deref())).filter(|s| !s.trim().is_empty())
    }

    pub fn quality(&self) -> Option<MediaQuality> {
        self.item.as_ref().and_then(|i| i.quality).or_else(|| self.known().and_then(|t| t.quality))
    }

    /// the plugin's own facts' line (plugin API v2): the record's, the item's, the row's title's
    pub fn facts_line(&self) -> Option<&str> {
        let record = self.record.as_ref().and_then(|t| t.facts.as_deref());
        let item = self.item.as_ref().and_then(|i| i.facts.as_deref());
        let row = self.catalog.as_ref().and_then(|t| t.facts.as_deref());
        [record, item, row].into_iter().flatten().find(|s| !s.trim().is_empty())
    }

    /// the plugin's own « 4K · Dolby Vision · Atmos · VF »
    pub fn quality_text(&self) -> Option<&str> {
        self.item.as_ref().and_then(|i| i.quality_line.as_deref()).or_else(|| self.known().and_then(|t| t.quality_line.as_deref())).filter(|s| !s.trim().is_empty())
    }

    /// the plugin's own scores' line
    pub fn scores_line(&self) -> Option<&str> {
        self.known().and_then(|t| t.scores_line.as_deref()).filter(|s| !s.trim().is_empty())
    }

    /// the plugin's « 3 Oscars · Palme d'or »
    pub fn awards_line(&self) -> Option<&str> {
        self.known().and_then(|t| t.awards_line.as_deref()).filter(|s| !s.trim().is_empty())
    }

    /// how far through, for a title begun and not finished
    pub fn progress(&self) -> Option<f32> {
        let it = self.item.as_ref()?;
        it.progress.filter(|p| *p > 0.0 && !it.played)
    }

    /// this person's score, 1..10, when given
    pub fn mine(&self) -> Option<f32> {
        match self.known().and_then(|t| t.mine) {
            Some(Mine::Score(s)) => Some(s),
            _ => None,
        }
    }

    /// a title not out yet: its date
    pub fn release(&self) -> Option<&str> {
        self.known().and_then(|t| t.release.as_deref())
    }

    /// the library's film, series or episode, or the catalog's title once it is in the library
    pub fn here(&self) -> bool {
        self.item.is_some() || self.known().is_some_and(|t| t.availability == Availability::Available)
    }
}

/// A row of the tab: its id, its label (an English key for Lumen's own, the plugin's own words for its rows) and its titles.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shelf {
    pub id: String,
    pub label: String,
    pub cards: Vec<Card>,
}

/// A plugin's rows (titles or tiles) as shelves, their ids kept apart from Lumen's.
pub fn shelves_of_rows(rows: &[Row], prefix: &str) -> Vec<Shelf> {
    rows.iter()
        .map(|r| Shelf {
            id: format!("{prefix}{}", r.id),
            label: r.label.clone(),
            cards: match (&r.tiles, &r.titles) {
                (Some(tiles), _) => tiles.iter().map(Card::of_tile).collect(),
                (None, Some(titles)) => titles.iter().map(Card::of_title).collect(),
                _ => Vec::new(),
            },
        })
        .filter(|s| !s.cards.is_empty())
        .collect()
}

/// Lumen's words for its own rows' ids
fn own_label(id: &str) -> Option<&'static str> {
    Some(match id {
        "resume" => RESUME,
        "unwatched" => UNWATCHED,
        "latest" => LATEST,
        "movies" => MOVIES,
        "series" => SERIES,
        _ => return None,
    })
}

/// The Library tab in order: Resume, the plugin's rows, Not watched yet, Recently added, Films, Series; empty rows left out. A plugin
/// that gives its own labelled rows (plugin API v2) has them in its order, with its `extra` rows after Resume.
pub fn shelves(rows: &LibraryRows, extra: &[Row], j: Option<&Jellyfin>) -> Vec<Shelf> {
    let of = |id: &str, label: &str, items: &[MediaItem]| Shelf { id: id.into(), label: label.into(), cards: items.iter().map(|it| Card::of_item(it, j)).collect() };
    if let Some(given) = rows.rows.as_ref().filter(|r| r.iter().any(|row| !row.items.is_empty())) {
        let mut all: Vec<Shelf> = given.iter().map(|r| of(&r.id, own_label(&r.id).unwrap_or(&r.label), &r.items)).filter(|s| !s.cards.is_empty()).collect();
        let at = all.iter().position(|s| s.id == "resume").map_or(0, |i| i + 1);
        all.splice(at..at, shelves_of_rows(extra, "lib:"));
        return all;
    }
    let mut all = vec![of("resume", RESUME, &rows.resume)];
    all.extend(shelves_of_rows(extra, "lib:"));
    all.push(of("unwatched", UNWATCHED, rows.unwatched.as_deref().unwrap_or(&[])));
    all.push(of("latest", LATEST, &rows.latest));
    all.push(of("movies", MOVIES, &rows.movies));
    all.push(of("series", SERIES, &rows.series));
    all.retain(|s| !s.cards.is_empty());
    all
}

/// Why the tab has no rows
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Missing {
    /// no Jellyfin sign-in, and no plugin library
    SignIn,
    /// neither the plugin nor Jellyfin answered
    NotAnswering,
}

/// What was read, and from where.
#[derive(Clone, Debug, PartialEq)]
pub struct Read {
    pub rows: LibraryRows,
    pub extra: Vec<Row>,
    /// "plugin" or "jellyfin"
    pub from: &'static str,
}

/// The order of the reads: the plugin's library when it answers (with Jellyfin's « Not watched yet » when it gives none), else Jellyfin's
/// own; the plugin's own rows are kept either way. `plugin`: none when no plugin gives a library.
pub fn read_with(
    plugin: Option<(Result<LibraryRows, PluginError>, Vec<Row>)>,
    core: &dyn Fn() -> Result<LibraryRows, PluginError>,
    core_unwatched: &dyn Fn() -> Option<Vec<MediaItem>>,
) -> Result<Read, Missing> {
    let (from_plugin, extra) = match plugin {
        Some((rows, extra)) => (Some(rows), extra),
        None => (None, Vec::new()),
    };
    if let Some(Ok(mut rows)) = from_plugin {
        if rows.unwatched.is_none() && rows.rows.is_none() {
            rows.unwatched = core_unwatched();
        }
        return Ok(Read { rows, extra, from: "plugin" });
    }
    match core() {
        Ok(rows) => Ok(Read { rows, extra, from: "jellyfin" }),
        Err(why) if why.code.as_deref() == Some("sign-in") && extra.is_empty() => Err(Missing::SignIn),
        Err(_) if !extra.is_empty() => Ok(Read { rows: LibraryRows::default(), extra, from: "plugin" }),
        Err(_) => Err(Missing::NotAnswering),
    }
}

/// Reads the library on a worker (the plugin's, else a thread of its own) and gives `then` the shelves, on that worker.
pub fn load(then: impl FnOnce(Result<Vec<Shelf>, Missing>) + Send + 'static) {
    let finish = move |plugin: Option<(Result<LibraryRows, PluginError>, Vec<Row>)>| {
        let cx = jellyfin::context();
        let core = || jellyfin::library(&cx);
        let unwatched = || jellyfin::unwatched(&cx).ok();
        let read = read_with(plugin, &core, &unwatched);
        if let Ok(r) = &read {
            crate::note!("films: library from {}, {} rows of the plugin's", r.from, r.extra.len());
        }
        let j = jellyfin::sign_in();
        then(read.map(|r| shelves(&r.rows, &r.extra, j.as_ref())));
    };
    let registry = crate::plugins::registry().filter(|r| r.first(crate::plugins::Hook::Library).is_some());
    let Some(registry) = registry else {
        std::thread::spawn(move || finish(None));
        return;
    };
    registry.library(
        "library",
        |src: &dyn LibrarySource, cx| {
            let rows = src.read(cx);
            let extra = src.rows(cx).unwrap_or_default();
            Ok((rows, extra))
        },
        move |outcome| {
            use crate::plugins::Outcome;
            let plugin = match outcome {
                Outcome::Done(v) => v,
                Outcome::Refused(why) => (Err(why), Vec::new()),
                Outcome::Failed(why) => (Err(PluginError::new(why)), Vec::new()),
            };
            // Jellyfin is read off the plugin's worker and the watchdog's thread
            std::thread::spawn(move || finish(Some(plugin)));
        },
    );
}

// ---------- the fixture library (host shots and TV-less runs) ----------

/// The library in fixtures/films/library.json: the same rows, with pictures as files next to it.
pub fn fixture(dir: &str) -> Vec<Shelf> {
    let Ok(text) = std::fs::read_to_string(format!("{dir}/library.json")) else { return Vec::new() };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else { return Vec::new() };
    let file = |v: &serde_json::Value, name: &str| v[name].as_str().map(|f| format!("{dir}/{f}"));
    let s = |v: &serde_json::Value, name: &str| v[name].as_str().map(str::to_string);
    let quality = |q: &serde_json::Value| -> Option<MediaQuality> {
        use lumen_plugin_api::{DynamicRange, Resolution, Sound};
        let res = match q["res"].as_str()? {
            "4K" => Resolution::Uhd,
            "1080p" => Resolution::Hd1080,
            "720p" => Resolution::Hd720,
            _ => Resolution::Sd,
        };
        let range = match q["range"].as_str() {
            Some("dv") => Some(DynamicRange::DolbyVision),
            Some("hdr") => Some(DynamicRange::Hdr),
            _ => None,
        };
        let audio = match q["audio"].as_str() {
            Some("atmos") => Some(Sound::Atmos),
            Some("dtsx") => Some(Sound::DtsX),
            Some("7.1") => Some(Sound::Surround71),
            Some("5.1") => Some(Sound::Surround51),
            _ => None,
        };
        Some(MediaQuality { res, range, audio, vf: q["vf"].as_bool().unwrap_or(false), partial: q["partial"].as_bool().unwrap_or(false) })
    };
    let card = |v: &serde_json::Value| -> Card {
        let scores = v["scores"].as_array().map(|l| l.iter().map(|x| Score { label: s(x, "label").unwrap_or_default(), value: x["value"].as_f64().unwrap_or(0.0) as f32, of: x["of"].as_u64().unwrap_or(10) as u8 }).collect()).unwrap_or_default();
        let chips = v["chips"].as_array().map(|l| l.iter().filter_map(|x| x.as_str()).map(|t| Chip { text: t.into(), tone: None }).collect()).unwrap_or_default();
        let mut card = if v["tmdb"].is_string() {
            let t = Title {
                tmdb_id: s(v, "tmdb").unwrap_or_default(),
                kind: if v["kind"] == "tv" { Kind::Tv } else { Kind::Movie },
                title: s(v, "title").unwrap_or_default(),
                year: v["year"].as_i64().map(|y| y as i32),
                overview: s(v, "overview"),
                poster_url: file(v, "poster"),
                backdrop_url: file(v, "backdrop"),
                logo_url: file(v, "logo"),
                availability: match v["availability"].as_str() {
                    Some("available") => Availability::Available,
                    Some("requested") => Availability::Requested,
                    Some("downloading") => Availability::Downloading,
                    _ => Availability::None,
                },
                percent: v["percent"].as_f64().map(|p| p as f32),
                mine: v["mine"].as_f64().map(|m| Mine::Score(m as f32)),
                release: s(v, "release"),
                reason: s(v, "reason"),
                minutes: v["minutes"].as_u64().map(|m| m as u32),
                quality: quality(&v["quality"]),
                trailer_youtube_id: s(v, "trailer"),
                jellyfin_id: s(v, "jellyfin"),
                ..Title::default()
            };
            Card::of_title(&t)
        } else {
            let it = MediaItem {
                id: s(v, "id").unwrap_or_default(),
                kind: match v["kind"].as_str() {
                    Some("series") => ItemKind::Series,
                    Some("episode") => ItemKind::Episode,
                    _ => ItemKind::Movie,
                },
                title: s(v, "title").unwrap_or_default(),
                subtitle: s(v, "subtitle"),
                year: v["year"].as_i64().map(|y| y as i32),
                minutes: v["minutes"].as_u64().map(|m| m as u32),
                genres: v["genres"].as_array().map(|g| g.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default(),
                rating: v["rating"].as_f64().map(|r| r as f32),
                overview: s(v, "overview"),
                progress: v["progress"].as_f64().map(|p| p as f32),
                resume_ticks: v["ticks"].as_u64(),
                trailer_youtube_id: s(v, "trailer"),
                poster_url: file(v, "poster"),
                logo_url: file(v, "logo"),
                quality: quality(&v["quality"]),
                ..MediaItem::default()
            };
            let mut card = Card::of_item(&it, None);
            card.backdrop = file(v, "backdrop");
            card
        };
        card.scores = scores;
        card.chips = chips;
        card
    };
    v["shelves"]
        .as_array()
        .map(|l| {
            l.iter()
                .map(|sh| Shelf { id: s(sh, "id").unwrap_or_default(), label: s(sh, "label").unwrap_or_default(), cards: sh["cards"].as_array().map(|c| c.iter().map(card).collect()).unwrap_or_default() })
                .filter(|sh| !sh.cards.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_plugin_api::ItemRow;
    use std::cell::Cell;

    fn item(id: &str, title: &str) -> MediaItem {
        MediaItem { id: id.into(), title: title.into(), ..MediaItem::default() }
    }

    fn rows(tag: &str) -> LibraryRows {
        LibraryRows {
            resume: vec![item(&format!("{tag}r"), "R")],
            latest: vec![item(&format!("{tag}l"), "L")],
            movies: vec![item(&format!("{tag}m"), "M")],
            series: vec![item(&format!("{tag}s"), "S")],
            unwatched: None,
            rows: None,
        }
    }

    fn coming_back() -> Row {
        let t = Title { tmdb_id: "1399".into(), kind: Kind::Tv, title: "Une série".into(), ..Title::default() };
        Row { id: "coming".into(), label: "Tes séries reviennent".into(), titles: Some(vec![t]), tiles: None }
    }

    #[test]
    fn the_plugin_is_read_first_and_jellyfin_only_gives_not_watched_yet() {
        let core_read = Cell::new(0);
        let core = || {
            core_read.set(core_read.get() + 1);
            Ok(rows("jf"))
        };
        let unwatched = || Some(vec![item("jfu", "U")]);
        let read = read_with(Some((Ok(rows("pl")), vec![coming_back()])), &core, &unwatched).unwrap();
        assert_eq!((read.from, core_read.get()), ("plugin", 0));
        assert_eq!(read.rows.resume[0].id, "plr");
        assert_eq!(read.rows.unwatched.as_ref().unwrap()[0].id, "jfu");
        // a plugin that gives its own « Not watched yet » keeps it
        let mut own = rows("pl");
        own.unwatched = Some(vec![item("plu", "U")]);
        let read = read_with(Some((Ok(own), vec![])), &core, &|| panic!("not read")).unwrap();
        assert_eq!(read.rows.unwatched.unwrap()[0].id, "plu");
    }

    #[test]
    fn a_failing_plugin_falls_back_to_jellyfin_and_keeps_its_own_rows() {
        let core = || Ok(rows("jf"));
        let read = read_with(Some((Err(PluginError::new("off")), vec![coming_back()])), &core, &|| None).unwrap();
        assert_eq!(read.from, "jellyfin");
        assert_eq!(read.rows.movies[0].id, "jfm");
        assert_eq!(read.extra.len(), 1);
        // no plugin at all: Jellyfin
        assert_eq!(read_with(None, &core, &|| None).unwrap().from, "jellyfin");
    }

    #[test]
    fn nothing_read_says_why() {
        let signed_out = || Err(PluginError::with_code("sign-in", "Not signed in"));
        let off = || Err(PluginError::new("no answer"));
        assert_eq!(read_with(None, &signed_out, &|| None), Err(Missing::SignIn));
        assert_eq!(read_with(Some((Err(PluginError::new("x")), vec![])), &off, &|| None), Err(Missing::NotAnswering));
        // the plugin's own rows still show when both libraries fail
        let read = read_with(Some((Err(PluginError::new("x")), vec![coming_back()])), &off, &|| None).unwrap();
        assert_eq!(shelves(&read.rows, &read.extra, None).len(), 1);
    }

    #[test]
    fn the_rows_come_in_the_library_order_and_empty_ones_are_left_out() {
        let mut r = rows("x");
        r.unwatched = Some(vec![item("u", "U")]);
        r.series.clear();
        let ids: Vec<String> = shelves(&r, &[coming_back()], None).into_iter().map(|s| s.id).collect();
        assert_eq!(ids, ["resume", "lib:coming", "unwatched", "latest", "movies"]);
    }

    #[test]
    fn a_plugins_own_rows_keep_its_order_with_its_extra_rows_after_resume() {
        let mut r = rows("x");
        r.rows = Some(vec![
            ItemRow { id: "resume".into(), label: "En cours".into(), items: vec![item("r", "R")], wide: true },
            ItemRow { id: "latest".into(), label: "Ajoutés récemment".into(), items: vec![item("l", "L")], wide: false },
            ItemRow { id: "empty".into(), label: "Rien".into(), items: vec![], wide: false },
            ItemRow { id: "genre:Drame".into(), label: "Drame".into(), items: vec![item("d", "D")], wide: false },
        ]);
        let got: Vec<(String, String)> = shelves(&r, &[coming_back()], None).into_iter().map(|s| (s.id, s.label)).collect();
        let want = [("resume", RESUME), ("lib:coming", "Tes séries reviennent"), ("latest", LATEST), ("genre:Drame", "Drame")];
        assert_eq!(got, want.map(|(a, b)| (a.to_string(), b.to_string())));
        // with its own rows, Jellyfin's « Not watched yet » is not read
        let read = read_with(Some((Ok(r), vec![])), &|| panic!("not read"), &|| panic!("not read")).unwrap();
        assert_eq!(read.rows.unwatched, None);
    }

    #[test]
    fn a_plugins_whole_picture_addresses_win_over_jellyfins() {
        let j = Jellyfin { url: "http://jellyfin.example:8096".into(), ..Jellyfin::default() };
        let it = MediaItem {
            id: "e".into(),
            kind: ItemKind::Episode,
            primary_of: Some("s".into()),
            poster_url: Some("http://cine.example/api/tv/v1/img/jf/s/primary".into()),
            still_url: Some("http://cine.example/api/tv/v1/img/jf/e/primary".into()),
            ..MediaItem::default()
        };
        let card = Card::of_item(&it, Some(&j));
        assert_eq!(card.poster.as_deref(), Some("http://cine.example/api/tv/v1/img/jf/s/primary"));
        assert_eq!(card.backdrop.as_deref(), Some("http://cine.example/api/tv/v1/img/jf/e/primary"));
    }

    #[test]
    fn a_library_card_asks_jellyfin_for_its_pictures_and_a_catalog_card_keeps_the_plugins() {
        let j = Jellyfin { url: "http://jellyfin.example:8096".into(), user_id: "u".into(), token: "t".into(), device_id: "d".into(), device: String::new() };
        let it = MediaItem { id: "abc".into(), title: "Film".into(), primary_of: Some("abc".into()), backdrop_of: Some("abc".into()), progress: Some(0.4), ..MediaItem::default() };
        let card = Card::of_item(&it, Some(&j));
        assert!(card.poster.as_deref().unwrap().starts_with("http://jellyfin.example:8096/Items/abc/Images/Primary"));
        assert!(card.backdrop.as_deref().unwrap().contains("/Images/Backdrop"));
        assert_eq!((card.logo.clone(), card.progress(), card.here()), (None, Some(0.4), true));
        let t = Title { tmdb_id: "1".into(), title: "T".into(), poster_url: Some("http://cine.example/p.jpg".into()), mine: Some(Mine::Score(8.0)), ..Title::default() };
        let card = Card::of_title(&t);
        assert_eq!((card.key.as_str(), card.poster.as_deref(), card.mine(), card.here()), ("t:movie1", Some("http://cine.example/p.jpg"), Some(8.0), false));
    }

    #[test]
    fn the_fixture_library_reads() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/films");
        let all = fixture(dir);
        assert!(all.len() >= 4, "{} rows", all.len());
        assert_eq!(all[0].id, "resume");
        assert!(all.iter().all(|s| !s.cards.is_empty()));
    }
}
