//! The player's bar over the video: title, "fin à", progress, times, the jump pill (with the seek bar's picture over it), the buttons
//! (Pause, Subtitles, Audio), and the pause,
//! loading and failure marks. The window is cleared to alpha 0 so the video plane shows through; only these are drawn.

use crate::clock::Local;
use crate::draw::{Draw, Style};
use crate::text::Shadow;
use crate::gfx::{DESIGN_H, DESIGN_W};
use crate::i18n::{t, ts};

const EDGE: f32 = 96.0;
const SHADE_H: f32 = 380.0;
const SHADE_BANDS: usize = 24;
const SHADE_DARK: f32 = 0.72;
const TITLE_BASE: f32 = DESIGN_H - 232.0;
const TRACK_Y: f32 = DESIGN_H - 128.0;
const TRACK_H: f32 = 8.0;
const KNOB: f32 = 24.0;
const TIMES_BASE: f32 = DESIGN_H - 74.0;
const PILL_H: f32 = 56.0;
const PILL_PAD: f32 = 26.0;
const MARK: f32 = 132.0;
/// a subtitle's last line sits here while the bar shows, clear of the title
pub const ABOVE_BAR: f32 = TITLE_BASE - 84.0;
const BUTTON_H: f32 = 54.0;
const BUTTON_PAD: f32 = 26.0;
const BUTTON_GAP: f32 = 16.0;
const TILE_GAP: f32 = 16.0;
const TILE_RIM: f32 = 4.0;

const WHITE: [f32; 3] = [1.0, 1.0, 1.0];
const SHADOW: [Shadow; 1] = [Shadow { drop: 2, blur: 10, strength: 0.6 }];
const TITLE: Style = Style { px: 46, weight: "600", spacing_em: -0.015, feature: "", ink: WHITE, shadows: &SHADOW };
const ENDS: Style = Style { px: 30, weight: "500", spacing_em: -0.01, feature: "", ink: WHITE, shadows: &SHADOW };
const TIME: Style = Style { px: 28, weight: "500", spacing_em: 0.0, feature: "", ink: WHITE, shadows: &SHADOW };
const PILL: Style = Style { px: 30, weight: "600", spacing_em: 0.0, feature: "", ink: WHITE, shadows: &[] };
const BIG: Style = Style { px: 40, weight: "600", spacing_em: -0.01, feature: "", ink: WHITE, shadows: &SHADOW };
const BUTTON: Style = Style { px: 26, weight: "600", spacing_em: 0.0, feature: "", ink: WHITE, shadows: &[] };
const BUTTON_FOCUSED: Style = Style { px: 26, weight: "600", spacing_em: 0.0, feature: "", ink: [0.07, 0.07, 0.09], shadows: &[] };
const PROBE: Style = Style { px: 24, weight: "500", spacing_em: 0.0, feature: "", ink: WHITE, shadows: &SHADOW };

/// Everything the bar shows, worked out by the player.
pub struct View<'a> {
    pub title: &'a str,
    pub position_ms: u64,
    pub duration_ms: Option<u64>,
    pub ends: Option<String>,
    pub bar: f32,
    pub paused: bool,
    pub loading: bool,
    pub failed: Option<&'a str>,
    pub jump: Option<String>,
    pub probe: Option<String>,
    pub fake_picture: bool,
    /// the buttons' labels, and the one in focus (Down reaches them)
    pub buttons: &'a [String],
    pub focused: Option<usize>,
    /// the picture of where the jump aims, over the pill (lot P4, `trick.rs`)
    pub tile: Option<crate::gfx::Tex>,
}

