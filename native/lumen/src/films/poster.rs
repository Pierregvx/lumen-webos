// A poster on a row (the web's components/Poster.tsx): its picture at the size it is drawn, or its name on a colour until the picture
// comes (or when it has none); a request's state in the top right corner, « 4K » in the top left, the score given in the bottom right, a
// release date in the bottom left, and how far through a title begun along its foot. The focused one grows and has a white ring.
use super::images::{Images, Kind};
use super::library::Card;
use super::rows::{FOCUS_SCALE, POSTER_H, POSTER_W};
use super::sheet::poster_quality;
use crate::draw::{Draw, Style};
use crate::gfx::Tex;
use crate::i18n::{later, t};
use crate::layout::Layout;
use lumen_plugin_api::Availability;

const BG: [f32; 4] = [0.133, 0.149, 0.227, 1.0];
const NAME: Style = Style { px: 22, weight: "700", spacing_em: 0.0, feature: "", ink: [1.0, 1.0, 1.0], shadows: &[] };
const BADGE: Style = Style { px: 20, weight: "700", spacing_em: 0.0, feature: "", ink: [1.0, 1.0, 1.0], shadows: &[] };
const MINE: Style = Style { ink: [1.0, 0.824, 0.478], ..BADGE };
const DARK_PILL: [f32; 4] = [0.02, 0.027, 0.059, 0.78];
const BADGE_H: f32 = 30.0;

/// A request's word on its poster, and its colour: Requested, To approve, Declined, 37 %, Available. None for a library title.
pub fn badge(card: &Card) -> Option<(String, [f32; 4])> {
    let k = card.catalog.as_ref()?;
    Some(match k.availability {
        Availability::None if k.declined => (t("Declined").into(), [0.725, 0.11, 0.11, 0.92]),
        Availability::None => return None,
        Availability::Requested if k.pending_approval => (t("To approve").into(), [0.388, 0.4, 0.945, 0.92]),
        Availability::Requested => (t("Requested").into(), [0.388, 0.4, 0.945, 0.92]),
        Availability::Downloading => (format!("{}\u{a0}%", k.percent.unwrap_or(0.0).round() as i64), [0.851, 0.467, 0.024, 0.92]),
        Availability::Available => (t("Available").into(), [0.086, 0.639, 0.29, 0.92]),
    })
}

/// « 18 Nov 2027 » from « 2027-11-18 », for the corner of a title not out yet
pub fn short_date(iso: &str) -> Option<String> {
    const MONTHS: [&str; 12] = [
        later("Jan"), later("Feb"), later("Mar"), later("Apr"), later("May"), later("Jun"),
        later("Jul"), later("Aug"), later("Sep"), later("Oct"), later("Nov"), later("Dec"),
    ];
    let (y, rest) = iso.split_once('-')?;
    let (m, d) = rest.split_once('-')?;
    let month = MONTHS.get(m.parse::<usize>().ok()?.checked_sub(1)?)?;
    let day: u32 = d.get(..2).unwrap_or(d).parse().ok()?;
    Some(format!("{day} {} {y}", t(month)))
}

fn pill(d: &mut Draw, text: &str, style: &Style, x: f32, y: f32, right: bool, ink: [f32; 4]) {
    let Some(words) = d.text(text, style) else { return };
    let w = words.advance + 20.0;
    let left = if right { x - w } else { x };
    d.fill(left, y, w, BADGE_H, BADGE_H / 2.0, ink);
    words.draw(d, left + 10.0, y + 22.0, 1.0);
}

/// Draws a poster with its top left corner at `x`, `y` (its unfocused place); `focus` 0..1 grows it.
pub fn draw(d: &mut Draw, layout: &mut Layout, images: &mut Images<Tex>, card: &Card, x: f32, y: f32, focus: f32) {
    let scale = 1.0 + (FOCUS_SCALE - 1.0) * focus;
    let (w, h) = (POSTER_W * scale, POSTER_H * scale);
    let (x, y) = (x - (w - POSTER_W) / 2.0, y - (h - POSTER_H) / 2.0);
    if focus > 0.0 {
        d.fill(x - 4.0, y - 4.0, w + 8.0, h + 8.0, 20.0, [1.0, 1.0, 1.0, focus]);
    }
    let picture = card.poster.as_deref().and_then(|url| images.get(url, Kind::Poster, POSTER_W, POSTER_H, FOCUS_SCALE));
    match picture {
        Some(p) => d.picture(p, x, y, w, h, 1.0),
        None => {
            d.fill(x, y, w, h, 16.0, BG);
            let lines = layout.wrap(&d.fonts, &card.title, &NAME, w - 24.0, 4);
            let top = y + h / 2.0 - lines.len() as f32 * 13.0;
            for (k, line) in lines.iter().enumerate() {
                if let Some(text) = d.text(line, &NAME) {
                    text.draw(d, x + (w - text.advance) / 2.0, top + 20.0 + k as f32 * 26.0, 1.0);
                }
            }
        }
    }
    if let Some((words, ink)) = badge(card) {
        pill(d, &words, &BADGE, x + w - 10.0, y + 10.0, true, ink);
    }
    if let Some(q) = poster_quality(card.quality()) {
        pill(d, q, &BADGE, x + 10.0, y + 10.0, false, DARK_PILL);
    }
    let progress = card.progress();
    let foot = y + h - 10.0 - BADGE_H - if progress.is_some() { 18.0 } else { 0.0 };
    if let Some(score) = card.mine() {
        pill(d, &format!("★ {}", score.round() as i64), &MINE, x + w - 10.0, foot, true, DARK_PILL);
    }
    if let Some(date) = card.release().and_then(short_date) {
        pill(d, &date, &BADGE, x + 10.0, foot, false, DARK_PILL);
    }
    if let Some(p) = progress {
        let (bx, bw) = (x + 12.0, w - 24.0);
        d.fill(bx, y + h - 18.0, bw, 6.0, 3.0, [1.0, 1.0, 1.0, 0.3]);
        d.fill(bx, y + h - 18.0, bw * p.clamp(0.0, 1.0), 6.0, 3.0, [1.0, 1.0, 1.0, 1.0]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_plugin_api::Title;

    #[test]
    fn a_requests_state_is_said_on_its_poster() {
        let mut t = Title { tmdb_id: "1".into(), ..Title::default() };
        assert_eq!(badge(&Card::of_title(&t)), None);
        t.declined = true;
        assert_eq!(badge(&Card::of_title(&t)).unwrap().0, "Declined");
        t.availability = Availability::Downloading;
        t.percent = Some(41.6);
        assert_eq!(badge(&Card::of_title(&t)).unwrap().0, "42\u{a0}%");
        t.availability = Availability::Requested;
        t.pending_approval = true;
        assert_eq!(badge(&Card::of_title(&t)).unwrap().0, "To approve");
        assert_eq!(badge(&Card::default()), None);
    }

    #[test]
    fn a_release_date_is_short() {
        assert_eq!(short_date("2027-11-18").as_deref(), Some("18 Nov 2027"));
        assert_eq!(short_date("2027-03-01T00:00:00Z").as_deref(), Some("1 Mar 2027"));
        assert_eq!(short_date("soon"), None);
    }
}
