//! Finding notes by their words, in every language the app speaks.
//!
//! Chinese and Japanese are written without spaces, so each character is
//! indexed on its own and a word is looked up as a run of characters.

use rusqlite::{params, Connection};

/// Marks around a match in a [`snippet`].
const MATCH_START: char = '\u{2}';
const MATCH_END: char = '\u{3}';

fn unspaced(c: char) -> bool {
    matches!(c, '\u{3040}'..='\u{30ff}' | '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '\u{20000}'..='\u{3ffff}')
}

fn spaced(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if unspaced(c) {
            out.extend([' ', c, ' ']);
        } else {
            out.push(c);
        }
    }
    out
}

/// Replaces a note's entry in the index.
pub(super) fn index(
    conn: &Connection,
    id: &str,
    heading: &str,
    body: &str,
) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM notes_search WHERE note_id = ?1", [id])?;
    if !body.is_empty() {
        conn.execute(
            "INSERT INTO notes_search(note_id, title, body) VALUES (?1, ?2, ?3)",
            params![id, spaced(heading), spaced(body)],
        )?;
    }
    Ok(())
}

fn terms(query: &str) -> impl Iterator<Item = &str> {
    query
        .split(|c: char| c.is_whitespace() || c == '"')
        .filter(|term| term.chars().any(char::is_alphanumeric))
}

/// A full-text query for every word typed; the last may be unfinished.
pub(super) fn expression(query: &str) -> Option<String> {
    let terms: Vec<String> = terms(query)
        .map(|term| format!("\"{}\"*", spaced(term).trim()))
        .collect();
    (!terms.is_empty()).then(|| terms.join(" "))
}

/// The part of `body` around the first match, with matches marked. None when
/// the words are only in the title.
pub(super) fn snippet(body: &str, query: &str, max: usize) -> Option<String> {
    // One lowercase character per character, so positions line up.
    let lower = |c: char| c.to_lowercase().next().unwrap_or(c);
    let text: Vec<char> = body
        .chars()
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .collect();
    let folded: Vec<char> = text.iter().copied().map(lower).collect();
    let words: Vec<Vec<char>> = terms(query)
        .map(|term| term.chars().map(lower).collect())
        .collect();
    let match_at = |i: usize| {
        words
            .iter()
            .filter(|word| folded[i..].starts_with(word))
            .map(Vec::len)
            .max()
    };
    let first = (0..folded.len()).find(|i| match_at(*i).is_some())?;
    let mut start = first.saturating_sub(max / 4);
    while start > 0 && start < first && text[start - 1] != ' ' {
        start += 1;
    }
    let end = (start + max).min(text.len());
    let mut out = String::new();
    if start > 0 {
        out.push('…');
    }
    let mut i = start;
    while i < end {
        match match_at(i) {
            Some(len) => {
                out.push(MATCH_START);
                out.extend(&text[i..(i + len).min(end)]);
                out.push(MATCH_END);
                i += len;
            }
            None => {
                out.push(text[i]);
                i += 1;
            }
        }
    }
    if end < text.len() {
        out.push('…');
    }
    Some(out)
}
