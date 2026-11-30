//! Subtitles: which track shows by itself (the web's rules, app/src/lib/playerLogic.ts `pickSubtitle`, ported with its tests), forced
//! tracks, a kept choice found again in another file, the audio track found by language in the pipeline's own order (spike e), the cue
//! laid out on at most two lines, and its drawing at the foot of the picture. docs/plans/native-films.md, P2.

use super::source::{Audio, Sub};
use super::vtt::Cue;
use crate::draw::{Draw, Style};
use crate::gfx::{DESIGN_H, DESIGN_W};
use crate::i18n::{t, ts};
use crate::layout::{self, Layout};
use crate::text::Shadow;

/// Each language with the other ways files name it (ISO 639-1, 639-2/B and /T, English names): Jellyfin says "fre", the pipeline may say
/// "fr" or "fra".
const LANGS: &[(&str, &[&str])] = &[
    ("fr", &["fre", "fra", "french", "français", "francais"]),
    ("en", &["eng", "english"]),
    ("de", &["ger", "deu", "german"]),
    ("es", &["spa", "spanish"]),
    ("it", &["ita", "italian"]),
    ("pt", &["por", "portuguese"]),
    ("nl", &["dut", "nld", "dutch"]),
    ("ja", &["jpn", "japanese"]),
    ("ko", &["kor", "korean"]),
    ("zh", &["chi", "zho", "chinese"]),
    ("ru", &["rus", "russian"]),
    ("sv", &["swe", "swedish"]),
    ("da", &["dan", "danish"]),
    ("no", &["nor", "nob", "nno", "norwegian"]),
    ("fi", &["fin", "finnish"]),
    ("pl", &["pol", "polish"]),
    ("tr", &["tur", "turkish"]),
    ("ar", &["ara", "arabic"]),
    ("hi", &["hin", "hindi"]),
];

/// One name per language ("fre", "fra", "fr-FR" are all "fr"); a name not in the list is kept as it is, in lower case.
pub fn lang_code(lang: &str) -> String {
    let lang = lang.trim().to_lowercase();
    let base = lang.split(['-', '_']).next().unwrap_or("");
    for (code, others) in LANGS {
        if base == *code || others.contains(&base) {
            return code.to_string();
        }
    }
    base.to_string()
}

pub fn same_lang(a: Option<&str>, b: Option<&str>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => !a.trim().is_empty() && lang_code(a) == lang_code(b),
        _ => false,
    }
}

fn is_french(lang: Option<&str>) -> bool {
    lang.is_some_and(|l| lang_code(l) == "fr")
}

fn is_english(lang: Option<&str>) -> bool {
    lang.is_some_and(|l| lang_code(l) == "en")
}

/// A subtitle choice kept for a film or series.
#[derive(Clone, Debug, PartialEq)]
pub enum Kept {
    Off,
    Track { index: u32, lang: Option<String> },
}

/// The kept track in this file: the same index when its language agrees, else a track in that language (another episode may number its
/// tracks differently), else the same index.
pub fn kept_track<'a>(subs: &'a [Sub], index: u32, lang: Option<&str>) -> Option<&'a Sub> {
    let same = subs.iter().find(|s| s.index == index);
    let lang = lang.filter(|l| !l.trim().is_empty());
    let Some(lang) = lang else { return same };
    let agrees = same.filter(|s| s.lang.is_none() || same_lang(s.lang.as_deref(), Some(lang)));
    let by_lang = || {
        let full = subs.iter().find(|s| !s.is_forced && same_lang(s.lang.as_deref(), Some(lang)));
        full.or_else(|| subs.iter().find(|s| same_lang(s.lang.as_deref(), Some(lang))))
    };
    agrees.or_else(by_lang).or(same)
}

/// The forced track to show when no full subtitles do: forced subtitles carry what is said in another language than the audio (a scene
/// in Russian in a French film), so they stay even with subtitles off. Only the one in the audio's language: it goes with that audio.
pub fn forced_for<'a>(subs: &'a [Sub], audio_lang: Option<&str>) -> Option<&'a Sub> {
    subs.iter().find(|s| s.is_forced && same_lang(s.lang.as_deref(), audio_lang))
}

