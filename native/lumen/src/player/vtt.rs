//! WebVTT read into cues, as the web player reads it (app/src/lib/playerLogic.ts `parseVtt`, `cueAt`), a little more forgiving: a BOM, the
//! header and NOTE/STYLE blocks, cue settings after the end time, SRT's comma before the milliseconds, and the few entities subtitles use.

#[derive(Clone, Debug, PartialEq)]
pub struct Cue {
    /// ms into the file
    pub start: u64,
    pub end: u64,
    pub text: String,
}

/// "01:02:03.500", "02:03.500" or "02:03,500" in ms; none when it is not a time
fn stamp_ms(stamp: &str) -> Option<u64> {
    let stamp = stamp.trim().replace(',', ".");
    let (whole, fraction) = stamp.split_once('.').unwrap_or((&stamp, "0"));
    let mut total: u64 = 0;
    let parts: Vec<&str> = whole.split(':').collect();
    if parts.is_empty() || parts.len() > 3 {
        return None;
    }
    for part in parts {
        if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        total = total * 60 + part.parse::<u64>().ok()?;
    }
    if !fraction.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let ms = format!("{fraction:0<3}")[..3].parse::<u64>().ok()?;
    Some(total * 1000 + ms)
}

/// tags (<i>, <b>, <c.yellow>, <00:01.000>) out, and the entities subtitles use put back as letters
fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_tag = false;
    for c in text.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            _ if in_tag => {}
            _ => out.push(c),
        }
    }
    out.replace("&lt;", "<").replace("&gt;", ">").replace("&nbsp;", "\u{a0}").replace("&lrm;", "").replace("&rlm;", "").replace("&amp;", "&")
}

/// The cues of a WebVTT file, in order of their start, tags removed, empty ones dropped.
pub fn parse(text: &str) -> Vec<Cue> {
    let text = text.trim_start_matches('\u{feff}').replace("\r\n", "\n").replace('\r', "\n");
    let mut cues = Vec::new();
    for block in text.split("\n\n") {
        let lines: Vec<&str> = block.lines().collect();
        let Some(at) = lines.iter().position(|l| l.contains("-->")) else { continue };
        let (from, rest) = lines[at].split_once("-->").unwrap_or(("", ""));
        let to = rest.split_whitespace().next().unwrap_or("");
        let (Some(start), Some(end)) = (stamp_ms(from), stamp_ms(to)) else { continue };
        let body: Vec<String> = lines[at + 1..].iter().map(|l| plain(l).trim().to_string()).filter(|l| !l.is_empty()).collect();
        if !body.is_empty() && end > start {
            cues.push(Cue { start, end, text: body.join("\n") });
        }
    }
    cues.sort_by_key(|c| c.start);
    cues
}

/// Cues that start further back than this before `t` are not looked at: no subtitle stays up this long.
const LONGEST_CUE_MS: u64 = 60_000;

/// The cue showing at `t` ms, or none. When cues overlap, the one that started first, as the web player shows.
pub fn cue_at(cues: &[Cue], t: u64) -> Option<&Cue> {
    let after = cues.partition_point(|c| c.start <= t);
    let from = cues[..after].partition_point(|c| c.start + LONGEST_CUE_MS < t);
    cues[from..after].iter().find(|c| t < c.end)
}

/// where the cues reach, ms: the end of the last one
pub fn reach_ms(cues: &[Cue]) -> u64 {
    cues.iter().map(|c| c.end).max().unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "\u{feff}WEBVTT\r\nKind: captions\r\n\r\nNOTE made by Jellyfin\r\n\r\n1\r\n00:00:01.000 --> 00:00:02.500 position:10% align:start\r\n<i>Hello</i> &amp; welcome\r\n\r\n00:02.500 --> 00:04.000\r\n- Who are you?\r\n- <b>Nobody.</b>\r\n\r\n01:00:00.000 --> 01:00:01.000\r\n<c.yellow></c>\r\n\r\n2\r\n00:00:10,000 --> 00:00:12,000\r\nSRT style\r\n";

    #[test]
    fn a_file_reads_into_cues_with_its_tags_and_notes_left_out() {
        let cues = parse(FILE);
        assert_eq!(cues.len(), 3, "{cues:?}");
        assert_eq!(cues[0], Cue { start: 1000, end: 2500, text: "Hello & welcome".into() });
        assert_eq!(cues[1], Cue { start: 2500, end: 4000, text: "- Who are you?\n- Nobody.".into() });
        assert_eq!(cues[2].start, 10_000);
    }

    #[test]
    fn times_read_with_or_without_hours_and_short_fractions() {
        assert_eq!(stamp_ms("01:02:03.500"), Some(3_723_500));
        assert_eq!(stamp_ms("02:03.5"), Some(123_500));
        assert_eq!(stamp_ms("02:03"), Some(123_000));
        assert_eq!(stamp_ms("x:03.500"), None);
        assert_eq!(stamp_ms(""), None);
    }

    #[test]
    fn the_cue_at_a_time_is_the_one_showing_then_or_none() {
        let cues = parse(FILE);
        assert_eq!(cue_at(&cues, 999), None);
        assert_eq!(cue_at(&cues, 1000).map(|c| c.text.as_str()), Some("Hello & welcome"));
        assert_eq!(cue_at(&cues, 2499).map(|c| c.start), Some(1000));
        assert_eq!(cue_at(&cues, 2500).map(|c| c.start), Some(2500));
        assert_eq!(cue_at(&cues, 5000), None);
        assert_eq!(cue_at(&cues, 11_000).map(|c| c.text.as_str()), Some("SRT style"));
        assert_eq!(cue_at(&[], 0), None);
        assert_eq!(reach_ms(&cues), 12_000);
    }

    #[test]
    fn overlapping_cues_show_the_one_that_started_first_and_out_of_order_files_are_sorted() {
        let cues = parse("WEBVTT\n\n00:05.000 --> 00:06.000\nlater\n\n00:01.000 --> 00:08.000\nlong\n");
        assert_eq!(cues[0].text, "long");
        assert_eq!(cue_at(&cues, 5500).map(|c| c.text.as_str()), Some("long"));
    }

    #[test]
    fn a_broken_block_is_skipped_and_the_rest_read() {
        let cues = parse("WEBVTT\n\n00:xx.000 --> 00:02.000\nbad\n\n00:03.000 --> 00:02.000\nbackwards\n\n00:04.000 --> 00:05.000\ngood\n");
        assert_eq!(cues.iter().map(|c| c.text.as_str()).collect::<Vec<_>>(), ["good"]);
    }
}