/// 37:12, or 1:02:03 past an hour
pub fn clock_of(ms: u64) -> String {
    let s = ms / 1000;
    let (h, m, s) = (s / 3600, s / 60 % 60, s % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}

/// what is left, with a real minus sign
pub fn left_of(position_ms: u64, duration_ms: u64) -> String {
    format!("−{}", clock_of(duration_ms.saturating_sub(position_ms) + 999))
}

/// the jump pill: "+10 s", "−1 min 20 s", "+5 min"
pub fn jump_text(delta_ms: i64) -> String {
    let sign = if delta_ms < 0 { "−" } else { "+" };
    let s = delta_ms.unsigned_abs() / 1000;
    match (s / 60, s % 60) {
        (0, s) => format!("{sign}{s} s"),
        (m, 0) => format!("{sign}{m} min"),
        (m, s) => format!("{sign}{m} min {s:02} s"),
    }
}

/// "fin à 22 h 40", as the web player writes it; "ends at 22:40" in English
pub fn ends_text(at: &Local, french: bool) -> String {
    let time = if french { format!("{} h {:02}", at.hour, at.minute) } else { format!("{}:{:02}", at.hour, at.minute) };
    ts("ends at %s", &time)
}

fn text_right(d: &mut Draw, text: &str, style: &Style, right: f32, baseline: f32, alpha: f32) {
    if let Some(t) = d.text(text, style) {
        t.draw(d, right - t.advance, baseline, alpha);
    }
}

fn text_centre(d: &mut Draw, text: &str, style: &Style, centre: f32, baseline: f32, alpha: f32) {
    if let Some(t) = d.text(text, style) {
        t.draw(d, centre - t.advance / 2.0, baseline, alpha);
    }
}

pub fn draw(d: &mut Draw, v: &View, now: u32) {
    if v.fake_picture {
        fake_picture(d, v.title);
    }
    let (cx, cy) = (DESIGN_W / 2.0, DESIGN_H / 2.0);
    if let Some(why) = v.failed {
        d.fill(0.0, 0.0, DESIGN_W, DESIGN_H, 0.0, [0.0, 0.0, 0.0, 0.6]);
        text_centre(d, t("This cannot play here"), &BIG, cx, cy - 10.0, 1.0);
        let why = d.text_fit(why, &TIME, DESIGN_W - 2.0 * EDGE);
        if let Some(t) = why {
            t.draw(d, cx - t.advance / 2.0, cy + 44.0, 0.8);
        }
    } else if v.loading {
        d.fill(cx - MARK / 2.0, cy - MARK / 2.0, MARK, MARK, MARK / 2.0, [0.0, 0.0, 0.0, 0.45]);
        d.spinner(cx - 32.0, cy - 32.0, 64.0, 6.0, now);
    } else if v.paused {
        d.fill(cx - MARK / 2.0, cy - MARK / 2.0, MARK, MARK, MARK / 2.0, [0.0, 0.0, 0.0, 0.45]);
        for x in [cx - 22.0, cx + 8.0] {
            d.fill(x, cy - 28.0, 14.0, 56.0, 4.0, [1.0, 1.0, 1.0, 0.95]);
        }
    }
    if let Some(probe) = &v.probe {
        let line = d.text_fit(probe, &PROBE, DESIGN_W - 128.0);
        d.fill(48.0, 40.0, line.as_ref().map_or(0.0, |t| t.advance) + 32.0, 52.0, 14.0, [0.0, 0.0, 0.0, 0.55]);
        if let Some(t) = line {
            t.draw(d, 64.0, 75.0, 1.0);
        }
    }
    let a = v.bar.clamp(0.0, 1.0);
    if a <= 0.0 {
        return;
    }
    let band = SHADE_H / SHADE_BANDS as f32;
    for i in 0..SHADE_BANDS {
        let k = (i as f32 + 1.0) / SHADE_BANDS as f32;
        d.fill(0.0, DESIGN_H - SHADE_H + i as f32 * band, DESIGN_W, band + 1.0, 0.0, [0.0, 0.0, 0.0, SHADE_DARK * k * k * a]);
    }
    let track_w = DESIGN_W - 2.0 * EDGE;
    let ends_w = v.ends.as_ref().map_or(0.0, |e| d.text(e, &ENDS).map_or(0.0, |t| t.advance + 48.0));
    // the seek bar's picture stands where the title is: the title steps aside while it shows
    let title_a = if v.jump.is_some() && v.tile.is_some() { 0.0 } else { a };
    if let Some(t) = d.text_fit(v.title, &TITLE, track_w - ends_w).filter(|_| title_a > 0.0) {
        t.draw(d, EDGE, TITLE_BASE, title_a);
    }
    if let Some(ends) = &v.ends {
        text_right(d, ends, &ENDS, EDGE + track_w, TITLE_BASE, 0.85 * a);
    }
    d.fill(EDGE, TRACK_Y, track_w, TRACK_H, TRACK_H / 2.0, [1.0, 1.0, 1.0, 0.28 * a]);
    let Some(duration) = v.duration_ms.filter(|d| *d > 0) else {
        if let Some(t) = d.text(&clock_of(v.position_ms), &TIME) {
            t.draw(d, EDGE, TIMES_BASE, a);
        }
        return;
    };
    let done = (v.position_ms as f32 / duration as f32).clamp(0.0, 1.0);
    let knob_x = EDGE + done * track_w;
    d.fill(EDGE, TRACK_Y, done * track_w, TRACK_H, TRACK_H / 2.0, [1.0, 1.0, 1.0, a]);
    d.fill(knob_x - KNOB / 2.0, TRACK_Y + TRACK_H / 2.0 - KNOB / 2.0, KNOB, KNOB, KNOB / 2.0, [1.0, 1.0, 1.0, a]);
    if let Some(t) = d.text(&clock_of(v.position_ms), &TIME) {
        t.draw(d, EDGE, TIMES_BASE, a);
    }
    text_right(d, &left_of(v.position_ms, duration), &TIME, EDGE + track_w, TIMES_BASE, 0.85 * a);
    buttons(d, v, a);
    if let Some(jump) = &v.jump {
        if let Some(t) = d.text(jump, &PILL) {
            let w = t.advance + 2.0 * PILL_PAD;
            let x = (knob_x - w / 2.0).clamp(EDGE, EDGE + track_w - w);
            let y = TRACK_Y - 24.0 - PILL_H;
            d.fill(x, y, w, PILL_H, PILL_H / 2.0, [0.12, 0.12, 0.14, 0.82 * a]);
            t.draw(d, x + PILL_PAD, y + 39.0, a);
            if let Some(tile) = v.tile {
                // at most 400 × 225 (the web's 1.25 × 320 × 180), its own shape kept (a scope film is wider than tall)
                let scale = (super::trick::SHOWN_W / tile.w.max(1) as f32).min(super::trick::SHOWN_H / tile.h.max(1) as f32);
                let (tw, th) = (tile.w as f32 * scale, tile.h as f32 * scale);
                let tx = (knob_x - tw / 2.0).clamp(EDGE, EDGE + track_w - tw);
                let ty = y - TILE_GAP - th;
                d.fill(tx - TILE_RIM, ty - TILE_RIM, tw + 2.0 * TILE_RIM, th + 2.0 * TILE_RIM, 14.0, [0.0, 0.0, 0.0, 0.55 * a]);
                d.picture(tile, tx, ty, tw, th, a);
            }
        }
    }
}

/// the buttons, centred under the track between the two times
fn buttons(d: &mut Draw, v: &View, a: f32) {
    let texts: Vec<_> = v.buttons.iter().enumerate().map(|(i, label)| d.text(label, if v.focused == Some(i) { &BUTTON_FOCUSED } else { &BUTTON })).collect();
    let widths: Vec<f32> = texts.iter().map(|t| t.as_ref().map_or(0.0, |t| t.advance) + 2.0 * BUTTON_PAD).collect();
    let total = widths.iter().sum::<f32>() + BUTTON_GAP * widths.len().saturating_sub(1) as f32;
    let (mut x, y) = ((DESIGN_W - total) / 2.0, TIMES_BASE - 37.0);
    for (i, (text, w)) in texts.into_iter().zip(widths).enumerate() {
        let ink = if v.focused == Some(i) { [1.0, 1.0, 1.0, 0.96 * a] } else { [0.12, 0.12, 0.14, 0.62 * a] };
        d.fill(x, y, w, BUTTON_H, BUTTON_H / 2.0, ink);
        if let Some(text) = text {
            text.draw(d, x + BUTTON_PAD, y + 36.0, a);
        }
        x += w + BUTTON_GAP;
    }
}

/// where there is no video (the NAS, or `fake:` on the TV): a dull picture, so the bar is seen as it will be over a film
fn fake_picture(d: &mut Draw, title: &str) {
    let bands = 16;
    for i in 0..bands {
        let k = i as f32 / bands as f32;
        d.fill(0.0, k * DESIGN_H, DESIGN_W, DESIGN_H / bands as f32 + 1.0, 0.0, [0.16 + 0.10 * k, 0.20 + 0.06 * k, 0.28 - 0.08 * k, 1.0]);
    }
    d.fill(1180.0, 180.0, 420.0, 420.0, 210.0, [0.85, 0.62, 0.38, 0.55]);
    d.fill(0.0, 640.0, DESIGN_W, 440.0, 0.0, [0.10, 0.09, 0.08, 0.85]);
    text_centre(d, &format!("FakeMedia · {title}"), &PROBE, DESIGN_W / 2.0, 330.0, 0.35);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_read_as_minutes_and_seconds_and_hours_only_past_an_hour() {
        assert_eq!(clock_of(0), "0:00");
        assert_eq!(clock_of(2_232_400), "37:12");
        assert_eq!(clock_of(3_723_000), "1:02:03");
        assert_eq!(left_of(2_232_000, 7_080_000), "−1:20:48");
        assert_eq!(left_of(7_080_000, 7_080_000), "−0:00");
    }

    #[test]
    fn the_jump_pill_counts_in_seconds_then_minutes() {
        assert_eq!(jump_text(10_000), "+10 s");
        assert_eq!(jump_text(-30_000), "−30 s");
        assert_eq!(jump_text(300_000), "+5 min");
        assert_eq!(jump_text(-80_000), "−1 min 20 s");
    }

    #[test]
    fn the_end_time_is_written_the_french_way() {
        let at = Local { hour: 22, minute: 5, second: 0, weekday: 1, day: 30, month: 10 };
        assert_eq!(ends_text(&at, true).replace("ends at", "fin à"), "fin à 22 h 05");
        assert_eq!(ends_text(&at, false), "ends at 22:05");
    }
}
