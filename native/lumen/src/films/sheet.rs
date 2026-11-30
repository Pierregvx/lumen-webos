// The title sheet (« bandeau », docs/plans/native-films.md, U2): the focused title large over the rows, as the web's Media.tsx draws its
// hero. Its picture behind a shade, a moment after the focus rests; its lettering or its name; the facts, its picture and sound, the score
// already given, For you's reason, the chips, the overview wrapped to three lines (two under a lettering, chips or a score); then its
// buttons: Play or Resume, Request (or where the request is), Trailer, Rate, and the plugins' own.
//
// The lines are made here from the title's fields (`facts`, `quality_line`…), so they can be tested; only « 97 min left · ends at 22 h 00 »
// needs the clock. A plugin's ready-made lines (plugin API v2: `facts`, `quality_line`, `scores_line`, `awards_line` on its titles and
// items, Ciné Pierro's contract revision 22) are drawn as they are in place of these; « … left · ends at » is still added to its facts.
use super::images::{Images, Kind as PictureKind};
use super::library::Card;
use crate::draw::{Draw, Style};
use crate::gfx::Tex;
use crate::i18n::{t, tn};
use crate::layout::{label, Layout};
use lumen_plugin_api::{Availability, DynamicRange, ItemKind, MediaQuality, Resolution, Score, Sound, Tone};

pub const LEFT: f32 = super::rows::EDGE;
pub const TOP: f32 = 150.0;
pub const WIDTH: f32 = 820.0;
/// the buttons' row ends above the rows' labels
const BOTTOM: f32 = super::rows::ROWS_TOP - 8.0;
const LOGO_W: f32 = 640.0;
const LOGO_H: f32 = 120.0;
const OVERVIEW_LINE: f32 = 34.0;
const BUTTON_H: f32 = 58.0;
const BUTTON_PAD: f32 = 34.0;
const BUTTON_GAP: f32 = 20.0;
const CHIP_H: f32 = 34.0;
const MARK: f32 = 24.0;

const INK: [f32; 3] = [1.0, 1.0, 1.0];
const DARK: [f32; 3] = [0.067, 0.067, 0.067];
const GOLD: [f32; 3] = [1.0, 0.824, 0.478];
const TITLE: Style = Style { px: 80, weight: "700", spacing_em: -0.02, feature: "", ink: INK, shadows: &[] };
const META: Style = Style { px: 26, weight: "500", spacing_em: 0.0, feature: "", ink: [0.87, 0.87, 0.89], shadows: &[] };
const TECH: Style = Style { px: 24, weight: "600", spacing_em: 0.0, feature: "", ink: [0.82, 0.82, 0.85], shadows: &[] };
const MINE: Style = Style { px: 24, weight: "600", spacing_em: 0.0, feature: "", ink: GOLD, shadows: &[] };
const OVERVIEW: Style = Style { px: 24, weight: "400", spacing_em: 0.0, feature: "", ink: [0.87, 0.87, 0.89], shadows: &[] };
const CHIP: Style = Style { px: 20, weight: "600", spacing_em: 0.0, feature: "", ink: INK, shadows: &[] };
const BUTTON: Style = Style { px: 26, weight: "600", spacing_em: 0.0, feature: "", ink: INK, shadows: &[] };
const BUTTON_DARK: Style = Style { ink: DARK, ..BUTTON };

/// The TV's clock now, for « ends at 22 h 00 »
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Now {
    pub hour: u32,
    pub minute: u32,
    pub twenty_four: bool,
}

/// Minutes left of a title begun, at least 1 (the web's lib/left.ts minutesLeft); none when it is not begun or its length is not known.
pub fn minutes_left(card: &Card) -> Option<u32> {
    let it = card.item.as_ref()?;
    let minutes = it.minutes? as f64;
    if it.played || minutes <= 0.0 {
        return None;
    }
    let done = match (it.resume_ticks, it.progress) {
        (Some(ticks), _) => ticks as f64 / 600_000_000.0,
        (None, Some(p)) if p > 0.0 => minutes * p as f64,
        _ => return None,
    };
    (done < minutes).then(|| ((minutes - done).round() as u32).max(1))
}

