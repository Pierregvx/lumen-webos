// Films & series: the library's items, the catalog's titles, rows, pages and actions (api.ts > Films & series). Lumen draws all of them;
// a field a plugin leaves empty is not drawn.

use crate::{Context, Result};
use std::fmt;
use std::sync::Arc;

// ---------- the library (Jellyfin's items) ----------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ItemKind {
    #[default]
    Movie,
    Series,
    Episode,
}

impl ItemKind {
    /// Jellyfin's word for it
    pub fn as_str(self) -> &'static str {
        match self {
            ItemKind::Movie => "Movie",
            ItemKind::Series => "Series",
            ItemKind::Episode => "Episode",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resolution {
    Uhd,
    Hd1080,
    Hd720,
    Sd,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DynamicRange {
    DolbyVision,
    Hdr,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sound {
    Atmos,
    DtsX,
    Surround71,
    Surround51,
}

/// What is here: its picture and sound (« 4K · Dolby Vision · Atmos · VF »)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MediaQuality {
    pub res: Resolution,
    pub range: Option<DynamicRange>,
    pub audio: Option<Sound>,
    /// a French track
    pub vf: bool,
    /// some episodes only
    pub partial: bool,
}

/// A library film, series or episode, with Jellyfin's ids (the web's `MediaItem`). Images are drawn from the `*_of` items with the Jellyfin
/// server Lumen is signed in to, or from a whole address (`poster_url`, `logo_url`).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct MediaItem {
    pub id: String,
    pub kind: ItemKind,
    pub title: String,
    /// an episode's "S2 E4 · Its title"
    pub subtitle: Option<String>,
    /// an episode's season, its number in it and its own name
    pub season: Option<u32>,
    pub episode: Option<u32>,
    pub name: Option<String>,
    pub year: Option<i32>,
    pub minutes: Option<u32>,
    pub genres: Vec<String>,
    pub rating: Option<f32>,
    pub overview: Option<String>,
    /// 0..1, for the Resume row
    pub progress: Option<f32>,
    /// watched to the end (a series: every episode)
    pub played: bool,
    /// when it was last watched (ISO)
    pub last_played: Option<String>,
    /// a series' episodes not watched yet
    pub unplayed: Option<u32>,
    /// where it stopped, in Jellyfin's ticks (10 000 000 a second)
    pub resume_ticks: Option<u64>,
    /// where to start (seconds), set only by a {"play"} launch
    pub start_at: Option<f64>,
    pub series_id: Option<String>,
    /// the file's path on the server
    pub path: Option<String>,
    pub tmdb_id: Option<String>,
    pub trailer_youtube_id: Option<String>,
    pub backdrop_of: Option<String>,
    pub thumb_of: Option<String>,
    pub primary_of: Option<String>,
    /// an episode's own picture (a still from it, not a poster)
    pub still_of: Option<String>,
    pub logo_of: Option<String>,
    /// a plugin's lettering for it, a whole address, drawn in place of Jellyfin's Logo
    pub logo_url: Option<String>,
    /// a plugin's poster, a whole address, drawn in place of Jellyfin's Primary
    pub poster_url: Option<String>,
    /// (v2) a plugin's large picture, a whole address, drawn in place of Jellyfin's Backdrop
    pub backdrop_url: Option<String>,
    /// (v2) a plugin's still of an episode, a whole address, drawn in place of Jellyfin's
    pub still_url: Option<String>,
    pub quality: Option<MediaQuality>,
    /// (v2) the plugin's own facts' line (« 2023 · 123 min · Drame »), drawn as it is in place of the one Lumen makes
    pub facts: Option<String>,
    /// (v2) the plugin's own line for `quality` (« 4K · Dolby Vision · Atmos · VF »)
    pub quality_line: Option<String>,
}

/// The library's rows as Lumen's own Jellyfin items.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct LibraryRows {
    pub resume: Vec<MediaItem>,
    pub latest: Vec<MediaItem>,
    pub movies: Vec<MediaItem>,
    pub series: Vec<MediaItem>,
    /// « Not watched yet », the latest added first; none: Lumen works it out from Jellyfin
    pub unwatched: Option<Vec<MediaItem>>,
    /// (v2) the Library tab's rows in the plugin's order, drawn in place of Lumen's own order (`LibrarySource::rows` still come after the
    /// first). The ids `resume`, `unwatched`, `latest`, `movies` and `series` are Lumen's rows (drawn with Lumen's words); any other is
    /// the plugin's (a genre), drawn with its label. None: Lumen's order of the fields above.
    pub rows: Option<Vec<ItemRow>>,
}

/// (v2) A labelled row of library items
#[derive(Clone, Debug, PartialEq, Default)]
pub struct ItemRow {
    pub id: String,
    pub label: String,
    pub items: Vec<MediaItem>,
    /// landscape cards where the screen can (Resume)
    pub wide: bool,
}

/// (v2) « Ce soir ? »'s moods: short (100 min or less, what is left of a title begun), light, intense (by the genres)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mood {
    Short,
    Light,
    Intense,
}

