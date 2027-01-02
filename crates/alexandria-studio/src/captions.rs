//! Captions: timed lines of text, read from WebVTT or SubRip and written as
//! WebVTT.
//!
//! Files come from anywhere, so reading keeps only times and plain text. Styles,
//! positions and markup are dropped, and nothing a file says reaches a page as
//! anything but text.

use serde::{Deserialize, Serialize};

use crate::{Error, Result};

/// Four hours of fast speech is well under this.
pub const MAX_BYTES: usize = 2 * 1024 * 1024;
const MAX_CUES: usize = 20_000;
const MAX_TRACKS: usize = 40;
const MAX_CUE_CHARS: usize = 1_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cue {
    pub start_ms: u32,
    pub end_ms: u32,
    /// Plain text. Line breaks are the author's.
    pub text: String,
}

/// The captions of a video in one language: a WebVTT file in the content store.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Track {
    /// A language tag such as `hi` or `pt-BR`.
    pub lang: String,
    pub cid: String,
}

/// Reads WebVTT or SubRip. Cues come back in order of time.
pub fn parse(file: &str) -> Result<Vec<Cue>> {
    if file.len() > MAX_BYTES {
        return Err(Error::Invalid("The caption file is too large".into()));
    }
    let mut cues = Vec::new();
    let mut lines = file.trim_start_matches('\u{feff}').lines();
    while let Some(line) = lines.next() {
        let Some((start_ms, end_ms)) = times(line) else {
            continue;
        };
        let text: Vec<String> = lines
            .by_ref()
            .take_while(|line| !line.trim().is_empty())
            .map(plain)
            .filter(|line| !line.is_empty())
            .collect();
        let text = text.join("\n");
        if text.is_empty() || end_ms <= start_ms {
            continue;
        }
        if cues.len() == MAX_CUES || text.chars().count() > MAX_CUE_CHARS {
            return Err(Error::Invalid("The caption file is too large".into()));
        }
        cues.push(Cue {
            start_ms,
            end_ms,
            text,
        });
    }
    if cues.is_empty() {
        return Err(Error::Invalid(
            "No captions were found in this file. Choose a .vtt or .srt file".into(),
        ));
    }
    cues.sort_by_key(|cue| (cue.start_ms, cue.end_ms));
    Ok(cues)
}

/// The cues as a WebVTT file. `parse` reads back the same cues.
pub fn to_webvtt(cues: &[Cue]) -> String {
    let mut file = String::from("WEBVTT\n");
    for cue in cues {
        let text = cue
            .text
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;");
        file.push_str(&format!(
            "\n{} --> {}\n{text}\n",
            stamp(cue.start_ms),
            stamp(cue.end_ms)
        ));
    }
    file
}

/// Whether `lang` is shaped like a language tag.
pub fn is_language(lang: &str) -> bool {
    let mut parts = lang.split('-');
    let first = parts.next().unwrap_or_default();
    lang.len() <= 35
        && (2..=3).contains(&first.len())
        && first.bytes().all(|b| b.is_ascii_lowercase())
        && parts.all(|p| (1..=8).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_alphanumeric()))
}

/// What a signed course may say about captions.
pub fn validate(tracks: &[Track]) -> Result<()> {
    let mut seen = std::collections::BTreeSet::new();
    let fine = tracks.iter().all(|track| {
        is_language(&track.lang)
            && seen.insert(track.lang.as_str())
            && track.cid.len() == 64
            && track.cid.bytes().all(|b| b.is_ascii_hexdigit())
    });
    if fine && tracks.len() <= MAX_TRACKS {
        Ok(())
    } else {
        Err(Error::Invalid("The captions list is not valid".into()))
    }
}

pub fn from_json(json: Option<String>) -> Vec<Track> {
    json.and_then(|json| serde_json::from_str(&json).ok())
        .unwrap_or_default()
}

/// `None` when there are no captions, as the column stores it.
pub fn to_json(tracks: &[Track]) -> Result<Option<String>> {
    if tracks.is_empty() {
        return Ok(None);
    }
    Ok(Some(serde_json::to_string(tracks)?))
}

fn times(line: &str) -> Option<(u32, u32)> {
    let (start, rest) = line.split_once("-->")?;
    Some((
        milliseconds(start.trim())?,
        milliseconds(rest.split_whitespace().next()?)?,
    ))
}