/// When `minutes` from now is, on the TV's clock: « 22 h 00 » in French on a 24-hour clock, « 22:00 », « 10:00 PM »
pub fn end_clock(now: Now, minutes: u32, french: bool) -> String {
    let total = now.hour * 60 + now.minute + minutes;
    let (hour, minute) = ((total / 60) % 24, total % 60);
    if now.twenty_four && french {
        return format!("{hour}\u{a0}h\u{a0}{minute:02}");
    }
    let at = crate::clock::Local { hour, minute, second: 0, weekday: 0, day: 1, month: 0 };
    match crate::clock::time_text(&at, now.twenty_four) {
        (time, "") => time,
        (time, period) => format!("{time} {period}"),
    }
}

/// « 97 min left · ends at 22 h 00 » for a title begun
pub fn left_line(card: &Card, now: Now, french: bool) -> Option<String> {
    let left = minutes_left(card)?;
    Some(format!("{} · {} {}", tn("{n} min left", left), t("ends at"), end_clock(now, left, french)))
}

/// « 2 h 3 min », « 45 min »
pub fn runtime(minutes: u32) -> String {
    match minutes / 60 {
        0 => format!("{minutes} min"),
        h => format!("{h} h {} min", minutes % 60),
    }
}

/// « IMDb 8,6 · RT 95 % · Lb 4,3 »: three at most, the decimal comma in French
pub fn scores_text(list: &[Score], french: bool) -> String {
    list.iter()
        .filter(|s| !s.label.is_empty() && s.value.is_finite())
        .take(3)
        .map(|s| {
            if s.of == 100 {
                format!("{} {}\u{a0}%", s.label, s.value.round() as i64)
            } else {
                let v = format!("{:.1}", s.value);
                format!("{} {}", s.label, if french { v.replace('.', ",") } else { v })
            }
        })
        .collect::<Vec<_>>()
        .join(" · ")
}

/// The facts' line: an episode's « S2 E4 · Its name », the year, what is left (or the length), two genres, the scores (or the library's
/// rating), Series or Film for a catalog title, its release date when not out yet.
pub fn facts(card: &Card, now: Now, french: bool) -> String {
    let it = card.item.as_ref();
    let mut parts: Vec<String> = Vec::new();
    if let Some(sub) = it.filter(|i| i.kind == ItemKind::Episode).and_then(|i| i.subtitle.clone()) {
        parts.push(sub);
    }
    if let Some(given) = card.facts_line() {
        // the plugin's own line, then what is left on the TV's clock, its scores' line, a release date
        parts.push(given.to_string());
        parts.extend(left_line(card, now, french));
        let scores = card.scores_line().map(str::to_string).unwrap_or_else(|| scores_text(&card.scores, french));
        if !scores.is_empty() {
            parts.push(scores);
        }
        if let Some(date) = card.release() {
            parts.push(format!("{} {date}", t("Out on")));
        }
        return parts.join(" · ");
    }
    if let Some(y) = card.year() {
        parts.push(y.to_string());
    }
    if let Some(left) = left_line(card, now, french) {
        parts.push(left);
    } else if let Some(m) = card.minutes().filter(|m| *m > 0) {
        parts.push(runtime(m));
    }
    if let Some(it) = it.filter(|i| !i.genres.is_empty()) {
        parts.push(it.genres.iter().take(2).cloned().collect::<Vec<_>>().join(", "));
    }
    let scores = card.scores_line().map(str::to_string).unwrap_or_else(|| scores_text(&card.scores, french));
    if !scores.is_empty() {
        parts.push(scores);
    } else if let Some(r) = it.and_then(|i| i.rating).or_else(|| card.known().and_then(|k| k.rating)).filter(|r| *r > 0.0) {
        let v = format!("{r:.1}");
        parts.push(format!("★ {}", if french { v.replace('.', ",") } else { v }));
    }
    if card.item.is_none() {
        if let Some(k) = card.known() {
            parts.push(if k.kind == lumen_plugin_api::Kind::Tv { t("Series") } else { t("Film") }.to_string());
        }
    }
    if let Some(date) = card.release() {
        parts.push(format!("{} {date}", t("Out on")));
    }
    parts.join(" · ")
}

