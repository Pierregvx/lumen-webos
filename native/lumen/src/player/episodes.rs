//! The series' episodes over the picture, as the web player's episode list (app/src/screens/Player.tsx `player-eps`): the season pills,
//! then a strip of cards with the still, « 3. Name », the minutes and watched or in progress. It opens on the season and the episode
//! playing; Left/Right move along the row in focus, Up/Down go between the pills and the cards, OK plays the card (the pills: go down to
//! the cards), Back closes it. The list is read from Jellyfin for each episode (so what was watched shows). Lot P3 of
//! docs/plans/native-films.md.

use super::next::Segments;
use crate::draw::{Draw, Style};
use crate::gfx::{Tex, DESIGN_H, DESIGN_W};
use crate::home::Key;
use crate::i18n::{t, tn};

/// One episode of the series, as the list shows it.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Episode {
    pub id: String,
    pub season: u32,
    pub number: Option<u32>,
    /// its own name
    pub name: String,
    /// "S2 E4 · Its name", for the bar's title and the next-episode card
    pub label: String,
    pub minutes: Option<u32>,
    pub played: bool,
    /// 0..1
    pub progress: Option<f32>,
    /// the still's address (sized when it is drawn)
    pub still: Option<String>,
}

/// What Lumen knows around the title playing: its series' episodes, in order (seasons in order, specials left out), and its segments.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct About {
    /// the series' name; empty for a film
    pub series: String,
    /// the series' id, rated when its last episode is watched to the end (lot P4); none for a film
    pub series_id: Option<String>,
    pub episodes: Vec<Episode>,
    pub segments: Segments,
    /// the episode after this one when the list does not say (a plugin's `Play::next`, plugin API v2)
    pub next_up: Option<Episode>,
}

impl About {
    /// the seasons, in order
    pub fn seasons(&self) -> Vec<u32> {
        let mut out: Vec<u32> = Vec::new();
        for e in &self.episodes {
            if !out.contains(&e.season) {
                out.push(e.season);
            }
        }
        out
    }

    pub fn in_season(&self, season: u32) -> Vec<&Episode> {
        self.episodes.iter().filter(|e| e.season == season).collect()
    }

    /// the episode after this one in the list (into the next season), none after the last (lib/player.ts episodeAfter)
    pub fn after(&self, id: &str) -> Option<&Episode> {
        match self.episodes.iter().position(|e| e.id == id) {
            Some(at) => self.episodes.get(at + 1),
            None => self.next_up.as_ref().filter(|e| e.id != id),
        }
    }

    pub fn find(&self, id: &str) -> Option<&Episode> {
        self.episodes.iter().find(|e| e.id == id)
    }

    /// the Episodes button shows with a season and more than one episode
    pub fn has_list(&self) -> bool {
        self.episodes.len() > 1
    }

    /// the bar's title for an episode: "Series · S1 E3 · Name"
    pub fn title_of(&self, e: &Episode) -> String {
        if self.series.is_empty() {
            e.label.clone()
        } else {
            format!("{} · {}", self.series, e.label)
        }
    }
}

/// cards across the screen, and how far from the left the focused one may sit before the strip scrolls
pub const SHOWN: usize = 4;
const COL: usize = 1;

fn first_for(at: usize, count: usize) -> usize {
    at.saturating_sub(COL).min(count.saturating_sub(SHOWN))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    Seasons,
    Episodes,
}

/// Where the focus is in the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Picker {
    pub row: Row,
    pub season: u32,
    pub at: usize,
    pub first: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Did {
    Nothing,
    Close,
    /// play this episode (by id)
    Play(String),
}

impl Picker {
    /// opened on the season and the episode playing
    pub fn open(about: &About, playing: &str) -> Picker {
        let seasons = about.seasons();
        let season = about.find(playing).map(|e| e.season).or(seasons.first().copied()).unwrap_or(0);
        let list = about.in_season(season);
        let at = list.iter().position(|e| e.id == playing).unwrap_or(0);
        Picker { row: Row::Episodes, season, at, first: first_for(at, list.len()) }
    }

    pub fn key(&mut self, about: &About, key: Key) -> Did {
        let seasons = about.seasons();
        let count = about.in_season(self.season).len();
        match key {
            Key::Back => return Did::Close,
            Key::Up | Key::Down if seasons.len() > 1 => self.row = if key == Key::Up { Row::Seasons } else { Row::Episodes },
            Key::Left | Key::Right => {
                let step = |i: usize, last: usize| if key == Key::Right { (i + 1).min(last) } else { i.saturating_sub(1) };
                match self.row {
                    Row::Seasons => {
                        // the season changes as the focus moves along the pills; its list opens on its first episode
                        let i = seasons.iter().position(|s| *s == self.season).unwrap_or(0);
                        let to = seasons.get(step(i, seasons.len().saturating_sub(1))).copied().unwrap_or(self.season);
                        if to != self.season {
                            *self = Picker { row: Row::Seasons, season: to, at: 0, first: 0 };
                        }
                    }
                    Row::Episodes => {
                        self.at = step(self.at, count.saturating_sub(1));
                        self.first = first_for(self.at, count);
                    }
                }
            }
            Key::Ok => match self.row {
                Row::Seasons => self.row = Row::Episodes,
                Row::Episodes => {
                    if let Some(e) = about.in_season(self.season).get(self.at) {
                        return Did::Play(e.id.clone());
                    }
                }
            },
            _ => {}
        }
        Did::Nothing
    }
}

