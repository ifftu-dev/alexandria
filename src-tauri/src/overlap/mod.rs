//! Finds passages two texts share. Courses, submissions and chat use it; it
//! says what matches and where, never why.
//!
//! Texts are compared without case, spacing or punctuation ([`text`]). A
//! [`fingerprint`] keeps a small part of a text's hashes, chosen so that two
//! texts with a long enough run in common always keep a hash in common.
//! [`passages`] then compares the texts themselves, so no match rests on a
//! hash alone.

pub mod arrival;
pub mod compare;
pub mod course;
pub mod index;
pub mod job;
mod passages;
pub mod text;

pub use passages::{covered, passages, Passage, Span};
pub use text::Text;

use text::Script;

/// How one script is compared. Lengths are in letters and digits. A Chinese
/// character carries about as much as a word elsewhere, so one length cannot
/// serve every script.
///
/// These numbers decide the published fingerprints: two devices compare only
/// if they agree on them. The set in `tests/fixtures/overlap.json` is what
/// they were chosen against.
#[derive(Debug, Clone, Copy)]
struct Measure {
    /// Letters in one hash.
    gram: usize,
    /// Neighbouring hashes of which at least one is kept. A shared run of
    /// `gram + window - 1` letters is always found.
    window: usize,
    /// The shortest match worth showing, above a stock phrase or definition.
    passage: usize,
}

impl Script {
    const fn measure(self) -> Measure {
        match self {
            Self::Latin => Measure {
                gram: 20,
                window: 29,
                passage: 90,
            },
            Self::Indic => Measure {
                gram: 18,
                window: 27,
                passage: 75,
            },
            Self::Arabic => Measure {
                gram: 16,
                window: 25,
                passage: 70,
            },
            Self::Han => Measure {
                gram: 8,
                window: 11,
                passage: 28,
            },
        }
    }
}

/// One kept hash and where its run of letters starts in the text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Mark {
    pub hash: u64,
    pub at: u32,
}

/// The kept hashes of a text, in text order (winnowing: Schleimer, Wilkerson
/// and Aiken, 2003). Which hash a stretch keeps depends on that stretch
/// alone, so the same passage keeps the same hash in any text around it.
pub fn fingerprint(text: &Text) -> Vec<Mark> {
    let hashes = text.grams(|script| script.measure().gram);
    let mut marks: Vec<Mark> = Vec::new();
    for start in 0..hashes.len() {
        let end = start + text.script(start).measure().window;
        let Some(window) = hashes.get(start..end) else {
            break;
        };
        // The rightmost smallest hash, so neighbouring windows agree.
        let (offset, hash) = window
            .iter()
            .enumerate()
            .rev()
            .min_by_key(|(_, hash)| **hash)
            .expect("a window is never empty");
        let at = (start + offset) as u32;
        if marks.last().is_none_or(|last| last.at < at) {
            marks.push(Mark { hash: *hash, at });
        }
    }
    marks
}

#[cfg(test)]
mod tests;