/// « 4K · Dolby Vision · Atmos · VF »
pub fn quality_line(q: Option<MediaQuality>) -> String {
    let Some(q) = q else { return String::new() };
    let res = match q.res {
        Resolution::Uhd => "4K",
        Resolution::Hd1080 => "1080p",
        Resolution::Hd720 => "720p",
        Resolution::Sd => "SD",
    };
    let range = q.range.map(|r| match r {
        DynamicRange::DolbyVision => "Dolby Vision",
        DynamicRange::Hdr => "HDR",
    });
    let audio = q.audio.map(|a| match a {
        Sound::Atmos => "Atmos",
        Sound::DtsX => "DTS:X",
        Sound::Surround71 => "7.1",
        Sound::Surround51 => "5.1",
    });
    let vf = q.vf.then(|| t("French audio"));
    [Some(res), range, audio, vf].into_iter().flatten().collect::<Vec<_>>().join(" · ")
}

/// « 4K » on a poster: only when all of it is
pub fn poster_quality(q: Option<MediaQuality>) -> Option<&'static str> {
    q.filter(|q| q.res == Resolution::Uhd && !q.partial).map(|_| "4K")
}

/// « ★ Already rated: 8 / 10 » under the facts
pub fn mine_line(card: &Card) -> Option<String> {
    let s = card.mine()?;
    Some(format!("★ {} : {} / 10", t("Already rated"), s.round() as i64))
}

/// a request's state on its button: Downloading · 37 %, To approve, Requested
pub fn status_text(a: Availability, percent: Option<f32>, waiting: bool) -> String {
    match a {
        Availability::Downloading => format!("{} · {}\u{a0}%", t("Downloading"), percent.unwrap_or(0.0).round() as i64),
        _ if waiting => t("To approve").to_string(),
        _ => t("Requested").to_string(),
    }
}

/// The sheet's buttons, in order
#[derive(Clone, Debug, PartialEq)]
pub enum Button {
    /// Resume when the title is begun
    Play { resume: bool },
    Request,
    /// where the request is
    Status(String),
    Trailer(String),
    Rate,
    /// a plugin's (its place in the list of title actions)
    Action(usize),
    /// « + Missing seasons »: a series partly here (pages.rs, panels.rs)
    More,
    /// the page's button for this title (« Request the missing ones »), with its words
    Page(String),
    /// the title's cast, as a page
    Cast,
}

/// What the sheet offers for a card: the first button by what the title is (Play when it is here, Request when nobody asked for it, else
/// where the request is), its trailer, Rate, then the plugins' `actions` buttons. A tile has none.
pub fn buttons(card: &Card, actions: usize) -> Vec<Button> {
    if card.tile.is_some() {
        return Vec::new();
    }
    let known = card.known();
    let first = if card.here() {
        Button::Play { resume: card.progress().is_some() }
    } else {
        match known {
            Some(k) if k.availability == Availability::None => Button::Request,
            Some(k) => Button::Status(status_text(k.availability, k.percent, k.pending_approval)),
            None => Button::Request,
        }
    };
    let playing = matches!(first, Button::Play { .. });
    let mut list = vec![first];
    let trailer = card.item.as_ref().and_then(|i| i.trailer_youtube_id.clone()).or_else(|| known.and_then(|k| k.trailer_youtube_id.clone()));
    if let Some(id) = trailer {
        list.push(Button::Trailer(id));
    }
    if playing && super::panels::missing_seasons(card) {
        list.push(Button::More);
    }
    // Cast sits with the other buttons on every title the catalog knows; a title with no actors says so on press
    if card.known().is_some_and(|k| !k.tmdb_id.is_empty()) || card.item.as_ref().is_some_and(|i| i.tmdb_id.is_some() && i.kind != ItemKind::Episode) {
        list.push(Button::Cast);
    }
    list.push(Button::Rate);
    list.extend((0..actions).map(Button::Action));
    list
}

/// A button's words; `action` gives a plugin button's own
pub fn button_text(b: &Button, card: &Card, action: &dyn Fn(usize) -> String) -> String {
    match b {
        Button::Play { resume: true } => t("Resume").to_string(),
        Button::Play { resume: false } => t("Play").to_string(),
        Button::Request => format!("+ {}", t("Request")),
        Button::Status(s) => s.clone(),
        Button::Trailer(_) => t("Trailer").to_string(),
        Button::Rate => match card.mine() {
            Some(s) => format!("★ {}/10", s.round() as i64),
            None => format!("☆ {}", t("Rate")),
        },
        Button::Action(i) => action(*i),
        Button::More => format!("+ {}", t("Missing seasons")),
        Button::Page(words) => t(words).to_string(),
        Button::Cast => t("Cast").to_string(),
    }
}