/// a card's facts: "42 min · Watched", "In progress"
pub fn facts(e: &Episode) -> String {
    let watched = if e.played {
        t("Watched")
    } else if e.progress.is_some_and(|p| p > 0.0) {
        t("In progress")
    } else {
        ""
    };
    let minutes = e.minutes.map(|m| tn("{n} min", m)).unwrap_or_default();
    [minutes.as_str(), watched].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(" · ")
}

pub const CARD_W: f32 = 400.0;
pub const STILL_H: f32 = 225.0;
const GAP: f32 = 32.0;
const EDGE: f32 = 96.0;
const TOP: f32 = 400.0;
const STRIP: f32 = 500.0;
const PILL_H: f32 = 52.0;
const FOCUS_SCALE: f32 = 1.06;

const WHITE: [f32; 3] = [1.0, 1.0, 1.0];
const DARK: [f32; 3] = [0.07, 0.07, 0.09];
const HEAD: Style = Style { px: 40, weight: "700", spacing_em: -0.015, feature: "", ink: WHITE, shadows: &[] };
const PILL: Style = Style { px: 24, weight: "600", spacing_em: 0.0, feature: "", ink: WHITE, shadows: &[] };
const PILL_FOCUSED: Style = Style { px: 24, weight: "600", spacing_em: 0.0, feature: "", ink: DARK, shadows: &[] };
const NAME: Style = Style { px: 26, weight: "600", spacing_em: 0.0, feature: "", ink: WHITE, shadows: &[] };
const META: Style = Style { px: 22, weight: "500", spacing_em: 0.0, feature: "", ink: [0.8, 0.8, 0.84], shadows: &[] };
const NOW: Style = Style { px: 22, weight: "700", spacing_em: 0.0, feature: "", ink: [1.0, 0.78, 0.36], shadows: &[] };

