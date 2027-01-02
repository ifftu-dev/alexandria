use std::time::Instant;

use serde::Deserialize;

use super::*;

/// One lesson per language of the app. `edited` is `original` with words
/// replaced and sentences added, `honest` covers the topic in its own words,
/// and `stock` is a definition anyone may write.
#[derive(Deserialize)]
struct Lesson {
    language: String,
    original: String,
    edited: String,
    honest: String,
    stock: String,
}

fn lessons() -> Vec<Lesson> {
    let lessons: Vec<Lesson> =
        serde_json::from_str(include_str!("../../tests/fixtures/overlap.json")).unwrap();
    assert_eq!(lessons.len(), 9);
    lessons
}

fn text(paragraph: &str) -> Text {
    Text::new(&[paragraph])
}

fn cut<'a>(paragraphs: &[&'a str], span: &Span) -> &'a str {
    assert_eq!(span.from_paragraph, span.to_paragraph);
    &paragraphs[span.from_paragraph as usize][span.from as usize..span.to as usize]
}

#[test]
fn a_passage_copied_into_another_lesson_is_found_whole() {
    for lesson in lessons() {
        let around = format!("{} {} {}", lesson.honest, lesson.original, lesson.stock);
        let found = passages(&text(&lesson.original), &text(&around));
        assert_eq!(found.len(), 1, "{}", lesson.language);
        assert_eq!(
            covered(&text(&lesson.original), &found),
            1.0,
            "{}",
            lesson.language
        );
        let end = lesson
            .original
            .trim_end_matches(|c: char| !c.is_alphanumeric());
        let theirs = cut(&[&around], &found[0].theirs);
        assert!(theirs.starts_with(end), "{}", lesson.language);
    }
}

#[test]
fn replacing_words_does_not_hide_a_copy() {
    for lesson in lessons() {
        let edited = text(&lesson.edited);
        let found = passages(&edited, &text(&lesson.original));
        let part = covered(&edited, &found);
        assert!(part > 0.6, "{}: {part}", lesson.language);
    }
}

#[test]
fn honest_lessons_on_one_topic_do_not_match() {
    let lessons = lessons();
    for lesson in &lessons {
        // Both use the same definition, word for word.
        let ours = format!("{} {}", lesson.stock, lesson.honest);
        let theirs = format!("{} {}", lesson.original, lesson.stock);
        assert_eq!(
            passages(&text(&ours), &text(&theirs)),
            [],
            "{}",
            lesson.language
        );
        for other in lessons
            .iter()
            .filter(|other| other.language != lesson.language)
        {
            let found = passages(&text(&lesson.original), &text(&other.original));
            assert_eq!(found, [], "{} and {}", lesson.language, other.language);
        }
    }
}

/// What a device finds from fingerprints alone, before it has the text.
#[test]
fn fingerprints_meet_for_copies_and_not_for_honest_lessons() {
    use std::collections::HashSet;
    let hashes = |s: &str| {
        fingerprint(&text(s))
            .iter()
            .map(|m| m.hash)
            .collect::<HashSet<_>>()
    };
    for lesson in lessons() {
        let original = hashes(&lesson.original);
        let meets = |s: &str| original.intersection(&hashes(s)).count();
        assert!(meets(&lesson.edited) >= 2, "{}", lesson.language);
        assert_eq!(meets(&lesson.honest), 0, "{}", lesson.language);
    }
}

#[test]
fn typing_and_layout_make_no_difference() {
    let plain = "The café serves résumés to naïve visitors, and the vapour rises above the ancient harbour every single morning of the long year.";
    let pieces: String = {
        use unicode_normalization::UnicodeNormalization;
        plain
            .to_uppercase()
            .nfd()
            .collect::<String>()
            .replace(' ', " \u{200b} ")
    };
    assert_ne!(plain, pieces);
    assert_eq!(
        covered(&text(plain), &passages(&text(plain), &text(&pieces))),
        1.0
    );

    let (half, rest) = plain.split_at(70);
    let split = Text::new(&[half, rest]);
    let found = passages(&split, &text(plain));
    assert_eq!(found.len(), 1, "a passage runs across paragraphs");
    assert_eq!(
        (found[0].ours.from_paragraph, found[0].ours.to_paragraph),
        (0, 1)
    );

    // Letters an Arabic keyboard writes differently, and optional vowels.
    assert_eq!(text("پانی کہا").len(), text("پانِي كها").len());
    let same = |a: &str, b: &str| {
        let (a, b) = (text(a), text(b));
        a.len() == b.len() && (0..a.len()).all(|i| a.at(i) == b.at(i))
    };
    assert!(same("پانی کہا", "پانِي كها"));
}

/// Devices compare fingerprints made by different versions of the app. Once
/// courses publish them, changing these hashes stops old and new versions
/// from finding matches, so a change must be meant.
#[test]
fn hashes_stay_the_same_between_versions() {
    let marks = fingerprint(&text(&lessons()[0].original));
    let joined: String = marks
        .iter()
        .map(|m| format!("{:x}@{} ", m.hash, m.at))
        .collect();
    assert_eq!(
        blake3::hash(joined.as_bytes()).to_hex().as_str(),
        "c9b1f20a39d557d20e2886b0c749c8147e025e1768840fed4e50e2e1361303f5"
    );
}

#[test]
fn repetitive_text_is_neither_slow_nor_counted_twice() {
    let refrain = "round and round the garden like a teddy bear one step two steps ";
    let long = text(&refrain.repeat(2_000));
    let started = Instant::now();
    let found = passages(&long, &long);
    assert!(covered(&long, &found) <= 1.0);
    assert!(started.elapsed().as_secs() < 20, "{:?}", started.elapsed());
}

#[test]
fn nothing_to_compare_is_no_match() {
    let empty = text("… — !");
    assert!(empty.is_empty() && fingerprint(&empty).is_empty());
    assert_eq!(passages(&empty, &empty), []);
    assert_eq!(covered(&empty, &[]), 0.0);
}