/// How many lines the overview takes: three, two under a lettering, chips or a score
pub fn overview_lines(lettering: bool, chips: bool, mine: bool) -> usize {
    if lettering || chips || mine {
        2
    } else {
        3
    }
}

/// The sheet's lines for a card (what `draw` shows, in order)
#[derive(Clone, Debug, PartialEq)]
pub struct Lines {
    pub facts: String,
    pub quality: String,
    /// the plugin's « 3 Oscars · Palme d'or »
    pub awards: Option<String>,
    pub mine: Option<String>,
    pub reason: Option<String>,
}

pub fn lines(card: &Card, now: Now, french: bool) -> Lines {
    Lines {
        facts: facts(card, now, french),
        quality: card.quality_text().map_or_else(|| quality_line(card.quality()), str::to_string),
        awards: card.awards_line().map(str::to_string),
        mine: mine_line(card),
        reason: card.known().and_then(|k| k.reason.clone()).filter(|r| !r.is_empty()),
    }
}

fn chip_ink(tone: Option<Tone>) -> [f32; 4] {
    match tone {
        Some(Tone::Ok) => [0.086, 0.639, 0.29, 0.7],
        Some(Tone::Busy) => [0.851, 0.467, 0.024, 0.7],
        Some(Tone::Asked) => [0.388, 0.4, 0.945, 0.7],
        _ => [1.0, 1.0, 1.0, 0.16],
    }
}

/// a line with marks (a plugin label's ⚡) drawn as glyphs, at `x`, its baseline at `baseline`; gives its width
pub fn draw_marked(d: &mut Draw, layout: &mut Layout, text: &str, style: &Style, x: f32, baseline: f32, max: f32, alpha: f32) -> f32 {
    let (mark, words) = label(text);
    let mut tx = x;
    if let Some(mark) = mark {
        let size = style.px as f32 * 0.92;
        let glyph = d.glyph(mark.path, size.round() as i32, 2.2);
        d.inked_picture(glyph, tx, baseline - size * 0.85, size, size, [style.ink[0], style.ink[1], style.ink[2], alpha]);
        tx += size + 8.0;
    }
    let fitted = layout.fit(&d.fonts, &words, style, (max - (tx - x)).max(0.0));
    if let Some(text) = d.text(&fitted, style) {
        text.draw(d, tx, baseline, alpha);
        tx += text.advance;
    }
    tx - x
}

/// What the sheet draws for one frame
pub struct Sheet<'a> {
    pub card: &'a Card,
    pub lines: &'a Lines,
    pub buttons: &'a [String],
    pub primary: bool,
    /// the focused button, when the focus is on the buttons
    pub focused: Option<usize>,
}

