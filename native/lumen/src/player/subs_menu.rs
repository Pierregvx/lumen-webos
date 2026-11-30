//! The player's two menus over the picture: Subtitles (the timing row, Off, each track) and Audio (each track), as the web player's
//! subtitle menu (app/src/screens/Player.tsx `media-ask`). Up/Down move, Left/Right change the timing on its row, OK picks, Back goes back
//! to the bar's buttons. The rows are worked out from the player each frame; the menu keeps only which row has the focus.

use super::source::Stream;
use super::subs;
use crate::draw::{Draw, Style};
use crate::gfx::{DESIGN_H, DESIGN_W};
use crate::home::Key;
use crate::i18n::t;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Subtitles,
    Audio,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    Timing,
    SubOff,
    /// a track of `Stream::subs`, by its place there
    Sub(usize),
    /// a track of `Stream::audio`, by its place there
    Audio(usize),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub label: String,
    /// on the right: the timing, or nothing
    pub value: String,
    pub on: bool,
    pub act: Act,
}

/// What the player has chosen, for the ticks and the timing row.
pub struct Chosen {
    pub sub: Option<usize>,
    pub audio: Option<usize>,
    pub offset: f64,
}

pub fn rows(kind: Kind, stream: &Stream, chosen: &Chosen) -> Vec<Row> {
    match kind {
        Kind::Subtitles => {
            let mut rows = vec![
                Row { label: t("Timing").into(), value: subs::offset_text(chosen.offset), on: false, act: Act::Timing },
                Row { label: t("Off").into(), value: String::new(), on: chosen.sub.is_none(), act: Act::SubOff },
            ];
            rows.extend(stream.subs.iter().enumerate().map(|(i, s)| Row { label: subs::sub_label(s), value: String::new(), on: chosen.sub == Some(i), act: Act::Sub(i) }));
            rows
        }
        Kind::Audio => stream.audio.iter().enumerate().map(|(i, a)| Row { label: subs::audio_label(a), value: String::new(), on: chosen.audio == Some(i), act: Act::Audio(i) }).collect(),
    }
}