/// The list over the picture. `still(url)` gives a card's picture when it is on the GPU (asked for at CARD_W × STILL_H).
pub fn draw(d: &mut Draw, layout: &mut crate::layout::Layout, about: &About, p: &Picker, playing: &str, still: &mut dyn FnMut(&str) -> Option<Tex>) {
    d.fill(0.0, 0.0, DESIGN_W, DESIGN_H, 0.0, [0.0, 0.0, 0.0, 0.78]);
    let mut x = EDGE;
    if let Some(tx) = d.text(t("Episodes"), &HEAD) {
        tx.draw(d, x, TOP + 14.0, 1.0);
        x += tx.advance + 36.0;
    }
    let seasons = about.seasons();
    if seasons.len() > 1 {
        for n in &seasons {
            let on = *n == p.season;
            let focused = on && p.row == Row::Seasons;
            let label = format!("{} {n}", t("Season"));
            let text = d.text(&label, if focused { &PILL_FOCUSED } else { &PILL });
            let w = text.as_ref().map_or(0.0, |t| t.advance) + 52.0;
            let y = TOP - PILL_H / 2.0;
            if focused {
                d.fill(x, y, w, PILL_H, PILL_H / 2.0, [1.0, 1.0, 1.0, 0.96]);
            } else if on {
                d.fill(x, y, w, PILL_H, PILL_H / 2.0, [1.0, 1.0, 1.0, 0.22]);
            }
            if let Some(text) = text {
                text.draw(d, x + 26.0, y + 35.0, if on { 1.0 } else { 0.75 });
            }
            x += w + 14.0;
        }
    }
    let list = about.in_season(p.season);
    for (i, e) in list.iter().enumerate().skip(p.first).take(SHOWN + 1) {
        let cx = EDGE + (i - p.first) as f32 * (CARD_W + GAP);
        if cx > DESIGN_W {
            break;
        }
        let focused = p.row == Row::Episodes && i == p.at;
        let scale = if focused { FOCUS_SCALE } else { 1.0 };
        let (w, h) = (CARD_W * scale, STILL_H * scale);
        let (sx, sy) = (cx - (w - CARD_W) / 2.0, STRIP - (h - STILL_H) / 2.0);
        if focused {
            d.fill(sx - 4.0, sy - 4.0, w + 8.0, h + 8.0, 18.0, [1.0, 1.0, 1.0, 0.96]);
        }
        match e.still.as_deref().and_then(|url| still(url)) {
            Some(picture) => d.picture(picture, sx, sy, w, h, 1.0),
            None => d.fill(sx, sy, w, h, 14.0, [0.22, 0.22, 0.25, 1.0]),
        }
        if let Some(progress) = e.progress.filter(|_| !e.played) {
            d.fill(sx, sy + h - 6.0, w * progress.clamp(0.0, 1.0), 6.0, 0.0, [1.0, 1.0, 1.0, 0.95]);
        }
        let name = match e.number {
            Some(n) => format!("{n}. {}", e.name),
            None => e.name.clone(),
        };
        let lines = layout.wrap(&d.fonts, &name, &NAME, CARD_W, 2);
        let mut base = STRIP + STILL_H + 46.0;
        for line in &lines {
            if let Some(tx) = d.text(line, &NAME) {
                tx.draw(d, cx, base, if focused { 1.0 } else { 0.85 });
            }
            base += 32.0;
        }
        let mut mx = cx;
        let facts = facts(e);
        if e.id == playing {
            let now = if facts.is_empty() { t("Now playing").to_string() } else { format!("{} · ", t("Now playing")) };
            if let Some(tx) = d.text(&now, &NOW) {
                tx.draw(d, mx, base + 2.0, 1.0);
                mx += tx.advance;
            }
        }
        if let Some(tx) = d.text_fit(&facts, &META, CARD_W - (mx - cx)) {
            tx.draw(d, mx, base + 2.0, 1.0);
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn series() -> About {
        let ep = |season: u32, n: u32| Episode {
            id: format!("s{season}e{n}"),
            season,
            number: Some(n),
            name: format!("Episode {n}"),
            label: format!("S{season} E{n} · Episode {n}"),
            minutes: Some(42),
            played: season == 1 && n < 3,
            progress: (season == 1 && n == 3).then_some(0.4),
            still: None,
        };
        let mut episodes: Vec<Episode> = (1..=8).map(|n| ep(1, n)).collect();
        episodes.extend((1..=3).map(|n| ep(2, n)));
        About { series: "Severance".into(), series_id: Some("severance".into()), episodes, segments: Segments::default(), next_up: None }
    }

    #[test]
    fn the_next_episode_runs_into_the_next_season_and_none_comes_after_the_last() {
        let a = series();
        assert_eq!(a.after("s1e3").map(|e| e.id.as_str()), Some("s1e4"));
        assert_eq!(a.after("s1e8").map(|e| e.id.as_str()), Some("s2e1"));
        assert_eq!(a.after("s2e3"), None);
        assert_eq!(a.after("nope"), None);
        // with no list, the plugin's next one
        let next = Episode { id: "n".into(), ..Episode::default() };
        let alone = About { next_up: Some(next.clone()), ..About::default() };
        assert_eq!(alone.after("x"), Some(&next));
        assert_eq!(alone.after("n"), None);
        assert_eq!(a.title_of(&a.episodes[0]), "Severance · S1 E1 · Episode 1");
    }

    #[test]
    fn the_list_opens_on_the_season_and_episode_playing_with_it_second_from_the_left() {
        let a = series();
        assert_eq!(Picker::open(&a, "s1e6"), Picker { row: Row::Episodes, season: 1, at: 5, first: 4 });
        assert_eq!(Picker::open(&a, "s1e1"), Picker { row: Row::Episodes, season: 1, at: 0, first: 0 });
        assert_eq!(Picker::open(&a, "s1e8").first, 4, "the strip does not scroll past its last card");
        assert_eq!(Picker::open(&a, "s2e2"), Picker { row: Row::Episodes, season: 2, at: 1, first: 0 });
    }

    #[test]
    fn keys_move_along_the_cards_change_season_on_the_pills_and_ok_plays() {
        let a = series();
        let mut p = Picker::open(&a, "s1e2");
        assert_eq!(p.key(&a, Key::Right), Did::Nothing);
        assert_eq!((p.at, p.first), (2, 1));
        p.key(&a, Key::Up);
        assert_eq!(p.row, Row::Seasons);
        p.key(&a, Key::Right);
        assert_eq!(p, Picker { row: Row::Seasons, season: 2, at: 0, first: 0 }, "season 2 opens on its first episode");
        p.key(&a, Key::Right);
        assert_eq!(p.season, 2, "no season after the last");
        assert_eq!(p.key(&a, Key::Ok), Did::Nothing);
        assert_eq!(p.row, Row::Episodes, "OK on the pills goes down to the cards");
        for _ in 0..5 {
            p.key(&a, Key::Right);
        }
        assert_eq!(p.at, 2);
        assert_eq!(p.key(&a, Key::Ok), Did::Play("s2e3".into()));
        assert_eq!(p.key(&a, Key::Back), Did::Close);
    }

    #[test]
    fn a_card_says_its_minutes_and_whether_it_was_watched() {
        let a = series();
        assert_eq!(facts(&a.episodes[0]), "42 min · Watched");
        assert_eq!(facts(&a.episodes[2]), "42 min · In progress");
        assert_eq!(facts(&a.episodes[4]), "42 min");
        assert_eq!(facts(&Episode::default()), "");
    }
}