impl Mood {
    /// the word Ciné Pierro's contract uses
    pub fn as_str(self) -> &'static str {
        match self {
            Mood::Short => "short",
            Mood::Light => "light",
            Mood::Intense => "intense",
        }
    }
}

pub trait LibrarySource: Send + Sync {
    fn read(&self, cx: &Context) -> Result<LibraryRows>;
    /// « Ce soir ? » (the remote's Disney+ button): a few titles to watch now, drawn afresh at each call, that fit `mood` when one is
    /// chosen (v2). `None`: not offered.
    fn tonight(&self, _cx: &Context, _mood: Option<Mood>) -> Option<Result<Vec<MediaItem>>> {
        None
    }
    /// rows of titles under Resume in the Library tab (« Your series coming back »); a failure leaves them out
    fn rows(&self, _cx: &Context) -> Result<Vec<Row>> {
        Ok(Vec::new())
    }
}

// ---------- the catalog's titles ----------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Kind {
    #[default]
    Movie,
    Tv,
}

impl Kind {
    /// TMDB's word for it
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Movie => "movie",
            Kind::Tv => "tv",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Availability {
    #[default]
    None,
    Requested,
    Downloading,
    Available,
}

/// this person's score: given, or skipped
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mine {
    Score(f32),
    Skipped,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct TitleSeason {
    pub number: u32,
    pub availability: Availability,
    /// known only with `air_date`
    pub aired: Option<bool>,
    pub air_date: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Job {
    Director,
    Creator,
}

/// A person in the cast. `id` opens their page; `reference` is a plugin's own reference to it.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Person {
    pub id: String,
    pub reference: Option<String>,
    pub name: String,
    pub character: Option<String>,
    /// 2:3, as a poster
    pub photo_url: Option<String>,
    pub job: Option<Job>,
}

/// A site a score comes from: its name (« Letterboxd ») and its mark on a poster (« Lb »)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Site {
    pub name: String,
    pub mark: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ComingState {
    Downloading,
    Waiting,
    Upcoming,
    Missing,
}

/// The episode after the last one here (a continuing series)
#[derive(Clone, Debug, PartialEq)]
pub struct Coming {
    pub season: u32,
    pub number: u32,
    pub name: Option<String>,
    /// YYYY-MM-DD
    pub air_date: Option<String>,
    pub state: ComingState,
    pub percent: Option<f32>,
    /// ISO, when the off-peak hours hold it
    pub resumes_at: Option<String>,
}

/// A title of the catalog (the web's `SeerrTitle`): in the library or not.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Title {
    pub tmdb_id: String,
    pub kind: Kind,
    pub title: String,
    pub year: Option<i32>,
    pub overview: Option<String>,
    pub rating: Option<f32>,
    pub poster_url: Option<String>,
    pub backdrop_url: Option<String>,
    pub availability: Availability,
    /// how far the download is, 0..100, while downloading
    pub percent: Option<f32>,
    pub seasons: Option<Vec<TitleSeason>>,
    /// seasons with a request on them, whatever its state
    pub asked_seasons: Option<Vec<u32>>,
    pub trailer_youtube_id: Option<String>,
    /// who made it, then the main actors in billing order (the full record only)
    pub cast: Option<Vec<Person>>,
    // ----- from a plugin's catalog -----
    pub mine: Option<Mine>,
    /// where `mine` comes from when it was not given here (« ★ 7 Lb »)
    pub mine_from: Option<Site>,
    /// watched on that site without a score there: its name
    pub seen_on: Option<String>,
    /// in this person's « À voir plus tard »
    pub later: Option<bool>,
    /// hidden from this person's Discover
    pub hidden: Option<bool>,
    /// its release date (YYYY-MM-DD) when not out yet
    pub release: Option<String>,
    /// For you's line on why
    pub reason: Option<String>,
    /// this person's request was declined (it can be asked again)
    pub declined: bool,
    /// this person's own request, waiting for the administrator
    pub pending_approval: bool,
    /// the poster's word in place of « Requested » (« Not out », « In cinemas »), in English for `t()`
    pub note: Option<String>,
    /// a library title's Jellyfin id
    pub jellyfin_id: Option<String>,
    pub minutes: Option<u32>,
    /// the title's lettering (a PNG with no background), a whole address
    pub logo_url: Option<String>,
    pub quality: Option<MediaQuality>,
    /// a continuing library series' next episode
    pub coming: Option<Coming>,
    // ----- (v2) ready-made lines, drawn as they are in place of the ones Lumen makes from the fields -----
    /// « 2023 · 123 min · Drame »
    pub facts: Option<String>,
    /// « 4K · Dolby Vision · Atmos · VF »
    pub quality_line: Option<String>,
    /// « IMDb 7,9 · 91 % · Letterboxd 4,1/5 », in place of `CatalogSource::scores`' marks
    pub scores_line: Option<String>,
    /// « 3 Oscars · Palme d'or »
    pub awards_line: Option<String>,
}

/// A title as a plugin sees it: what Lumen knows of the focused title.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct TitleRef {
    pub kind: Kind,
    pub title: String,
    pub year: Option<i32>,
    pub tmdb_id: Option<String>,
    /// the library's film or series (an episode: its series)
    pub jellyfin_id: Option<String>,
    /// the library's film or episode playing on that button (Play)
    pub file_id: Option<String>,
    /// in the library, all of it or some seasons
    pub here: bool,
    /// the catalog's record of it, once read
    pub details: Option<Title>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RatedTitle {
    pub id: String,
    /// Movie or Series
    pub kind: ItemKind,
    pub title: String,
    pub year: Option<i32>,
}

// ---------- rows, tiles, pages ----------

/// A row of posters (titles) or of tiles (a genre, a platform: OK opens a page)
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Row {
    pub id: String,
    pub label: String,
    pub titles: Option<Vec<Title>>,
    pub tiles: Option<Vec<Tile>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tile {
    pub key: String,
    pub name: String,
    pub image: Option<String>,
    /// the picture is a logo, drawn whole
    pub logo: bool,
    pub page: PageRef,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PageRef {
    Platform { id: String },
    Person(Person),
    Tile { id: String },
}

/// A page over the tabs: rows, and optionally one button for some of its titles (« Request the missing ones »)
#[derive(Clone, Debug, Default)]
pub struct Page {
    pub name: String,
    pub logo: Option<String>,
    /// (v2) a person's photo (2:3), a whole address
    pub photo: Option<String>,
    /// (v2) a few lines on a person (or on what the page is)
    pub about: Option<String>,
    pub rows: Vec<Row>,
    pub action: Option<PageAction>,
}

pub type Applies = Arc<dyn Fn(&Title) -> bool + Send + Sync>;

#[derive(Clone)]
pub struct PageAction {
    pub label: String,
    /// which of the page's titles it is for (called on the draw thread: no waiting)
    pub applies: Applies,
    pub run: Run,
}

impl fmt::Debug for PageAction {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "PageAction({:?})", self.label)
    }
}

/// A score from another site: its short name and its value out of `of` (5, 10 or 100)
#[derive(Clone, Debug, PartialEq)]
pub struct Score {
    pub label: String,
    pub value: f32,
    pub of: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Ok,
    Busy,
    Asked,
    None,
}

/// A chip under a title's facts (a season's state)
#[derive(Clone, Debug, PartialEq)]
pub struct Chip {
    pub text: String,
    pub tone: Option<Tone>,
}

// ---------- the catalog ----------

/// A part of Discover, as it comes
#[derive(Clone, Debug, PartialEq)]
pub enum Discovered {
    Rows(Vec<Row>),
    /// the day's picks; none: none today
    ForYou(Option<Vec<Title>>),
}

/// the picture a request is made in: the best that comes, or a resolution
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RequestQuality {
    Best,
    P2160,
    P1080,
    P720,
}

/// What a request carries besides its seasons; `now`: downloaded at once rather than in the off-peak hours
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct RequestOptions {
    pub quality: Option<RequestQuality>,
    pub now: bool,
}

/// the request panel's choices, in order, and whether « Right now » is offered
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RequestOffer {
    pub qualities: Vec<RequestQuality>,
    pub now: bool,
}

/// how a picture can be had: fast, fine, slow (few sources) or not found for now
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceLevel {
    Fast,
    Ok,
    Slow,
    None,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LevelFacts {
    pub quality: RequestQuality,
    pub level: SourceLevel,
    pub seeders: Option<u32>,
    pub size: Option<u64>,
}

/// each picture's sources (a missing one: not known); `pick`, the one the panel starts on; `note`, a line on why
#[derive(Clone, Debug, PartialEq, Default)]
pub struct RequestFacts {
    pub levels: Vec<LevelFacts>,
    pub pick: Option<RequestQuality>,
    pub note: Option<String>,
}

/// a request's answer: made, or a message to show
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Requested {
    Done,
    Said(String),
}

pub trait CatalogSource: Send + Sync {
    /// Discover's parts, in order, as they come (`out` may be called several times). `Err`: the server did not answer.
    fn discover(&self, cx: &Context, out: &mut dyn FnMut(Discovered)) -> Result<()>;
    /// titles not in the library matching `text`
    fn search(&self, cx: &Context, text: &str) -> Result<Vec<Title>>;
    /// the full record: cast, seasons, the person's score, `later`, `release`
    fn title(&self, cx: &Context, t: &TitleRef) -> Result<Title>;
    /// chips under the title (a series' seasons), once its record is read
    fn chips(&self, _cx: &Context, _t: &TitleRef, _record: &Title) -> Result<Vec<Chip>> {
        Ok(Vec::new())
    }
    /// the scores from other sites, once its record is read (three at most are drawn)
    fn scores(&self, _cx: &Context, _t: &TitleRef, _record: &Title) -> Result<Vec<Score>> {
        Ok(Vec::new())
    }
    fn page(&self, cx: &Context, page: &PageRef) -> Result<Page>;
    /// Discover's row of platforms
    fn platforms(&self, cx: &Context) -> Result<Vec<Tile>>;
    fn request(&self, cx: &Context, t: &Title, seasons: Option<&[u32]>, options: RequestOptions) -> Result<Requested>;
    /// what the request panel offers before a request is sent; none: the panel only confirms. Draw thread: no waiting.
    fn request_offer(&self, _cx: &Context, _t: &Title) -> Option<RequestOffer> {
        None
    }
    /// what each picture can expect, drawn in the panel as it comes; it may take a few seconds
    fn request_facts(&self, _cx: &Context, _t: &Title, _seasons: Option<&[u32]>) -> Result<Option<RequestFacts>> {
        Ok(None)
    }
    /// the person's requests not in the library yet (the home screen's row)
    fn requests_mine(&self, cx: &Context) -> Result<Vec<Title>>;
}

// ---------- actions ----------

pub type Run = Arc<dyn Fn(&Context) -> Result<ActionResult> + Send + Sync>;
pub type LoadPage = Arc<dyn Fn(&Context) -> Result<Page> + Send + Sync>;
pub type SendForm = Arc<dyn Fn(&Context, &str, &str) -> Result<ActionResult> + Send + Sync>;
pub type Pick = Arc<dyn Fn(&Context, usize) -> Result<ActionResult> + Send + Sync>;

/// A button on a title; `run` is called on a worker.
#[derive(Clone)]
pub struct TitleAction {
    pub id: String,
    pub label: String,
    pub run: Run,
}

impl fmt::Debug for TitleAction {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "TitleAction({}: {:?})", self.id, self.label)
    }
}