/// the row the menu opens on: the one ticked
pub fn opening_row(rows: &[Row]) -> usize {
    rows.iter().position(|r| r.on).unwrap_or(0)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Did {
    Nothing,
    /// the timing, by this many seconds
    Step(f64),
    Pick(Act),
    Close,
}

/// A key in the menu, `at` its focused row (moved here).
pub fn key(rows: &[Row], at: &mut usize, key: Key) -> Did {
    let last = rows.len().saturating_sub(1);
    match key {
        Key::Up => *at = at.saturating_sub(1),
        Key::Down => *at = (*at + 1).min(last),
        Key::Left | Key::Right if rows.get(*at).is_some_and(|r| r.act == Act::Timing) => {
            return Did::Step(if key == Key::Right { subs::OFFSET_STEP_S } else { -subs::OFFSET_STEP_S });
        }
        Key::Ok => match rows.get(*at) {
            Some(r) if r.act != Act::Timing => return Did::Pick(r.act),
            _ => {}
        },
        Key::Back => return Did::Close,
        _ => {}
    }
    Did::Nothing
}

const PANEL_W: f32 = 620.0;
const PANEL_EDGE: f32 = 96.0;
const PAD: f32 = 28.0;
const ROW_H: f32 = 72.0;
const TITLE_H: f32 = 92.0;
/// rows shown at once; the list scrolls to keep the focus in them
pub const SHOWN: usize = 8;
const CHECK: &str = "M5 12.5l4.5 4.5L19 7.5";

const WHITE: [f32; 3] = [1.0, 1.0, 1.0];
const DARK: [f32; 3] = [0.07, 0.07, 0.09];
const HEAD: Style = Style { px: 34, weight: "700", spacing_em: -0.01, feature: "", ink: WHITE, shadows: &[] };
const ROW: Style = Style { px: 30, weight: "500", spacing_em: 0.0, feature: "", ink: WHITE, shadows: &[] };
const ROW_FOCUSED: Style = Style { px: 30, weight: "600", spacing_em: 0.0, feature: "", ink: DARK, shadows: &[] };
const VALUE: Style = Style { px: 26, weight: "500", spacing_em: 0.0, feature: "", ink: [0.78, 0.78, 0.82], shadows: &[] };
const VALUE_FOCUSED: Style = Style { px: 26, weight: "600", spacing_em: 0.0, feature: "", ink: [0.25, 0.25, 0.30], shadows: &[] };

/// the first row shown, so the focused one stays in view
pub fn first_shown(count: usize, at: usize) -> usize {
    if count <= SHOWN {
        0
    } else {
        at.saturating_sub(SHOWN / 2).min(count - SHOWN)
    }
}

pub fn draw(d: &mut Draw, kind: Kind, rows: &[Row], at: usize) {
    let shown = rows.len().min(SHOWN);
    let h = TITLE_H + shown as f32 * ROW_H + PAD;
    let (x, y) = (DESIGN_W - PANEL_EDGE - PANEL_W, ((DESIGN_H - h) / 2.0).min(DESIGN_H - 340.0 - h).max(60.0));
    d.fill(x, y, PANEL_W, h, 30.0, [0.10, 0.10, 0.12, 0.92]);
    d.fill(x, y, PANEL_W, h, 30.0, [1.0, 1.0, 1.0, 0.04]);
    let head = match kind {
        Kind::Subtitles => t("Subtitles"),
        Kind::Audio => t("Audio"),
    };
    if let Some(tx) = d.text(head, &HEAD) {
        tx.draw(d, x + PAD + 8.0, y + 60.0, 1.0);
    }
    let first = first_shown(rows.len(), at);
    for (n, row) in rows.iter().enumerate().skip(first).take(SHOWN) {
        let ry = y + TITLE_H + (n - first) as f32 * ROW_H;
        let focused = n == at;
        if focused {
            d.fill(x + 12.0, ry, PANEL_W - 24.0, ROW_H - 6.0, 18.0, [1.0, 1.0, 1.0, 0.96]);
        }
        let (style, value_style) = if focused { (&ROW_FOCUSED, &VALUE_FOCUSED) } else { (&ROW, &VALUE) };
        let ink = if focused { [DARK[0], DARK[1], DARK[2], 1.0] } else { [1.0, 1.0, 1.0, 1.0] };
        let base = ry + ROW_H / 2.0 + 8.0;
        let value_w = if row.value.is_empty() { 0.0 } else { d.text(&row.value, value_style).map_or(0.0, |v| v.advance + 24.0) };
        if row.act == Act::Timing {
            // the arrows say Left/Right change it
            for (dx, path) in [(0.0, "M15 6l-6 6 6 6"), (34.0, "M9 6l6 6-6 6")] {
                let arrow = d.glyph(path, 26, 2.4);
                d.inked_picture(arrow, x + PANEL_W - PAD - 60.0 + dx, ry + ROW_H / 2.0 - 16.0, 26.0, 26.0, ink);
            }
        }
        let arrows_w = if row.act == Act::Timing { 72.0 } else { 0.0 };
        let label_max = PANEL_W - 2.0 * PAD - 56.0 - value_w - arrows_w;
        if let Some(tx) = d.text_fit(&row.label, style, label_max) {
            tx.draw(d, x + PAD + 48.0, base, 1.0);
        }
        if !row.value.is_empty() {
            if let Some(v) = d.text(&row.value, value_style) {
                v.draw(d, x + PANEL_W - PAD - arrows_w - v.advance, base, 1.0);
            }
        }
        if row.on {
            let check = d.glyph(CHECK, 28, 2.6);
            d.inked_picture(check, x + PAD + 6.0, ry + ROW_H / 2.0 - 17.0, 28.0, 28.0, ink);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::source::{Audio, By, Sub};
    use super::*;

    fn stream() -> Stream {
        let sub = |index, lang: &str, is_forced| Sub { index, label: String::new(), lang: Some(lang.into()), is_default: false, is_forced, at: String::new() };
        Stream {
            url: "fake:60".into(),
            item_id: "e".into(),
            media_source_id: "m".into(),
            play_session_id: "p".into(),
            title_id: "s".into(),
            title: None,
            start_ms: 0,
            runtime_ms: None,
            audio: vec![Audio { index: 1, label: "Français".into(), lang: Some("fre".into()), is_default: true }, Audio { index: 2, label: "English".into(), lang: Some("eng".into()), is_default: false }],
            audio_index: None,
            subs: vec![sub(3, "eng", false), sub(4, "fre", true)],
            by: By::Jellyfin,
            web_id: "e".into(),
        }
    }

    #[test]
    fn the_subtitle_menu_has_the_timing_off_and_each_track_with_the_chosen_one_ticked() {
        let r = rows(Kind::Subtitles, &stream(), &Chosen { sub: Some(1), audio: None, offset: 0.5 });
        assert_eq!(r.iter().map(|r| r.act).collect::<Vec<_>>(), [Act::Timing, Act::SubOff, Act::Sub(0), Act::Sub(1)]);
        assert_eq!(r[0].value, "Earlier by 0.50 s");
        assert_eq!(r[3].label, "FRE · Forced");
        assert_eq!(opening_row(&r), 3);
        let off = rows(Kind::Subtitles, &stream(), &Chosen { sub: None, audio: None, offset: 0.0 });
        assert_eq!(opening_row(&off), 1);
    }

    #[test]
    fn keys_move_step_the_timing_pick_and_close() {
        let r = rows(Kind::Subtitles, &stream(), &Chosen { sub: None, audio: None, offset: 0.0 });
        let mut at = 1;
        assert_eq!(key(&r, &mut at, Key::Up), Did::Nothing);
        assert_eq!(at, 0);
        assert_eq!(key(&r, &mut at, Key::Up), Did::Nothing);
        assert_eq!(key(&r, &mut at, Key::Right), Did::Step(0.25));
        assert_eq!(key(&r, &mut at, Key::Left), Did::Step(-0.25));
        assert_eq!(key(&r, &mut at, Key::Ok), Did::Nothing, "OK on the timing row does nothing");
        for _ in 0..9 {
            key(&r, &mut at, Key::Down);
        }
        assert_eq!(at, 3);
        assert_eq!(key(&r, &mut at, Key::Left), Did::Nothing);
        assert_eq!(key(&r, &mut at, Key::Ok), Did::Pick(Act::Sub(1)));
        assert_eq!(key(&r, &mut at, Key::Back), Did::Close);
    }

    #[test]
    fn the_audio_menu_lists_the_tracks() {
        let r = rows(Kind::Audio, &stream(), &Chosen { sub: None, audio: Some(1), offset: 0.0 });
        assert_eq!(r.iter().map(|r| (r.label.as_str(), r.on)).collect::<Vec<_>>(), [("Français", false), ("English", true)]);
    }

    #[test]
    fn a_long_list_scrolls_to_keep_the_focus_in_view() {
        assert_eq!(first_shown(5, 4), 0);
        assert_eq!(first_shown(20, 2), 0);
        assert_eq!(first_shown(20, 10), 6);
        assert_eq!(first_shown(20, 19), 12);
    }
}