/// `[hh:]mm:ss.mmm`, with the comma SubRip uses also accepted.
fn milliseconds(stamp: &str) -> Option<u32> {
    let (clock, fraction) = stamp.split_once(['.', ','])?;
    if fraction.len() != 3 {
        return None;
    }
    let mut seconds: u32 = 0;
    let parts: Vec<&str> = clock.split(':').collect();
    if !(2..=3).contains(&parts.len()) {
        return None;
    }
    for part in parts {
        seconds = seconds
            .checked_mul(60)?
            .checked_add(part.parse::<u32>().ok()?)?;
    }
    seconds
        .checked_mul(1000)?
        .checked_add(fraction.parse().ok()?)
}

fn stamp(ms: u32) -> String {
    let (seconds, ms) = (ms / 1000, ms % 1000);
    format!(
        "{:02}:{:02}:{:02}.{ms:03}",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60
    )
}

/// A line without its tags, with the characters its escapes stand for.
fn plain(line: &str) -> String {
    let mut text = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(open) = rest.find('<') {
        text.push_str(&rest[..open]);
        // A lone "<" is text, as in "x < 3".
        let tag = &rest[open + 1..];
        let named = tag.starts_with(|c: char| c == '/' || c.is_ascii_alphanumeric());
        match tag.find('>') {
            Some(close) if named => rest = &tag[close + 1..],
            _ => {
                text.push('<');
                rest = tag;
            }
        }
    }
    text.push_str(rest);
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .trim()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cue(start_ms: u32, end_ms: u32, text: &str) -> Cue {
        Cue {
            start_ms,
            end_ms,
            text: text.into(),
        }
    }

    #[test]
    fn webvtt_and_subrip_give_the_same_cues() {
        let vtt = "\u{feff}WEBVTT - Lesson 1\n\nSTYLE\n::cue { color: red }\n\nNOTE made by hand\n\nintro\n00:01.000 --> 00:02.500 align:start position:0%\n<v Asha>Sales <i>rose</i>.\n\n00:00:03.000 --> 00:00:04.000\nWhy?\nOne guess.\n";
        let srt = "1\r\n00:00:01,000 --> 00:00:02,500\r\nSales <b>rose</b>.\r\n\r\n2\r\n00:00:03,000 --> 00:00:04,000\r\nWhy?\r\nOne guess.\r\n";
        let cues = vec![
            cue(1000, 2500, "Sales rose."),
            cue(3000, 4000, "Why?\nOne guess."),
        ];
        assert_eq!(parse(vtt).unwrap(), cues);
        assert_eq!(parse(srt).unwrap(), cues);
    }

    #[test]
    fn what_is_written_reads_back_the_same_in_any_script() {
        let cues = vec![
            cue(0, 1, "x < 3 && y > 2"),
            cue(3_600_000, 3_661_042, "बिक्री बढ़ी।\nفروخت بڑھی۔"),
            cue(3_700_000, 3_701_000, "&lt;b> is a tag"),
        ];
        assert_eq!(parse(&to_webvtt(&cues)).unwrap(), cues);
    }

    #[test]
    fn cues_are_ordered_and_empty_or_backward_ones_dropped() {
        let file = "WEBVTT\n\n00:05.000 --> 00:06.000\nsecond\n\n00:09.000 --> 00:08.000\nbackward\n\n00:07.000 --> 00:08.000\n<i></i>\n\n00:01.000 --> 00:02.000\nfirst\n";
        let texts: Vec<_> = parse(file).unwrap().into_iter().map(|c| c.text).collect();
        assert_eq!(texts, ["first", "second"]);
    }

    #[test]
    fn a_file_that_is_not_captions_is_refused() {
        for file in [
            "",
            "WEBVTT\n",
            "just some notes",
            "1:2 --> 3:4\nno fraction",
            "99999999:00:00.000 --> 99999999:00:01.000\ntoo far",
        ] {
            assert!(parse(file).is_err(), "{file:?}");
        }
        assert!(parse(&"x".repeat(MAX_BYTES + 1)).is_err());
    }

    #[test]
    fn a_list_names_each_language_once_with_a_real_hash() {
        let track = |lang: &str, cid: &str| Track {
            lang: lang.into(),
            cid: cid.into(),
        };
        let hash = "a".repeat(64);
        assert!(validate(&[track("en", &hash), track("hi", &hash)]).is_ok());
        assert!(validate(&[track("en", &hash), track("en", &hash)]).is_err());
        assert!(validate(&[track("en", "short")]).is_err());
        assert!(validate(&[track("English", &hash)]).is_err());
    }

    #[test]
    fn language_tags_are_checked_for_shape() {
        for good in ["hi", "pt-BR", "zh-Hans", "yue"] {
            assert!(is_language(good), "{good}");
        }
        for bad in ["", "h", "HI", "english", "hi-", "hi/../x", "hi en"] {
            assert!(!is_language(bad), "{bad}");
        }
    }
}
