// Text layout: one line fitted with an ellipsis, a paragraph wrapped to at most N lines with an ellipsis on the last one, and plugin labels
// cleared of emoji. Widths come from the native font (text.c shapes the line with HarfBuzz and gives its advance, without drawing it), and
// are kept, as are the wrapped lines; each line drawn is then one picture kept by Draw::text, so a still overview costs no shaping a frame.
// Settings uses fit and wrap too (settings_screen.rs). Films & series uses Layout (docs/plans/native-films.md, F4).
use crate::draw::{Draw, Style};
use crate::text::Fonts;
use std::collections::HashMap;

pub const ELLIPSIS: char = '…';
const WIDTHS_MOST: usize = 4000;
const WRAPS_MOST: usize = 400;

/// Only plain spaces and tabs break a line: the no-break spaces of French ("22 h 00", "95 %", « Amélie ») hold their words together.
fn breaks(c: char) -> bool {
    c == ' ' || c == '\t'
}

/// A mark that sits on the letter before it (a decomposed é is e + U+0301): a cut never falls just before one.
fn sits_on_the_letter_before(c: char) -> bool {
    matches!(c as u32, 0x0300..=0x036F | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0x20D0..=0x20FF | 0xFE20..=0xFE2F | 0xFE00..=0xFE0F | 0x200D)
}

/// The places a word may be cut, in chars: every char boundary except those before a mark on the letter.
fn cuts(chars: &[char]) -> Vec<usize> {
    (1..=chars.len()).filter(|&at| at == chars.len() || !sits_on_the_letter_before(chars[at])).collect()
}

fn trimmed(chars: &[char]) -> String {
    chars.iter().collect::<String>().trim_end().to_string()
}

/// The text as it is when it fits in `max`; else its longest start that fits with "…" after it; "" when not even "…" fits.
pub fn fit(width: &mut impl FnMut(&str) -> f32, text: &str, max: f32) -> String {
    if width(text) <= max {
        return text.to_string();
    }
    clamped(width, text, max)
}