/// What Lumen does after an action: say something, open a page, a form or a short list, or read the title again.
#[derive(Clone, Default)]
pub struct ActionResult {
    pub toast: Option<String>,
    pub error: Option<String>,
    /// a page to open, read on a worker
    pub page: Option<LoadPage>,
    pub form: Option<FormSpec>,
    pub choice: Option<ChoiceSpec>,
    /// read the title's record again (a button's label changes)
    pub reload: bool,
}

impl ActionResult {
    pub fn toast(text: impl Into<String>) -> ActionResult {
        ActionResult { toast: Some(text.into()), ..ActionResult::default() }
    }
    pub fn error(text: impl Into<String>) -> ActionResult {
        ActionResult { error: Some(text.into()), ..ActionResult::default() }
    }
}

impl fmt::Debug for ActionResult {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.debug_struct("ActionResult")
            .field("toast", &self.toast)
            .field("error", &self.error)
            .field("page", &self.page.is_some())
            .field("form", &self.form)
            .field("choice", &self.choice)
            .field("reload", &self.reload)
            .finish()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FormOption {
    pub id: String,
    pub label: String,
    pub hint: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoteTone {
    Ok,
    Busy,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FormNote {
    pub text: String,
    pub tone: Option<NoteTone>,
}

/// A form over the screen: one of a few options, a line of text (the TV's keyboard), Send; notes under it. `send(option id, text)`.
#[derive(Clone)]
pub struct FormSpec {
    pub heading: String,
    pub title: String,
    pub options: Vec<FormOption>,
    pub placeholder: String,
    pub notes: Vec<FormNote>,
    pub send: SendForm,
}

impl fmt::Debug for FormSpec {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "FormSpec({:?}, {} options)", self.heading, self.options.len())
    }
}

/// A short list over the screen; `pick(row)`.
#[derive(Clone)]
pub struct ChoiceSpec {
    pub title: String,
    pub note: Option<String>,
    pub rows: Vec<String>,
    pub pick: Pick,
}

impl fmt::Debug for ChoiceSpec {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "ChoiceSpec({:?}, {:?})", self.title, self.rows)
    }
}