/// The subtitles to show (the web's rules, app/src/lib/playerLogic.ts `pickSubtitle`): a choice kept for the series wins (a track, or
/// off); otherwise English on anything not in French (an unknown language counts as not French), and none on French. One addition to
/// the web's rules: where none would show, the forced track in the audio's language does (the web's list had no forced tracks).
pub fn pick<'a>(subs: &'a [Sub], audio_lang: Option<&str>, kept: Option<&Kept>) -> Option<&'a Sub> {
    match kept {
        Some(Kept::Off) => return forced_for(subs, audio_lang),
        Some(Kept::Track { index, lang }) => {
            if let Some(sub) = kept_track(subs, *index, lang.as_deref()) {
                return Some(sub);
            }
        }
        None => {}
    }
    if is_french(audio_lang) {
        return forced_for(subs, audio_lang);
    }
    let english = || subs.iter().filter(|s| !s.is_forced && is_english(s.lang.as_deref()));
    english().find(|s| s.is_default).or_else(|| english().next()).or_else(|| forced_for(subs, audio_lang))
}

/// The pipeline's index for an audio track of the source, found by language: the pipeline orders tracks its own way (spike e: the
/// pipeline had en=0, fr=1 where Jellyfin had fr=2, en=3). With two tracks in one language, the same one of them in order. None: the
/// pipeline names no languages, or not this one.
pub fn pipeline_audio(pipeline: &[Option<String>], audio: &[Audio], wanted: &Audio) -> Option<u32> {
    let lang = wanted.lang.as_deref()?;
    let nth = audio.iter().take_while(|a| a.index != wanted.index).filter(|a| same_lang(a.lang.as_deref(), Some(lang))).count();
    let matching: Vec<usize> = pipeline.iter().enumerate().filter(|(_, l)| same_lang(l.as_deref(), Some(lang))).map(|(i, _)| i).collect();
    matching.get(nth).or(matching.first()).map(|i| *i as u32)
}

/// The track's name in the menu: its label, else its language; forced ones say so.
pub fn sub_label(sub: &Sub) -> String {
    let base = if !sub.label.trim().is_empty() { sub.label.trim().to_string() } else { sub.lang.as_deref().map(str::to_uppercase).unwrap_or_else(|| "?".into()) };
    if sub.is_forced && !base.to_lowercase().contains("forc") {
        format!("{base} · {}", t("Forced"))
    } else {
        base
    }
}

/// What the Subtitles button says: the language, or Off.
pub fn sub_short(sub: Option<&Sub>) -> String {
    match sub {
        Some(s) => s.lang.as_deref().map(|l| lang_code(l).to_uppercase()).filter(|l| !l.is_empty()).unwrap_or_else(|| sub_label(s)),
        None => t("Off").to_string(),
    }
}

pub fn audio_label(audio: &Audio) -> String {
    if !audio.label.trim().is_empty() {
        audio.label.trim().to_string()
    } else {
        audio.lang.as_deref().map(str::to_uppercase).unwrap_or_else(|| "?".into())
    }
}

pub fn audio_short(audio: Option<&Audio>) -> String {
    audio.and_then(|a| a.lang.as_deref()).map(|l| lang_code(l).to_uppercase()).filter(|l| !l.is_empty()).unwrap_or_else(|| audio.map(audio_label).unwrap_or_default())
}

/// a timing step on the Timing row (Left/Right), seconds
pub const OFFSET_STEP_S: f64 = 0.25;
pub const OFFSET_MOST_S: f64 = 30.0;

/// The timing after a step, kept to the hundredth (the web's rounding)
pub fn stepped(offset: f64, by: f64) -> f64 {
    ((offset + by) * 100.0).round().clamp(-OFFSET_MOST_S * 100.0, OFFSET_MOST_S * 100.0) / 100.0
}

/// "In sync", "Earlier by 0.25 s" (positive: shown earlier), "Later by 1.50 s"
pub fn offset_text(offset: f64) -> String {
    if offset.abs() < 0.005 {
        return t("In sync").to_string();
    }
    let mut amount = format!("{:.2} s", offset.abs());
    if crate::i18n::french() {
        amount = amount.replace('.', ",").replace(' ', "\u{a0}");
    }
    if offset > 0.0 {
        ts("Earlier by %s", &amount)
    } else {
        ts("Later by %s", &amount)
    }
}

/// The cue's text at the time shown, the timing taken in (positive shows it earlier).
pub fn cue_text(cues: &[Cue], position_ms: u64, offset_s: f64) -> Option<&str> {
    let at = (position_ms as f64 + offset_s * 1000.0).max(0.0) as u64;
    super::vtt::cue_at(cues, at).map(|c| c.text.as_str())
}

pub const MOST_LINES: usize = 2;

/// A cue on at most two lines no wider than `max`: its own lines when there are one or two and they fit; else all its words wrapped
/// again, with "…" at the end of the second line if they still do not fit.
pub fn lines(width: &mut impl FnMut(&str) -> f32, text: &str, max: f32) -> Vec<String> {
    let own: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    if own.is_empty() {
        return Vec::new();
    }
    if own.len() <= MOST_LINES && own.iter().all(|l| width(l) <= max) {
        return own.iter().map(|l| l.to_string()).collect();
    }
    layout::wrap(width, &own.join(" "), max, MOST_LINES)
}

