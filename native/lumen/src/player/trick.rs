//! The seek bar's picture (lot P4): while Left/Right presses add up a jump, the picture of the time it aims at shows over the jump pill, as
//! the web player shows Jellyfin's (app/src/lib/trickplay.ts tileAt). Only one picture is ever fetched, never a sheet: a plugin's sheets
//! (`Play::trickplay`, plugin API v2) answer `{sheets}/{n}.jpg?tile={k}` with picture k of sheet n alone, at most 320 × 180 (Ciné Pierro's
//! server cuts it out). A source with no sheets gives no picture, and the pill shows alone. Jellyfin's own trickplay is not used: it serves
//! only whole sheets (3200 × 1800, about 25 MB once decoded, for one picture of 320 × 180), and the TV's decoder cannot decode at a
//! reduced size, so a jump would cost a sheet's memory and a few hundred milliseconds of the pictures' worker each time it crossed one.
//! The pictures go through the player's own `films::images::Images` (the plugin signs them: `picture_headers`), let go when it closes.

use lumen_plugin_api::Trickplay;

/// how the picture is drawn over the pill: 1.25 × 320 × 180, as the web's THUMB_SCALE
pub const SHOWN_W: f32 = 400.0;
pub const SHOWN_H: f32 = 225.0;
/// the size asked of the pictures' cache: the server's tile
pub const TILE_W: f32 = 320.0;
pub const TILE_H: f32 = 180.0;

/// The picture's place for `ms` into the title: its number (0 first), the last one past the end
pub fn index_at(t: &Trickplay, ms: u64) -> Option<u32> {
    if t.count == 0 || t.interval_ms == 0 || t.cols == 0 || t.rows == 0 {
        return None;
    }
    Some(((ms / t.interval_ms as u64).min(t.count as u64 - 1)) as u32)
}

/// Picture `i`'s address: its sheet's, with the tile asked
pub fn url_of(t: &Trickplay, i: u32) -> String {
    let per_sheet = t.cols * t.rows;
    format!("{}/{}.jpg?tile={}", t.sheets.trim_end_matches('/'), i / per_sheet, i % per_sheet)
}

/// The pictures fetched ahead while a jump is pending: the next 10 s press each way, and a 30 s one (the fast keys) in the jump's direction.
/// The one shown is not among them.
pub fn neighbours(t: &Trickplay, i: u32, going_back: bool) -> Vec<u32> {
    let step = |ms: u64| (ms.div_ceil(t.interval_ms.max(1) as u64)).max(1) as i64;
    let far = if going_back { -step(30_000) } else { step(30_000) };
    let mut out = Vec::new();
    for d in [step(10_000), -step(10_000), far] {
        let j = i as i64 + d;
        if j >= 0 && j < t.count as i64 && j != i as i64 && !out.contains(&(j as u32)) {
            out.push(j as u32);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sheets() -> Trickplay {
        Trickplay { width: 320, height: 180, cols: 10, rows: 10, count: 738, interval_ms: 10_000, sheets: "http://cine.example:8787/api/tv/v1/play/AbC/trickplay".into() }
    }

    #[test]
    fn the_picture_of_a_time_is_on_its_sheet_at_its_place() {
        let t = sheets();
        assert_eq!(index_at(&t, 0), Some(0));
        assert_eq!(index_at(&t, 2_262_000), Some(226));
        assert_eq!(url_of(&t, 226), "http://cine.example:8787/api/tv/v1/play/AbC/trickplay/2.jpg?tile=26");
        assert_eq!(index_at(&t, 99_999_000), Some(737), "past the end: the last picture");
        assert_eq!(url_of(&t, 737), "http://cine.example:8787/api/tv/v1/play/AbC/trickplay/7.jpg?tile=37");
        assert_eq!(index_at(&Trickplay { count: 0, ..t }, 1000), None);
    }

    #[test]
    fn the_next_press_each_way_and_a_fast_one_ahead_are_fetched_first() {
        let t = sheets();
        assert_eq!(neighbours(&t, 226, false), vec![227, 225, 229]);
        assert_eq!(neighbours(&t, 226, true), vec![227, 225, 223]);
        assert_eq!(neighbours(&t, 0, true), vec![1], "nothing before the first");
        assert_eq!(neighbours(&t, 737, false), vec![736], "nothing after the last");
        let fine = Trickplay { interval_ms: 2000, ..t };
        assert_eq!(neighbours(&fine, 100, false), vec![105, 95, 115]);
    }
}
