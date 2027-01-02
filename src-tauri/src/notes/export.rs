//! Notes as Markdown files the learner can take elsewhere.

use std::collections::HashSet;
use std::io::{Cursor, Write};

use rusqlite::Connection;

use super::{format_timestamp, select, Note};
use crate::ai_access::{self, Surface};
use crate::ai_chat::vocab::refused;

/// A file to save: its suggested name and its contents.
#[derive(Debug, Clone, PartialEq)]
pub struct Export {
    pub name: String,
    pub bytes: Vec<u8>,
}

/// One note as a Markdown file, or every note outside Trash as a zip of them.
pub fn export(conn: &Connection, id: Option<&str>) -> Result<Export, String> {
    let files = files(conn, id)?;
    match id {
        Some(_) => {
            let file = files.into_iter().next().ok_or_else(super::no_such_note)?;
            let name = file.path.rsplit('/').next().unwrap_or_default().to_string();
            Ok(Export {
                name,
                bytes: file.text.into_bytes(),
            })
        }
        None => zipped(&files).map_err(|e| e.to_string()),
    }
}

fn zipped(files: &[File]) -> zip::result::ZipResult<Export> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for file in files {
        zip.start_file(&*file.path, zip::write::SimpleFileOptions::default())?;
        zip.write_all(file.text.as_bytes())?;
    }
    Ok(Export {
        name: "Alexandria notes.zip".into(),
        bytes: zip.finish()?.into_inner(),
    })
}

#[derive(Debug, PartialEq)]
pub(super) struct File {
    /// Folder and file name, such as `Sorting algorithms/Why it is stable.md`.
    pub path: String,
    pub text: String,
}

pub(super) fn files(conn: &Connection, id: Option<&str>) -> Result<Vec<File>, String> {
    ai_access::no_attempt_in_progress(conn, Surface::CourseNotes).map_err(refused)?;
    let all = select(
        conn,
        "n.trashed_at IS NULL AND (?1 IS NULL OR n.id = ?1)
         ORDER BY n.heading COLLATE NOCASE, n.id",
        &[&id],
    )?;
    let mut taken = HashSet::new();
    Ok(all
        .iter()
        .map(|note| File {
            path: path(note, &mut taken),
            text: markdown(note),
        })
        .collect())
}

fn markdown(note: &Note) -> String {
    let n = &note.summary;
    let mut out = String::new();
    if let Some(title) = &n.title {
        out.push_str(&format!("# {title}\n\n"));
    }
    let mut source: Vec<String> = [&n.source_course_title, &n.element_title]
        .into_iter()
        .flatten()
        .cloned()
        .collect();
    source.extend(n.video_timestamp_seconds.map(format_timestamp));
    source.extend(n.anchor_label.clone());
    if !source.is_empty() {
        out.push_str(&format!("*{}*\n\n", source.join(" · ")));
    }
    out.push_str(note.body.trim_end());
    out.push('\n');
    out
}

/// A name every file system accepts.
fn file_name(text: &str) -> String {
    let safe: String = text
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => ' ',
            c if c.is_control() => ' ',
            c => c,
        })
        .take(80)
        .collect();
    let safe = safe.split_whitespace().collect::<Vec<_>>().join(" ");
    let safe = safe.trim_matches('.').trim();
    // Windows reserves these names in every folder.
    let stem = safe.split('.').next().unwrap_or_default().to_uppercase();
    let reserved = ["CON", "PRN", "AUX", "NUL"].contains(&stem.as_str())
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.ends_with(|c: char| c.is_ascii_digit()));
    match safe {
        "" => "note".into(),
        safe if reserved => format!("{safe} note"),
        safe => safe.into(),
    }
}

fn path(note: &Note, taken: &mut HashSet<String>) -> String {
    let folder = note
        .summary
        .course_title
        .as_deref()
        .map(|title| format!("{}/", file_name(title)))
        .unwrap_or_default();
    let name = file_name(&note.summary.heading);
    (1..)
        .map(|n| match n {
            1 => format!("{folder}{name}.md"),
            n => format!("{folder}{name} {n}.md"),
        })
        // macOS and Windows treat names that differ only in case as one.
        .find(|path| taken.insert(path.to_lowercase()))
        .unwrap_or_default()
}
