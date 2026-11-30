//! The end of an episode and its intro, as the web player does them (app/src/lib/playerLogic.ts, app/src/screens/Player.tsx): the
//! next-episode card from the credits (an Outro segment) or 15 s before the end, its countdown and the next episode started by itself;
//! « Still there? » once three episodes in a row started with no key pressed; and Skip intro while an Intro segment plays.
//! The segments are Jellyfin's MediaSegments (10.10 and up, the Intro Skipper plugin fills them). Lot P3 of docs/plans/native-films.md.

use crate::draw::{Draw, Style};
use crate::gfx::{Tex, DESIGN_H, DESIGN_W};
use crate::i18n::t;
use serde_json::Value;

/// a run of episodes started one after another with no key pressed stops here and asks « Still there? »
pub const STILL_THERE_AFTER: u32 = 3;
/// with no credits marker, the card shows this long before the end and the next episode starts at the end
const CARD_BEFORE_END_S: f64 = 15.0;
/// with one, the next episode starts this long after the credits begin
const AFTER_CREDITS_S: f64 = 8.0;
/// Skip intro shows from the intro's start until this long before its end (a press then would skip almost nothing)
const INTRO_TAIL_S: f64 = 2.0;
const TICKS: f64 = 10_000_000.0;

/// Where the intro is and where the credits start, in seconds into the file.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Segments {
    pub intro: Option<(f64, f64)>,
    pub outro_start: Option<f64>,
}

/// Jellyfin's `/MediaSegments/{itemId}` answer (`{"Items":[{"Type":"Intro","StartTicks":…,"EndTicks":…}]}`): the first Outro with a
/// start, the first Intro that ends after it starts (lib/player.ts openStream).
pub fn segments_of(v: &Value) -> Segments {
    let items = v["Items"].as_array().cloned().unwrap_or_default();
    let ticks = |s: &Value, name: &str| s[name].as_f64().filter(|t| *t > 0.0);
    let outro_start = items.iter().filter(|s| s["Type"] == "Outro").find_map(|s| ticks(s, "StartTicks")).map(|t| t / TICKS);
    let intro = items.iter().filter(|s| s["Type"] == "Intro").find_map(|s| {
        let start = ticks(s, "StartTicks").unwrap_or(0.0);
        ticks(s, "EndTicks").filter(|end| *end > start).map(|end| (start / TICKS, end / TICKS))
    });
    Segments { intro, outro_start }
}

/// Whether Skip intro shows at `t` seconds into the video (playerLogic.ts inIntro).
pub fn in_intro(intro: Option<(f64, f64)>, t: f64) -> bool {
    intro.is_some_and(|(start, end)| t >= start && t < end - INTRO_TAIL_S)
}

/// When the card shows and when the next episode starts, in seconds into this one (playerLogic.ts countdownStart).
pub fn countdown(duration_s: f64, outro_start: Option<f64>) -> (f64, f64) {
    match outro_start {
        Some(o) if o > 0.0 && o < duration_s => (o, duration_s.min(o + AFTER_CREDITS_S)),
        _ => ((duration_s - CARD_BEFORE_END_S).max(0.0), duration_s),
    }
}

/// the whole seconds left on the countdown
pub fn seconds_left(next_at: f64, t: f64) -> u32 {
    (next_at - t).max(0.0).ceil() as u32
}

/// What the card shows.
pub struct Card<'a> {
    pub still_there: bool,
    pub seconds: u32,
    pub title: &'a str,
    pub still: Option<Tex>,
    /// 0: Play now (Keep watching), 1: Cancel
    pub focused: usize,
}

const EDGE: f32 = 96.0;
const CARD_W: f32 = 540.0;
const PAD: f32 = 28.0;
const STILL_W: f32 = CARD_W - 2.0 * PAD;
pub const STILL_H: f32 = STILL_W * 9.0 / 16.0;
pub const CARD_STILL_W: f32 = STILL_W;
const BUTTON_H: f32 = 54.0;
const BUTTON_PAD: f32 = 26.0;
/// the card and Skip intro sit this far above the bottom edge
const BOTTOM: f32 = 80.0;

const WHITE: [f32; 3] = [1.0, 1.0, 1.0];
const DARK: [f32; 3] = [0.07, 0.07, 0.09];
const WHEN: Style = Style { px: 24, weight: "500", spacing_em: 0.0, feature: "", ink: [0.82, 0.82, 0.86], shadows: &[] };
const NAME: Style = Style { px: 32, weight: "700", spacing_em: -0.01, feature: "", ink: WHITE, shadows: &[] };
const BUTTON: Style = Style { px: 26, weight: "600", spacing_em: 0.0, feature: "", ink: WHITE, shadows: &[] };
const BUTTON_FOCUSED: Style = Style { px: 26, weight: "600", spacing_em: 0.0, feature: "", ink: DARK, shadows: &[] };

