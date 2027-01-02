//! The course documents and lessons a report cites. Each travels inside the
//! case and proves itself: its bytes must match the hash that names it, and
//! the document must be signed by its author.

use std::io::{Read, Write};

use base64::{engine::general_purpose::STANDARD, Engine};
use dom_query::{Document, NodeRef};

use super::super::{CouncilError, Result};
use super::entry::MAX_EVIDENCE_BYTES;
use crate::content_store::course::{
    decode_course_document, verify_course_document, COURSE_DOCUMENT_JSON_LIMITS,
};
use crate::domain::council_case::LessonText;
use crate::domain::course_document::{DocumentElement, SignedCourseDocument};

const MAX_UNPACKED_BYTES: usize = COURSE_DOCUMENT_JSON_LIMITS.max_bytes;

pub fn pack(bytes: &[u8]) -> Result<String> {
    if bytes.len() > MAX_UNPACKED_BYTES {
        return Err(CouncilError::TooLarge);
    }
    let mut packed = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::best());
    packed.write_all(bytes)?;
    let packed = packed.finish()?;
    if packed.len() > MAX_EVIDENCE_BYTES {
        return Err(CouncilError::TooLarge);
    }
    Ok(STANDARD.encode(packed))
}

/// The bytes and the content hash that names them.
pub fn unpack(data: &str) -> Option<(String, Vec<u8>)> {
    let packed = STANDARD.decode(data).ok()?;
    let mut bytes = Vec::new();
    flate2::read::DeflateDecoder::new(packed.as_slice())
        .take(MAX_UNPACKED_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    (bytes.len() <= MAX_UNPACKED_BYTES).then(|| (blake3::hash(&bytes).to_hex().to_string(), bytes))
}

pub fn document(bytes: &[u8]) -> Option<SignedCourseDocument> {
    let document = decode_course_document(bytes).ok()?;
    verify_course_document(&document).ok()?;
    Some(document)
}

/// The lessons of a course that can be cited: the written ones.
pub fn text_lessons(document: &SignedCourseDocument) -> impl Iterator<Item = &DocumentElement> {
    document
        .chapters
        .iter()
        .flat_map(|chapter| &chapter.elements)
        .filter(|e| e.element_type == "text" && e.content_hash.is_some())
}

pub fn lesson(element: &DocumentElement, bytes: &[u8]) -> LessonText {
    LessonText {
        id: element.id.clone(),
        title: element.title.clone(),
        paragraphs: paragraphs(&String::from_utf8_lossy(bytes)),
    }
}

const BLOCKS: [&str; 24] = [
    "address",
    "article",
    "aside",
    "blockquote",
    "dd",
    "div",
    "dl",
    "dt",
    "figcaption",
    "figure",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "li",
    "ol",
    "p",
    "pre",
    "section",
    "table",
    "tr",
    "ul",
];

/// A lesson's text, one entry for each block a reader sees. Every device gets
/// the same list, so a paragraph can be cited by its place in it.
pub(crate) fn paragraphs(html: &str) -> Vec<String> {
    fn walk(node: &NodeRef<'_>, current: &mut String, out: &mut Vec<String>) {
        for child in node.children_it(false) {
            if child.is_text() {
                current.push_str(&child.text());
                continue;
            }
            let name = child.node_name();
            let name = name.as_deref().unwrap_or_default();
            if matches!(name, "script" | "style" | "template") {
                continue;
            }
            let block = BLOCKS.contains(&name);
            if block {
                flush(current, out);
            } else if matches!(name, "br" | "td" | "th") {
                current.push(' ');
            }
            walk(&child, current, out);
            if block {
                flush(current, out);
            }
        }
    }
    fn flush(current: &mut String, out: &mut Vec<String>) {
        let text = current.split_whitespace().collect::<Vec<_>>().join(" ");
        if !text.is_empty() {
            out.push(text);
        }
        current.clear();
    }
    let document = Document::fragment(html);
    let (mut current, mut out) = (String::new(), Vec::new());
    walk(&document.root(), &mut current, &mut out);
    flush(&mut current, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lesson_splits_into_the_blocks_a_reader_sees() {
        assert_eq!(
            paragraphs(
                "Before<h2>One &amp; two</h2><p>A <b>bold</b>\n move.</p>\
                 <script>no()</script><ul><li>x</li><li><p>y</p></li></ul>after"
            ),
            ["Before", "One & two", "A bold move.", "x", "y", "after"]
        );
        assert!(paragraphs("<p> </p>").is_empty());
    }

    #[test]
    fn evidence_names_itself_and_cannot_expand_without_end() {
        let text = "Take one, and slide it left. ".repeat(4_000);
        let packed = pack(text.as_bytes()).unwrap();
        let (hash, bytes) = unpack(&packed).unwrap();
        assert_eq!(bytes, text.as_bytes());
        assert_eq!(hash, blake3::hash(text.as_bytes()).to_hex().to_string());

        let mut bomb = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::best());
        bomb.write_all(&vec![0; MAX_UNPACKED_BYTES + 1]).unwrap();
        assert!(unpack(&STANDARD.encode(bomb.finish().unwrap())).is_none());
        assert_eq!(
            pack(&vec![0; MAX_UNPACKED_BYTES + 1]),
            Err(CouncilError::TooLarge)
        );
    }
}