/// The text with "…" after it, cut as short as it must be to fit in `max`.
fn clamped(width: &mut impl FnMut(&str) -> f32, text: &str, max: f32) -> String {
    let chars: Vec<char> = text.chars().collect();
    let cuts = cuts(&chars);
    let with_ellipsis = |at: usize| format!("{}{ELLIPSIS}", trimmed(&chars[..at]));
    let (mut lo, mut hi) = (0usize, cuts.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if width(&with_ellipsis(cuts[mid - 1])) <= max {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    if lo > 0 {
        return with_ellipsis(cuts[lo - 1]);
    }
    if width(&ELLIPSIS.to_string()) <= max {
        ELLIPSIS.to_string()
    } else {
        String::new()
    }
}

/// The longest start of a word too long for a line on its own (at least one letter), and the rest of it.
fn split_long_word(width: &mut impl FnMut(&str) -> f32, word: &str, max: f32) -> (String, String) {
    let chars: Vec<char> = word.chars().collect();
    let cuts = cuts(&chars);
    let (mut lo, mut hi) = (1usize, cuts.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if width(&chars[..cuts[mid - 1]].iter().collect::<String>()) <= max {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let at = cuts[lo - 1];
    (chars[..at].iter().collect(), chars[at..].iter().collect())
}

/// Words and paragraph ends ("\n") of the text, with runs of spaces and blank lines folded.
fn tokens(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for paragraph in text.split('\n') {
        let words: Vec<String> = paragraph.split(breaks).map(|w| w.trim_matches('\r')).filter(|w| !w.is_empty()).map(String::from).collect();
        if words.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push("\n".into());
        }
        out.extend(words);
    }
    out
}

/// The text cut into lines no wider than `max`, at spaces, a new line at each paragraph. A word wider than a line is cut where it reaches
/// the edge. Past `most` lines, the last one ends with "…" (the web's line clamp).
pub fn wrap(width: &mut impl FnMut(&str) -> f32, text: &str, max: f32, most: usize) -> Vec<String> {
    if most == 0 {
        return Vec::new();
    }
    let mut tokens = tokens(text);
    // each line with its paragraph and what joins it to the next line of that paragraph: a space, or nothing inside a word cut in two
    let mut lines: Vec<(String, usize, &str)> = Vec::new();
    let (mut line, mut paragraph, mut at) = (String::new(), 0, 0);
    while at < tokens.len() && lines.len() <= most {
        if tokens[at] == "\n" {
            if !line.is_empty() {
                lines.push((std::mem::take(&mut line), paragraph, " "));
            }
            paragraph += 1;
            at += 1;
            continue;
        }
        let next = if line.is_empty() { tokens[at].clone() } else { format!("{line} {}", tokens[at]) };
        if width(&next) <= max {
            line = next;
            at += 1;
        } else if !line.is_empty() {
            lines.push((std::mem::take(&mut line), paragraph, " "));
        } else {
            let (start, rest) = split_long_word(width, &tokens[at], max);
            lines.push((start, paragraph, ""));
            tokens[at] = rest;
        }
    }
    if !line.is_empty() {
        lines.push((line, paragraph, " "));
    }
    if lines.len() <= most && at >= tokens.len() {
        return lines.into_iter().map(|(l, _, _)| l).collect();
    }
    // the last line shown, with the rest of its paragraph after it, then cut to make room for the ellipsis
    let (mut last, last_paragraph, mut join) = lines[most - 1].clone();
    for (more, p, then) in &lines[most..] {
        if *p == last_paragraph {
            last = format!("{last}{join}{more}");
            join = then;
        }
    }
    if paragraph == last_paragraph {
        for token in tokens[at..].iter().take_while(|t| *t != "\n") {
            last = format!("{last}{join}{token}");
            join = " ";
        }
    }
    lines.truncate(most - 1);
    let mut shown: Vec<String> = lines.into_iter().map(|(l, _, _)| l).collect();
    shown.push(clamped(width, &last, max));
    shown
}

/// A label's drawn mark: a stroked path (24 × 24, as in vector.rs) shown before the words, in place of an emoji no TV font has.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mark {
    pub emoji: &'static str,
    pub path: &'static str,
}

/// The emoji plugin labels use that Lumen draws itself; every other emoji is dropped (`label`).
pub const MARKS: [Mark; 7] = [
    Mark { emoji: "⚡", path: "M13.5 2.5L5 13.5h6.5L10.5 21.5 19 10.5h-6.5z" },
    Mark { emoji: "🌙", path: "M19.5 14.5A8 8 0 1 1 9.5 4.5a6.5 6.5 0 0 0 10 10z" },
    Mark { emoji: "🚫", path: "M12 3a9 9 0 1 0 0 18a9 9 0 1 0 0-18zM5.6 5.6l12.8 12.8" },
    Mark { emoji: "🎬", path: "M4 9.5h16V19H4zM4 9.5l-.6-3.4 15.8-2.8.6 3.4zM7.8 5.6l2.6 3M12.7 4.7l2.6 3" },
    Mark { emoji: "📋", path: "M8 4.5H6v16h12v-16h-2M9 3h6v3H9zM9 11h6M9 15h6" },
    Mark { emoji: "⭐", path: "M12 3.5l2.6 5.6 6 .7-4.5 4.1 1.2 6-5.3-3-5.3 3 1.2-6-4.5-4.1 6-.7z" },
    Mark { emoji: "❌", path: "M6 6l12 12M18 6L6 18" },
];

/// A character shown as an emoji, which no TV font draws: pictographs, the symbols shown as emoji by default, skin tones, keycaps, tags
/// and the joiner between them. A symbol followed by U+FE0F is one too (`label`). Letters, accents, digits, « », – — · … and the TV's own
/// marks (✪ of the channel list, ★ ☆ of the ratings, ✓) are kept.
fn is_emoji(c: char) -> bool {
    matches!(c as u32,
        0x1F000..=0x1FAFF | 0x231A..=0x231B | 0x23E9..=0x23EC | 0x23F0 | 0x23F3 | 0x25FD..=0x25FE | 0x2614..=0x2615 | 0x2648..=0x2653
        | 0x267F | 0x2693 | 0x26A1 | 0x26AA..=0x26AB | 0x26BD..=0x26BE | 0x26C4..=0x26C5 | 0x26CE | 0x26D4 | 0x26EA | 0x26F2..=0x26F3
        | 0x26F5 | 0x26FA | 0x26FD | 0x2705 | 0x270A..=0x270B | 0x2728 | 0x274C | 0x274E | 0x2753..=0x2755 | 0x2757 | 0x2795..=0x2797
        | 0x27B0 | 0x27BF | 0x2B1B..=0x2B1C | 0x2B50 | 0x2B55 | 0xFE0E..=0xFE0F | 0x200D | 0x20E3 | 0xE0020..=0xE007F)
}

/// A plugin label made drawable: the first emoji Lumen has a mark for becomes `mark`, and every emoji is taken out of the words
/// ("⚡ Préparer" → the ⚡ mark and "Préparer", "🤫 Silence" → "Silence").
pub fn label(text: &str) -> (Option<Mark>, String) {
    let mut mark = None;
    let mut words = String::new();
    let mut rest = text;
    'scan: while let Some(c) = rest.chars().next() {
        if mark.is_none() {
            if let Some(m) = MARKS.into_iter().find(|m| rest.starts_with(m.emoji)) {
                mark = Some(m);
                rest = &rest[m.emoji.len()..];
                continue 'scan;
            }
        }
        rest = &rest[c.len_utf8()..];
        let shown_as_emoji = rest.starts_with('\u{fe0f}');
        if !is_emoji(c) && !shown_as_emoji {
            words.push(c);
        }
    }
    let folded = words.split(breaks).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
    (mark, folded)
}

/// Widths and wrapped lines, kept per style: what a Films & series screen holds to lay out its text.
#[derive(Default)]
pub struct Layout {
    widths: HashMap<String, f32>,
    wraps: HashMap<String, Vec<String>>,
}

fn style_key(style: &Style) -> String {
    format!("{}:{}:{}:{}", style.px, style.weight, style.spacing_em, style.feature)
}

impl Layout {
    pub fn new() -> Layout {
        Layout::default()
    }

    pub fn width(&mut self, fonts: &Fonts, text: &str, style: &Style) -> f32 {
        measured(&mut self.widths, fonts, text, style)
    }

    pub fn fit(&mut self, fonts: &Fonts, text: &str, style: &Style, max: f32) -> String {
        fit(&mut |s: &str| measured(&mut self.widths, fonts, s, style), text, max)
    }

    pub fn wrap(&mut self, fonts: &Fonts, text: &str, style: &Style, max: f32, most: usize) -> Vec<String> {
        let key = format!("{}:{}:{}:{}", style_key(style), max, most, text);
        if let Some(lines) = self.wraps.get(&key) {
            return lines.clone();
        }
        let lines = wrap(&mut |s: &str| measured(&mut self.widths, fonts, s, style), text, max, most);
        if self.wraps.len() > WRAPS_MOST {
            self.wraps.clear();
        }
        self.wraps.insert(key, lines.clone());
        lines
    }

    /// The text wrapped to `most` lines and drawn from the first baseline down, a line every `line_h`; gives the lines drawn.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_wrapped(&mut self, d: &mut Draw, text: &str, style: &Style, x: f32, baseline: f32, line_h: f32, max: f32, most: usize, alpha: f32) -> usize {
        let lines = self.wrap(&d.fonts, text, style, max, most);
        for (n, line) in lines.iter().enumerate() {
            if let Some(t) = d.text(line, style) {
                t.draw(d, x, baseline + n as f32 * line_h, alpha);
            }
        }
        lines.len()
    }
}