/// Draws the sheet (not its picture: the screen draws that under the shade). The pictures it needs (the lettering) come from `images`.
pub fn draw(d: &mut Draw, layout: &mut Layout, images: &mut Images<Tex>, s: &Sheet, button_scroll: f32) {
    let mut y = TOP;
    let logo = s.card.logo.as_deref().and_then(|url| images.get(url, PictureKind::Logo, LOGO_W, LOGO_H, 1.0));
    let lettering = s.card.logo.is_some();
    match logo {
        Some(pic) => {
            let (w, h) = (pic.w as f32, pic.h as f32);
            d.picture(pic, LEFT, y + LOGO_H - h, w, h, 1.0);
            y += LOGO_H;
        }
        None => {
            let name = layout.fit(&d.fonts, &s.card.title, &TITLE, WIDTH + 400.0);
            if let Some(text) = d.text(&name, &TITLE) {
                text.draw(d, LEFT, y + 68.0, 1.0);
            }
            y += if lettering { LOGO_H } else { 86.0 };
        }
    }
    if !s.lines.facts.is_empty() {
        draw_marked(d, layout, &s.lines.facts, &META, LEFT, y + 14.0 + 26.0, crate::gfx::DESIGN_W - 2.0 * LEFT, 1.0);
        y += 14.0 + 34.0;
    }
    if !s.lines.quality.is_empty() {
        let q = layout.fit(&d.fonts, &s.lines.quality, &TECH, WIDTH);
        if let Some(text) = d.text(&q, &TECH) {
            text.draw(d, LEFT, y + 6.0 + 24.0, 1.0);
        }
        y += 6.0 + 30.0;
    }
    if let Some(awards) = &s.lines.awards {
        draw_marked(d, layout, awards, &MINE, LEFT, y + 6.0 + 24.0, WIDTH, 1.0);
        y += 6.0 + 30.0;
    }
    if let Some(mine) = &s.lines.mine {
        draw_marked(d, layout, mine, &MINE, LEFT, y + 10.0 + 24.0, WIDTH, 1.0);
        y += 10.0 + 30.0;
    }
    if let Some(reason) = &s.lines.reason {
        let r = layout.fit(&d.fonts, reason, &MINE, WIDTH);
        if let Some(text) = d.text(&r, &MINE) {
            text.draw(d, LEFT, y + 12.0 + 24.0, 1.0);
        }
        y += 12.0 + 30.0;
    }
    if !s.card.chips.is_empty() {
        y += 14.0;
        let mut x = LEFT;
        for chip in s.card.chips.iter().take(12) {
            let words = layout.fit(&d.fonts, t(&chip.text), &CHIP, 400.0);
            let w = layout.width(&d.fonts, &words, &CHIP) + 28.0;
            if x + w > LEFT + WIDTH {
                break;
            }
            d.fill(x, y, w, CHIP_H, CHIP_H / 2.0, chip_ink(chip.tone));
            if let Some(text) = d.text(&words, &CHIP) {
                text.draw(d, x + 14.0, y + 24.0, 1.0);
            }
            x += w + 10.0;
        }
        y += CHIP_H;
    }
    // the overview takes what is left above the buttons, three lines at most
    if let Some(overview) = s.card.overview() {
        let most = overview_lines(lettering, !s.card.chips.is_empty(), s.lines.mine.is_some());
        let room = ((BOTTOM - BUTTON_H - 14.0 - (y + 16.0)) / OVERVIEW_LINE).floor().max(0.0) as usize;
        let most = most.min(room);
        if most > 0 {
            let shown = layout.draw_wrapped(d, overview, &OVERVIEW, LEFT, y + 16.0 + 24.0, OVERVIEW_LINE, WIDTH, most, 1.0);
            y += 16.0 + shown as f32 * OVERVIEW_LINE;
        }
    }
    let top = (y + 14.0).min(BOTTOM - BUTTON_H);
    let mut x = LEFT - button_scroll;
    for (i, words) in s.buttons.iter().enumerate() {
        let focused = s.focused == Some(i);
        let primary = i == 0 && s.primary;
        let (_, plain) = label(words);
        let w = layout.width(&d.fonts, &plain, &BUTTON) + 2.0 * BUTTON_PAD + if plain != *words { MARK + 8.0 } else { 0.0 };
        let scale = if focused { 1.08 } else { 1.0 };
        let (bw, bh) = (w * scale, BUTTON_H * scale);
        let (bx, by) = (x - (bw - w) / 2.0, top - (bh - BUTTON_H) / 2.0);
        let fill = if focused { [1.0, 1.0, 1.0, 1.0] } else if primary { [1.0, 1.0, 1.0, 0.9] } else { [1.0, 1.0, 1.0, 0.18] };
        if focused {
            d.fill(bx, by + 10.0, bw, bh, bh / 2.0, [0.0, 0.0, 0.0, 0.25]);
        }
        d.fill(bx, by, bw, bh, bh / 2.0, fill);
        let style = if focused || primary { &BUTTON_DARK } else { &BUTTON };
        let tw = w - 2.0 * BUTTON_PAD;
        draw_marked(d, layout, words, style, x + BUTTON_PAD, top + 38.0, tw + 4.0, 1.0);
        x += w + BUTTON_GAP;
    }
}

/// The buttons' widths, for keeping the focused one in view
pub fn button_widths(d: &mut Draw, layout: &mut Layout, words: &[String]) -> Vec<f32> {
    words
        .iter()
        .map(|w| {
            let (_, plain) = label(w);
            layout.width(&d.fonts, &plain, &BUTTON) + 2.0 * BUTTON_PAD + if plain != *w { MARK + 8.0 } else { 0.0 }
        })
        .collect()
}