fn button(d: &mut Draw, label: &str, focused: bool, x: f32, y: f32) -> f32 {
    let text = d.text(label, if focused { &BUTTON_FOCUSED } else { &BUTTON });
    let w = text.as_ref().map_or(0.0, |t| t.advance) + 2.0 * BUTTON_PAD;
    d.fill(x, y, w, BUTTON_H, BUTTON_H / 2.0, if focused { [1.0, 1.0, 1.0, 0.96] } else { [1.0, 1.0, 1.0, 0.16] });
    if let Some(text) = text {
        text.draw(d, x + BUTTON_PAD, y + 36.0, 1.0);
    }
    w
}

/// The card, bottom right: when, the next episode's name, its still, Play now (Keep watching) and Cancel.
pub fn draw_card(d: &mut Draw, c: &Card) {
    let h = PAD + 30.0 + 46.0 + 16.0 + STILL_H + 22.0 + BUTTON_H + PAD;
    let (x, y) = (DESIGN_W - EDGE - CARD_W, DESIGN_H - BOTTOM - h);
    d.fill(x, y, CARD_W, h, 30.0, [0.10, 0.10, 0.12, 0.92]);
    d.fill(x, y, CARD_W, h, 30.0, [1.0, 1.0, 1.0, 0.04]);
    let when = if c.still_there { t("Still there?").to_string() } else { format!("{} {} s", t("Next episode in"), c.seconds) };
    if let Some(tx) = d.text(&when, &WHEN) {
        tx.draw(d, x + PAD, y + PAD + 22.0, 1.0);
    }
    if let Some(tx) = d.text_fit(c.title, &NAME, CARD_W - 2.0 * PAD) {
        tx.draw(d, x + PAD, y + PAD + 30.0 + 36.0, 1.0);
    }
    let sy = y + PAD + 30.0 + 46.0 + 16.0;
    match c.still {
        Some(still) => d.picture(still, x + PAD, sy, STILL_W, STILL_H, 1.0),
        None => d.fill(x + PAD, sy, STILL_W, STILL_H, 16.0, [1.0, 1.0, 1.0, 0.08]),
    }
    let by = sy + STILL_H + 22.0;
    let first = if c.still_there { t("Keep watching") } else { t("Play now") };
    let w = button(d, first, c.focused == 0, x + PAD, by);
    button(d, t("Cancel"), c.focused == 1, x + PAD + w + 16.0, by);
}

/// Skip intro, bottom right, focused (OK presses it).
pub fn draw_skip(d: &mut Draw) {
    let label = t("Skip intro");
    let w = d.text(label, &BUTTON_FOCUSED).map_or(0.0, |t| t.advance) + 2.0 * BUTTON_PAD;
    button(d, label, true, DESIGN_W - EDGE - w, DESIGN_H - BOTTOM - BUTTON_H);
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // the cases of playerLogic.ts, one for one
    #[test]
    fn the_card_shows_at_the_credits_and_the_next_episode_starts_eight_seconds_later() {
        assert_eq!(countdown(2700.0, Some(2600.0)), (2600.0, 2608.0));
        assert_eq!(countdown(2700.0, Some(2695.0)), (2695.0, 2700.0), "never past the end");
    }

    #[test]
    fn with_no_credits_marker_the_card_shows_fifteen_seconds_before_the_end_and_the_next_starts_at_the_end() {
        assert_eq!(countdown(2700.0, None), (2685.0, 2700.0));
        assert_eq!(countdown(2700.0, Some(0.0)), (2685.0, 2700.0), "a marker at 0 is no marker");
        assert_eq!(countdown(2700.0, Some(2800.0)), (2685.0, 2700.0), "a marker past the end is no marker");
        assert_eq!(countdown(10.0, None), (0.0, 10.0));
    }

    #[test]
    fn skip_intro_shows_from_the_intros_start_until_two_seconds_before_its_end() {
        let intro = Some((60.0, 150.0));
        assert!(!in_intro(intro, 59.9));
        assert!(in_intro(intro, 60.0));
        assert!(in_intro(intro, 147.9));
        assert!(!in_intro(intro, 148.0));
        assert!(!in_intro(None, 100.0));
    }

    #[test]
    fn the_countdown_counts_whole_seconds_up() {
        assert_eq!(seconds_left(2608.0, 2600.0), 8);
        assert_eq!(seconds_left(2608.0, 2600.2), 8);
        assert_eq!(seconds_left(2608.0, 2610.0), 0);
    }

    #[test]
    fn jellyfins_segments_give_the_intro_and_where_the_credits_start() {
        let v = json!({"Items": [
            {"Type": "Recap", "StartTicks": 0, "EndTicks": 300_000_000},
            {"Type": "Intro", "StartTicks": 600_000_000, "EndTicks": 600_000_000},
            {"Type": "Intro", "StartTicks": 600_000_000, "EndTicks": 1_500_000_000u64},
            {"Type": "Outro", "StartTicks": 30_300_000_000u64, "EndTicks": 31_200_000_000u64}
        ]});
        assert_eq!(segments_of(&v), Segments { intro: Some((60.0, 150.0)), outro_start: Some(3030.0) });
        assert_eq!(segments_of(&json!({"Items": [{"Type": "Intro", "EndTicks": 900_000_000}]})).intro, Some((0.0, 90.0)), "an intro from the start");
        assert_eq!(segments_of(&json!({})), Segments::default());
    }
}