fn measured(widths: &mut HashMap<String, f32>, fonts: &Fonts, text: &str, style: &Style) -> f32 {
    let key = format!("{}:{}", style_key(style), text);
    if let Some(w) = widths.get(&key) {
        return *w;
    }
    let w = fonts.width(text, style.px, style.weight, style.spacing_em * style.px as f32, style.feature).unwrap_or(0.0);
    if widths.len() > WIDTHS_MOST {
        widths.clear();
    }
    widths.insert(key, w);
    w
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ten pixels a letter, marks on a letter none, as a fixed-width font would measure
    fn tens(text: &str) -> f32 {
        text.chars().filter(|c| !sits_on_the_letter_before(*c)).count() as f32 * 10.0
    }

    fn wrapped(text: &str, max: f32, most: usize) -> Vec<String> {
        wrap(&mut tens, text, max, most)
    }

    #[test]
    fn a_line_that_fits_is_kept_and_one_too_long_ends_with_an_ellipsis() {
        assert_eq!(fit(&mut tens, "Dune", 40.0), "Dune");
        assert_eq!(fit(&mut tens, "Dune deuxième partie", 100.0), "Dune deux…");
        assert_eq!(fit(&mut tens, "Le Comte de Monte-Cristo", 70.0), "Le Com…");
        assert_eq!(fit(&mut tens, "Le Comte", 40.0), "Le…", "the space before the ellipsis is dropped");
        assert_eq!(fit(&mut tens, "Dune", 10.0), "…");
        assert_eq!(fit(&mut tens, "Dune", 5.0), "");
    }

    #[test]
    fn lines_break_at_spaces_and_each_fits() {
        let lines = wrapped("Paul Atreides s'allie à Chani et aux Fremen", 200.0, 10);
        assert_eq!(lines, ["Paul Atreides", "s'allie à Chani et", "aux Fremen"]);
        assert!(lines.iter().all(|l| tens(l) <= 200.0));
    }

    #[test]
    fn past_the_last_line_the_rest_ends_with_an_ellipsis() {
        let text = "Un jeune homme part à la recherche de son père dans un désert sans fin, où rien ne pousse et où tout se paie";
        let lines = wrapped(text, 200.0, 3);
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0], "Un jeune homme part");
        assert!(lines[2].ends_with('…'), "{:?}", lines);
        assert!(tens(&lines[2]) <= 200.0);
        assert_eq!(wrapped("Trois mots seulement", 300.0, 3), ["Trois mots seulement"], "no ellipsis when it all fits");
        assert_eq!(wrapped("un deux trois", 50.0, 3), ["un", "deux", "trois"], "no ellipsis when the last line is the end");
    }

    #[test]
    fn the_last_line_has_its_ellipsis_even_when_its_words_fit_exactly() {
        let lines = wrapped("aaaa bbbb cccc dddd", 40.0, 2);
        assert_eq!(lines, ["aaaa", "bbb…"]);
    }

    #[test]
    fn accents_count_as_one_letter_and_a_cut_never_parts_a_letter_from_its_accent() {
        assert_eq!(wrapped("élève été à Noël", 110.0, 5), ["élève été à", "Noël"]);
        let decomposed = "Ame\u{301}lie Poulain";
        assert_eq!(tens(decomposed), 140.0);
        let cut = fit(&mut tens, decomposed, 40.0);
        assert_eq!(cut, "Ame\u{301}…");
        let cut = fit(&mut tens, "ae\u{301}\u{301}b", 30.0);
        assert!(!cut.starts_with("ae…"), "{cut:?}");
    }

    #[test]
    fn no_break_spaces_hold_their_words_together() {
        assert_eq!(wrapped("Fin à 22\u{a0}h\u{a0}00 ce soir", 100.0, 5), ["Fin à", "22\u{a0}h\u{a0}00 ce", "soir"]);
        assert_eq!(wrapped("Noté 95\u{202f}% par la presse", 80.0, 5), ["Noté", "95\u{202f}% par", "la", "presse"]);
    }

    #[test]
    fn a_word_wider_than_a_line_is_cut_at_the_edge() {
        assert_eq!(wrapped("Supercalifragilistique!", 100.0, 5), ["Supercalif", "ragilistiq", "ue!"]);
        assert_eq!(wrapped("à Anticonstitutionnellement non", 100.0, 5), ["à", "Anticonsti", "tutionnell", "ement non"]);
        assert_eq!(wrapped("Anticonstitutionnellement", 100.0, 2), ["Anticonsti", "tutionnel…"]);
        assert_eq!(wrapped("abc", 5.0, 2).len(), 2, "a line narrower than one letter still moves on");
    }

    #[test]
    fn paragraphs_start_a_new_line_and_spaces_fold() {
        assert_eq!(wrapped("Saison 1.\n\nUne  famille   unie.\r\n", 300.0, 5), ["Saison 1.", "Une famille unie."]);
        assert_eq!(wrapped("Saison 1.\nUne famille unie. Un drame.", 300.0, 2), ["Saison 1.", "Une famille unie. Un drame."]);
        assert_eq!(wrapped("Saison 1.\nÉpisode 2.\nFin.", 300.0, 2), ["Saison 1.", "Épisode 2.…"], "a paragraph left out still shows the ellipsis");
        assert!(wrapped("   ", 100.0, 3).is_empty());
        assert!(wrapped("Texte", 100.0, 0).is_empty());
    }

    #[test]
    fn plugin_labels_keep_a_mark_for_known_emoji_and_drop_the_others() {
        let (mark, words) = label("⚡ Préparer");
        assert_eq!((mark.map(|m| m.emoji), words.as_str()), (Some("⚡"), "Préparer"));
        let (mark, words) = label("🌙 Cette nuit");
        assert_eq!((mark.map(|m| m.emoji), words.as_str()), (Some("🌙"), "Cette nuit"));
        assert_eq!(label("🤫 Silence"), (None, "Silence".into()));
        assert_eq!(label("Pas pour moi 🚫").0.map(|m| m.emoji), Some("🚫"));
        assert_eq!(label("Pas pour moi 🚫").1, "Pas pour moi");
        assert_eq!(label("⚡ Prepare now or 🌙 tonight").1, "Prepare now or tonight", "one mark, the other emoji goes");
        assert_eq!(label("❤️ 👍🏽 Top").1, "Top", "colour and skin-tone modifiers go with their emoji");
        assert_eq!(label("👨‍👩‍👧 Famille").1, "Famille", "a joined emoji goes whole");
        assert_eq!(label("« Amélie » – 2001 · ✪ TNT"), (None, "« Amélie » – 2001 · ✪ TNT".into()), "letters and the TV's marks stay");
        assert_eq!(label("Noté ★ 4,5 ✓"), (None, "Noté ★ 4,5 ✓".into()));
        assert_eq!(label("⚡️ Maintenant").1, "Maintenant", "the emoji form of a mark is one mark");
    }

    #[test]
    fn every_mark_draws_as_a_path() {
        for m in MARKS {
            assert!(m.path.starts_with('M'), "{}", m.emoji);
            assert!(!crate::vector::stroke(m.path, 24.0, 24, 2.0).iter().all(|&a| a == 0), "{} draws nothing", m.emoji);
        }
    }
}