/// How far the buttons' row is scrolled so the focused one shows inside the screen's edges
pub fn button_scroll(widths: &[f32], focused: usize, now: f32) -> f32 {
    let room = super::rows::SCREEN_W - 2.0 * LEFT;
    let start: f32 = widths.iter().take(focused).map(|w| w + BUTTON_GAP).sum();
    let end = start + widths.get(focused).copied().unwrap_or(0.0);
    if start < now {
        start
    } else if end > now + room {
        end - room
    } else {
        now
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_plugin_api::{Kind, MediaItem, Mine, Title};

    const NOW: Now = Now { hour: 21, minute: 17, twenty_four: true };

    fn film() -> Card {
        let it = MediaItem {
            id: "f".into(),
            title: "Un Film".into(),
            year: Some(2023),
            minutes: Some(123),
            genres: vec!["Drame".into(), "Thriller".into(), "Crime".into()],
            rating: Some(7.3),
            overview: Some("Une histoire.".into()),
            trailer_youtube_id: Some("dQw4w9WgXcQ".into()),
            quality: Some(MediaQuality { res: Resolution::Uhd, range: Some(DynamicRange::DolbyVision), audio: Some(Sound::Atmos), vf: true, partial: false }),
            ..MediaItem::default()
        };
        Card::of_item(&it, None)
    }

    #[test]
    fn the_facts_read_as_the_web_hero_writes_them() {
        assert_eq!(facts(&film(), NOW, false), "2023 · 2 h 3 min · Drame, Thriller · ★ 7.3");
        assert_eq!(facts(&film(), NOW, true), "2023 · 2 h 3 min · Drame, Thriller · ★ 7,3");
        let mut scored = film();
        scored.scores = vec![
            Score { label: "IMDb".into(), value: 8.6, of: 10 },
            Score { label: "RT".into(), value: 95.0, of: 100 },
            Score { label: "Lb".into(), value: 4.3, of: 5 },
            Score { label: "MC".into(), value: 80.0, of: 100 },
        ];
        assert_eq!(facts(&scored, NOW, true), "2023 · 2 h 3 min · Drame, Thriller · IMDb 8,6 · RT 95\u{a0}% · Lb 4,3");
        assert_eq!(runtime(45), "45 min");
    }

    #[test]
    fn a_title_begun_says_what_is_left_and_when_it_ends() {
        let mut c = film();
        c.item.as_mut().unwrap().resume_ticks = Some(26 * 600_000_000);
        assert_eq!(minutes_left(&c), Some(97));
        assert_eq!(left_line(&c, NOW, true).unwrap(), "97 min left · ends at 22\u{a0}h\u{a0}54");
        assert_eq!(end_clock(Now { hour: 23, minute: 30, twenty_four: false }, 45, false), "12:15 AM");
        assert_eq!(end_clock(NOW, 43, false), "22:00");
        assert!(facts(&c, NOW, false).starts_with("2023 · 97 min left · ends at 22:54 · Drame"));
        // by progress when no place is kept; nothing once watched
        c.item.as_mut().unwrap().resume_ticks = None;
        c.item.as_mut().unwrap().progress = Some(0.5);
        assert_eq!(minutes_left(&c), Some(62));
        c.item.as_mut().unwrap().played = true;
        assert_eq!(minutes_left(&c), None);
    }

    #[test]
    fn an_episode_and_a_catalog_title_say_what_they_are() {
        let ep = MediaItem { id: "e".into(), kind: ItemKind::Episode, title: "Une Série".into(), subtitle: Some("S2 E4 · Le pont".into()), year: Some(2024), ..MediaItem::default() };
        assert_eq!(facts(&Card::of_item(&ep, None), NOW, false), "S2 E4 · Le pont · 2024");
        let t = Title { tmdb_id: "1".into(), kind: Kind::Tv, title: "Plus tard".into(), year: Some(2027), release: Some("2027-03-01".into()), ..Title::default() };
        assert_eq!(facts(&Card::of_title(&t), NOW, false), "2027 · Series · Out on 2027-03-01");
    }

    #[test]
    fn the_quality_line_and_the_posters_4k() {
        let q = film().quality();
        assert_eq!(quality_line(q), "4K · Dolby Vision · Atmos · French audio");
        assert_eq!(poster_quality(q), Some("4K"));
        let partial = MediaQuality { partial: true, ..q.unwrap() };
        assert_eq!(poster_quality(Some(partial)), None);
        assert_eq!(quality_line(None), "");
    }

    #[test]
    fn a_plugins_ready_made_lines_are_drawn_as_they_are() {
        let mut c = film();
        let it = c.item.as_mut().unwrap();
        it.facts = Some("2023 · 123 min · Drame".into());
        it.quality_line = Some("4K · Dolby Vision · Atmos · VF".into());
        it.progress = Some(0.5);
        it.minutes = Some(120);
        c.record = Some(Title { scores_line: Some("IMDb 7,9 · 91\u{a0}%".into()), awards_line: Some("3 Oscars".into()), ..Title::default() });
        let l = lines(&c, NOW, true);
        assert_eq!(l.facts, "2023 · 123 min · Drame · 60 min left · ends at 22\u{a0}h\u{a0}17 · IMDb 7,9 · 91\u{a0}%");
        assert_eq!(l.quality, "4K · Dolby Vision · Atmos · VF");
        assert_eq!(l.awards.as_deref(), Some("3 Oscars"));
        // without them, Lumen's own
        assert_eq!(lines(&film(), NOW, false).awards, None);
    }

    #[test]
    fn the_buttons_follow_what_the_title_is() {
        let film = film();
        assert_eq!(buttons(&film, 2), [Button::Play { resume: false }, Button::Trailer("dQw4w9WgXcQ".into()), Button::Rate, Button::Action(0), Button::Action(1)]);
        let mut begun = film.clone();
        begun.item.as_mut().unwrap().progress = Some(0.3);
        assert_eq!(buttons(&begun, 0)[0], Button::Play { resume: true });
        assert_eq!(button_text(&Button::Play { resume: true }, &begun, &|_| String::new()), "Resume");
        let mut t = Title { tmdb_id: "1".into(), title: "T".into(), ..Title::default() };
        // Cast on every title the catalog knows, as on the web
        assert_eq!(buttons(&Card::of_title(&t), 0), [Button::Request, Button::Cast, Button::Rate]);
        t.availability = Availability::Downloading;
        t.percent = Some(37.4);
        assert_eq!(buttons(&Card::of_title(&t), 0)[0], Button::Status("Downloading · 37\u{a0}%".into()));
        t.availability = Availability::Available;
        assert_eq!(buttons(&Card::of_title(&t), 0)[0], Button::Play { resume: false });
        t.mine = Some(Mine::Score(8.0));
        let rated = Card::of_title(&t);
        assert_eq!(button_text(&Button::Rate, &rated, &|_| String::new()), "★ 8/10");
        assert_eq!(mine_line(&rated).unwrap(), "★ Already rated : 8 / 10");
        assert_eq!(button_text(&Button::Action(1), &rated, &|i| format!("a{i}")), "a1");
        // a series partly here: « + Missing seasons » after its trailer
        let mut part = Card::of_title(&t);
        part.record = Some(Title {
            kind: lumen_plugin_api::Kind::Tv,
            availability: Availability::Available,
            seasons: Some(vec![lumen_plugin_api::TitleSeason { number: 2, availability: Availability::None, aired: Some(true), air_date: None }]),
            ..t.clone()
        });
        assert_eq!(buttons(&part, 0), [Button::Play { resume: false }, Button::More, Button::Cast, Button::Rate]);
        assert_eq!(button_text(&Button::More, &part, &|_| String::new()), "+ Missing seasons");
    }

    #[test]
    fn the_overview_is_three_lines_or_two_under_more() {
        assert_eq!(overview_lines(false, false, false), 3);
        assert_eq!(overview_lines(true, false, false), 2);
        assert_eq!(overview_lines(false, true, false), 2);
        assert_eq!(overview_lines(false, false, true), 2);
        let l = lines(&film(), NOW, false);
        assert_eq!((l.mine, l.reason), (None, None));
    }

    #[test]
    fn the_focused_button_is_kept_in_view() {
        let widths = [300.0; 8];
        assert_eq!(button_scroll(&widths, 0, 0.0), 0.0);
        // the sixth ends at 6 × 300 + 5 × 20 = 1900, past 1680
        assert_eq!(button_scroll(&widths, 5, 0.0), 1900.0 - 1680.0);
        assert_eq!(button_scroll(&widths, 1, 220.0), 220.0);
        assert_eq!(button_scroll(&widths, 0, 220.0), 0.0);
    }
}