const SUB_SHADOW: [Shadow; 2] = [Shadow { drop: 2, blur: 6, strength: 0.95 }, Shadow { drop: 0, blur: 2, strength: 0.8 }];
pub const SUB_STYLE: Style = Style { px: 46, weight: "600", spacing_em: 0.0, feature: "", ink: [1.0, 1.0, 1.0], shadows: &SUB_SHADOW };
const SUB_LINE_H: f32 = 58.0;
pub const SUB_MAX_W: f32 = DESIGN_W - 2.0 * 220.0;
/// the last line's baseline with nothing under it
pub const SUB_LOW_BASE: f32 = DESIGN_H - 84.0;

/// The cue's lines, centred, the last one on `last_baseline`.
pub fn draw(d: &mut Draw, layout: &mut Layout, text: &str, last_baseline: f32, alpha: f32) {
    let shown = {
        let fonts = &d.fonts;
        lines(&mut |s: &str| layout.width(fonts, s, &SUB_STYLE), text, SUB_MAX_W)
    };
    let first = last_baseline - (shown.len().saturating_sub(1)) as f32 * SUB_LINE_H;
    for (n, line) in shown.iter().enumerate() {
        if let Some(tx) = d.text(line, &SUB_STYLE) {
            tx.draw(d, DESIGN_W / 2.0 - tx.advance / 2.0, first + n as f32 * SUB_LINE_H, alpha);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sub(index: u32, lang: Option<&str>, is_default: bool, is_forced: bool) -> Sub {
        Sub { index, label: String::new(), lang: lang.map(String::from), is_default, is_forced, at: format!("/{index}.vtt") }
    }

    fn picked(subs: &[Sub], audio: Option<&str>, kept: Option<&Kept>) -> Option<u32> {
        pick(subs, audio, kept).map(|s| s.index)
    }

    // the web's cases (docs/plans/player-build.md, task 2)
    #[test]
    fn english_on_anything_not_in_french_and_none_on_french() {
        let (en, fr) = (sub(1, Some("eng"), false, false), sub(2, Some("fre"), false, false));
        assert_eq!(picked(&[en.clone(), fr.clone()], Some("eng"), None), Some(1));
        assert_eq!(picked(&[en.clone()], Some("fre"), None), None);
        assert_eq!(picked(&[en.clone()], None, None), Some(1), "an unknown language is not French");
        assert_eq!(picked(&[en.clone()], Some("und"), None), Some(1));
        assert_eq!(picked(&[fr.clone()], Some("eng"), None), None, "no English");
        assert_eq!(picked(&[en.clone(), fr.clone()], Some("eng"), Some(&Kept::Off)), None);
        assert_eq!(picked(&[en.clone(), fr.clone()], Some("eng"), Some(&Kept::Track { index: 2, lang: None })), Some(2));
        assert_eq!(picked(&[en, fr], Some("fra"), None), None, "fra is French too");
    }

    #[test]
    fn the_default_english_track_comes_first() {
        let subs = [sub(1, Some("eng"), false, false), sub(2, Some("en"), true, false)];
        assert_eq!(picked(&subs, Some("jpn"), None), Some(2));
    }

    #[test]
    fn forced_tracks_show_where_full_subtitles_do_not_and_are_never_taken_for_full_ones() {
        let subs = [sub(3, Some("fre"), false, true), sub(4, Some("eng"), false, true), sub(5, Some("eng"), false, false)];
        assert_eq!(picked(&subs, Some("fre"), None), Some(3), "a French film keeps its forced French");
        assert_eq!(picked(&subs, Some("eng"), None), Some(5), "full English before forced English");
        assert_eq!(picked(&subs[..2], Some("eng"), None), Some(4), "only forced English: it shows");
        assert_eq!(picked(&subs, Some("fre"), Some(&Kept::Off)), Some(3), "off keeps the forced track");
        assert_eq!(picked(&subs[1..], Some("fre"), None), None, "no forced French on a French film: nothing");
        assert_eq!(picked(&subs, Some("ger"), Some(&Kept::Off)), None, "off on another language: forced tracks go with their own audio");
        assert_eq!(picked(&subs, Some("eng"), Some(&Kept::Off)), Some(4), "off on English: its forced English");
    }

    #[test]
    fn a_kept_choice_is_found_again_by_its_language_when_the_numbers_differ() {
        let subs = [sub(3, Some("eng"), false, false), sub(4, Some("fre"), false, false)];
        assert_eq!(kept_track(&subs, 4, Some("fra")).map(|s| s.index), Some(4));
        assert_eq!(kept_track(&subs, 4, Some("eng")).map(|s| s.index), Some(3), "index 4 is French here: the English one");
        assert_eq!(kept_track(&subs, 9, Some("fre")).map(|s| s.index), Some(4));
        assert_eq!(kept_track(&subs, 3, None).map(|s| s.index), Some(3));
        assert_eq!(kept_track(&subs, 9, Some("ger")).map(|s| s.index), None);
        assert_eq!(picked(&subs, Some("eng"), Some(&Kept::Track { index: 9, lang: Some("ger".into()) })), Some(3), "a kept track that is gone: the rules");
    }

    #[test]
    fn languages_have_one_name_each() {
        assert_eq!(lang_code("fre"), "fr");
        assert_eq!(lang_code("FRA"), "fr");
        assert_eq!(lang_code("fr-FR"), "fr");
        assert_eq!(lang_code("eng"), "en");
        assert_eq!(lang_code("und"), "und");
        assert!(same_lang(Some("ger"), Some("de")));
        assert!(!same_lang(Some(""), Some("")));
        assert!(!same_lang(None, Some("en")));
    }

    fn audio(index: u32, lang: &str) -> Audio {
        Audio { index, label: String::new(), lang: Some(lang.into()), is_default: false, ordinal: None }
    }

    #[test]
    fn the_audio_track_is_found_in_the_pipeline_by_its_language() {
        // the spike's file: Jellyfin fr=2, en=3; the pipeline en=0, fr=1
        let jf = [audio(2, "fre"), audio(3, "eng")];
        let pipeline = [Some("en".to_string()), Some("fr".to_string())];
        assert_eq!(pipeline_audio(&pipeline, &jf, &jf[0]), Some(1));
        assert_eq!(pipeline_audio(&pipeline, &jf, &jf[1]), Some(0));
        assert_eq!(pipeline_audio(&[None, None], &jf, &jf[1]), None);
        let two = [audio(1, "eng"), audio(2, "eng")];
        let p2 = [Some("eng".to_string()), Some("fre".to_string()), Some("eng".to_string())];
        assert_eq!(pipeline_audio(&p2, &two, &two[1]), Some(2), "the second English track is the second English one there");
    }

    #[test]
    fn the_timing_steps_by_a_quarter_second_and_reads_as_earlier_or_later() {
        assert_eq!(stepped(0.0, OFFSET_STEP_S), 0.25);
        assert_eq!(stepped(0.1, -OFFSET_STEP_S), -0.15);
        assert_eq!(stepped(29.9, 1.0), 30.0);
        assert_eq!(offset_text(0.0), "In sync");
        assert_eq!(offset_text(0.25), "Earlier by 0.25 s");
        assert_eq!(offset_text(-1.5), "Later by 1.50 s");
    }

    fn tens(s: &str) -> f32 {
        s.chars().count() as f32 * 10.0
    }

    #[test]
    fn a_cue_shows_on_two_lines_at_most() {
        assert_eq!(lines(&mut tens, "Hello", 200.0), ["Hello"]);
        assert_eq!(lines(&mut tens, "- Who?\n- Me.", 200.0), ["- Who?", "- Me."]);
        assert_eq!(lines(&mut tens, "one two three four five", 120.0), ["one two", "three four…"]);
        assert_eq!(lines(&mut tens, "a\nb\nc", 200.0), ["a b c"]);
        assert!(lines(&mut tens, " \n ", 200.0).is_empty());
    }

    #[test]
    fn the_cue_is_read_at_the_time_shown_with_the_timing_taken_in() {
        let cues = super::super::vtt::parse("WEBVTT\n\n00:10.000 --> 00:12.000\nHi\n");
        assert_eq!(cue_text(&cues, 9_800, 0.0), None);
        assert_eq!(cue_text(&cues, 9_800, 0.25), Some("Hi"), "earlier by 0.25 s");
        assert_eq!(cue_text(&cues, 12_100, -0.25), Some("Hi"), "later by 0.25 s");
    }

    #[test]
    fn labels_say_the_language_and_forced() {
        let mut s = sub(1, Some("fre"), false, true);
        assert_eq!(sub_label(&s), "FRE · Forced");
        s.label = "Français (forcés)".into();
        assert_eq!(sub_label(&s), "Français (forcés)");
        assert_eq!(sub_short(Some(&s)), "FR");
        assert_eq!(sub_short(None), "Off");
        assert_eq!(audio_short(Some(&audio(2, "eng"))), "EN");
    }
}
