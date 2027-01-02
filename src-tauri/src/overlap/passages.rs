//! Shared passages between two texts, confirmed letter by letter.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use super::{fingerprint, Text};

/// Letters that may differ between two matching runs before they count as
/// two passages: about one replaced word.
const GAP: usize = 14;
/// Places of one hash looked at in the other text. A run repeated more often
/// than this is boilerplate, and its first places say enough.
const MAX_PLACES: usize = 32;

/// A stretch of a text, by paragraph and byte offset within it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Span {
    pub from_paragraph: u32,
    pub from: u32,
    pub to_paragraph: u32,
    /// The byte after the last one.
    pub to: u32,
}

/// A passage both texts hold, with at most a word here and there replaced.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Passage {
    pub ours: Span,
    pub theirs: Span,
    /// Letters that are the same in both.
    pub letters: u32,
}

/// Two stretches with `same` equal letters between them.
#[derive(Debug, Clone, Copy)]
struct Run {
    a: (usize, usize),
    b: (usize, usize),
    same: usize,
}

/// The passages of `ours` found in `theirs`, in the order of `ours`. No part
/// of `ours` is in two passages.
pub fn passages(ours: &Text, theirs: &Text) -> Vec<Passage> {
    let long_enough = |run: &Run| run.same >= ours.script(run.a.0).measure().passage;
    let mut runs: Vec<Run> = join(equal_runs(ours, theirs))
        .into_iter()
        .filter(long_enough)
        .collect();

    runs.sort_by_key(|run| std::cmp::Reverse(run.same));
    let mut kept: Vec<Run> = Vec::new();
    for run in runs {
        if kept.iter().all(|k| run.a.1 <= k.a.0 || k.a.1 <= run.a.0) {
            kept.push(run);
        }
    }
    kept.sort_by_key(|run| run.a.0);
    kept.iter()
        .map(|run| Passage {
            ours: span(ours, run.a),
            theirs: span(theirs, run.b),
            letters: run.same as u32,
        })
        .collect()
}

/// The part of `text`, from 0 to 1, that its passages cover.
pub fn covered(text: &Text, passages: &[Passage]) -> f64 {
    if text.is_empty() {
        return 0.0;
    }
    let letters: u32 = passages.iter().map(|passage| passage.letters).sum();
    f64::from(letters) / text.len() as f64
}

/// Every longest run of equal letters that holds a mark of `a`.
fn equal_runs(a: &Text, b: &Text) -> Vec<Run> {
    let mut places: HashMap<u64, Vec<usize>> = HashMap::new();
    for (at, hash) in b
        .grams(|script| script.measure().gram)
        .into_iter()
        .enumerate()
    {
        let places = places.entry(hash).or_default();
        if places.len() < MAX_PLACES {
            places.push(at);
        }
    }
    // By diagonal: where the last run found there ends, so that two marks in
    // one run give one run.
    let mut done: HashMap<isize, usize> = HashMap::new();
    let mut runs = Vec::new();
    for mark in fingerprint(a) {
        let at = mark.at as usize;
        for &place in places.get(&mark.hash).into_iter().flatten() {
            let diagonal = at as isize - place as isize;
            if done.get(&diagonal).is_some_and(|end| at < *end) {
                continue;
            }
            let back = (1..=at.min(place))
                .take_while(|n| a.at(at - n) == b.at(place - n))
                .count();
            let forth = (0..(a.len() - at).min(b.len() - place))
                .take_while(|n| a.at(at + n) == b.at(place + n))
                .count();
            if forth == 0 {
                continue;
            }
            done.insert(diagonal, at + forth);
            runs.push(Run {
                a: (at - back, at + forth),
                b: (place - back, place + forth),
                same: back + forth,
            });
        }
    }
    runs
}

/// Joins runs that follow each other closely in both texts.
fn join(mut runs: Vec<Run>) -> Vec<Run> {
    runs.sort_by_key(|run| (run.a.0, run.b.0));
    let mut joined: Vec<Run> = Vec::new();
    for run in runs {
        let close = |end: usize, start: usize| start + GAP >= end && start <= end + GAP;
        let before = joined.iter_mut().rev().take(MAX_PLACES).find(|last| {
            close(last.a.1, run.a.0)
                && close(last.b.1, run.b.0)
                && run.a.1 > last.a.1
                && run.b.1 > last.b.1
        });
        match before {
            Some(last) => {
                // Two runs may share a few letters at the seam.
                let shared = last
                    .a
                    .1
                    .saturating_sub(run.a.0)
                    .max(last.b.1.saturating_sub(run.b.0));
                last.same += run.same.saturating_sub(shared);
                last.a.1 = run.a.1;
                last.b.1 = run.b.1;
            }
            None => joined.push(run),
        }
    }
    joined
}

fn span(text: &Text, (from, to): (usize, usize)) -> Span {
    let (from_paragraph, from, _) = text.place(from);
    let (to_paragraph, _, to) = text.place(to - 1);
    Span {
        from_paragraph,
        from,
        to_paragraph,
        to,
    }
}
