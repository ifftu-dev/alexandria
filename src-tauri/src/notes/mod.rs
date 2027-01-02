//! The learner's notes.
//!
//! A note stands on its own. It can be filed in a course or left in the
//! Inbox, and it remembers the lesson, section or second it was written at.
//! Writing one never enrols the learner in anything.
//!
//! Notes are hidden while an assessment is in progress, like chat itself, and
//! may never hold assessment items.
//!
//! Every change goes through [`put`], which keeps the search index in step.
//! Paired devices exchange whole notes and merge them with [`merge::merge`],
//! so two edits made apart are both kept. A note thrown away stays in Trash
//! for [`TRASH_DAYS`] days; after that only an empty row is left, so that the
//! deletion reaches the learner's other devices.

mod export;
pub mod merge;
mod search;

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::ai_access::{self, Surface};
use crate::ai_chat::vocab::{refuse, refused, ChatErrorCode};
use crate::ai_chat::{artifact, bank_guard, store as chat_store};
use crate::domain::sync::SyncRow;

pub use export::{export, Export};
use merge::{Row, Shelf, Source, Text, Trash, Versions};

/// Most characters of a note shown as its preview.
const PREVIEW_CHARS: usize = 160;
/// Most notes listed for one course.
const MAX_LISTED: usize = 500;
/// Most notes in one page of the notebook.
const PAGE: usize = 50;
/// Longest body a learner can store in a single note.
const MAX_BODY_CHARS: usize = 32_000;
/// Longest optional note title / anchor label.
const MAX_LABEL_CHARS: usize = 200;
/// Longest passage kept with a note.
const MAX_QUOTE_CHARS: usize = 2_000;
/// Days a note stays in Trash.
pub const TRASH_DAYS: i64 = 30;

/// A note with its text.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Note {
    #[serde(flatten)]
    pub summary: NoteSummary,
    pub body: String,
}

/// A note as the notebook lists it.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct NoteSummary {
    pub id: String,
    /// The title the learner gave it, if any.
    pub title: Option<String>,
    /// The title, or else the first line of the text.
    pub heading: String,
    /// The start of the text, or where a search matched, with each match
    /// between U+0002 and U+0003.
    pub preview: String,
    /// The course it is filed in; none is the Inbox. A course that is no
    /// longer on this device counts as none.
    pub course_id: Option<String>,
    pub course_title: Option<String>,
    pub source_course_id: Option<String>,
    pub source_course_title: Option<String>,
    pub element_id: Option<String>,
    pub element_title: Option<String>,
    pub origin: Option<String>,
    pub anchor_kind: String,
    pub anchor_label: Option<String>,
    pub anchor_subscreen: Option<String>,
    pub video_timestamp_seconds: Option<i64>,
    pub quote: Option<String>,
    pub pinned: bool,
    /// The note this one was split from after both were edited apart.
    pub conflict_of: Option<String>,
    pub trashed_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct CreateNoteRequest {
    /// Where to file it. Leave out to use the lesson's course when the
    /// learner is taking it, and the Inbox otherwise.
    pub course_id: Option<String>,
    /// Where it was written.
    pub source_course_id: Option<String>,
    pub element_id: Option<String>,
    pub title: Option<String>,
    pub body: String,
    pub anchor_kind: Option<String>,
    pub anchor_label: Option<String>,
    pub anchor_subscreen: Option<String>,
    pub video_timestamp_seconds: Option<i64>,
    pub video_duration_seconds: Option<f64>,
    pub quote: Option<String>,
}

/// Which notes to list.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum NoteFilter {
    #[default]
    All,
    Inbox,
    Course {
        course_id: String,
    },
    Trash,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoteOrder {
    /// Pinned notes, then the latest edit.
    #[default]
    Recent,
    Title,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct NotesRequest {
    #[serde(default)]
    pub filter: NoteFilter,
    #[serde(default)]
    pub order: NoteOrder,
    /// Words to look for. Results are then in order of relevance.
    #[serde(default)]
    pub query: String,
    /// From the previous page.
    pub cursor: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct NotesPage {
    pub notes: Vec<NoteSummary>,
    pub next_cursor: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct NoteCourse {
    pub course_id: String,
    pub title: String,
    pub count: i64,
}

/// How many notes are where.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct NotesOverview {
    pub all: i64,
    pub inbox: i64,
    pub trash: i64,
    /// Every course the learner is taking or keeps notes in.
    pub courses: Vec<NoteCourse>,
}

/// What to do with two versions of a note.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConflictChoice {
    KeepBoth,
    /// Keep the note's own text; the other version goes to Trash.
    KeepNote,
    /// Put the other version's text on the note.
    KeepOther,
}

// ── Helpers ─────────────────────────────────────────────────────────

fn storage(what: &str) -> impl Fn(rusqlite::Error) -> String + '_ {
    move |error| {
        log::warn!("notes: {what}: {error}");
        refuse(ChatErrorCode::StorageError, what)
    }
}

const UNREADABLE: &str = "the note could not be read";
const UNSAVED: &str = "the note could not be saved";

fn no_such_note() -> String {
    refuse(ChatErrorCode::NotFound, "no such note")
}

fn clock(conn: &Connection, offset: &str) -> Result<String, String> {
    conn.query_row(
        "SELECT strftime('%Y-%m-%dT%H:%M:%fZ', 'now', ?1)",
        [offset],
        |r| r.get(0),
    )
    .map_err(storage(UNSAVED))
}

fn now(conn: &Connection) -> Result<String, String> {
    clock(conn, "+0 days")
}

fn device(conn: &Connection) -> Result<String, String> {
    crate::p2p::sync::get_or_create_local_device(conn, std::env::consts::OS)
}

fn shorten(text: &str, max: usize) -> String {
    let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
    words.chars().take(max).collect()
}

/// What to call a note: its title, or the first line that says something.
fn heading(title: Option<&str>, body: &str) -> String {
    let first = || {
        body.lines()
            .map(|line| line.trim_start_matches(['#', '>', '-', '*', ' ', '\t']))
            .find(|line| !line.trim().is_empty())
    };
    shorten(title.or_else(first).unwrap_or_default(), MAX_LABEL_CHARS)
}

/// The start of a note's text without its Markdown marks, leaving out the
/// line that already serves as its heading.
fn preview(titled: bool, body: &str) -> String {
    let lines = body
        .lines()
        .map(|line| line.trim_start_matches(['#', '>', '-', '*', ' ', '\t']))
        .filter(|line| !line.trim().is_empty());
    let text: Vec<&str> = lines.skip(usize::from(!titled)).collect();
    shorten(
        &text.join(" ").replace("**", "").replace('`', ""),
        PREVIEW_CHARS,
    )
}

fn clean_opt(value: Option<&str>, max_chars: usize) -> Option<String> {
    value
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.chars().take(max_chars).collect())
}

fn normalize_anchor_kind(
    requested: Option<&str>,
    has_element: bool,
    has_subscreen: bool,
    has_video_ts: bool,
) -> &'static str {
    match requested {
        Some("video_timestamp") if has_video_ts => "video_timestamp",
        Some("subscreen") if has_subscreen => "subscreen",
        Some("element") if has_element => "element",
        Some("course") => "course",
        _ if has_video_ts => "video_timestamp",
        _ if has_subscreen => "subscreen",
        _ if has_element => "element",
        _ => "course",
    }
}

fn is_anchor_kind(kind: &str) -> bool {
    matches!(kind, "course" | "element" | "subscreen" | "video_timestamp")
}

fn format_timestamp(seconds: i64) -> String {
    let s = seconds.max(0);
    let (h, m, rem) = (s / 3600, (s % 3600) / 60, s % 60);
    if h > 0 {
        format!("{h}:{m:02}:{rem:02}")
    } else {
        format!("{m:02}:{rem:02}")
    }
}

/// Runs `write` in the caller's transaction, or in one of its own.
fn transact<T>(
    conn: &Connection,
    write: impl FnOnce(&Connection) -> Result<T, String>,
) -> Result<T, String> {
    if !conn.is_autocommit() {
        return write(conn);
    }
    let tx = conn.unchecked_transaction().map_err(storage(UNSAVED))?;
    let value = write(&tx)?;
    tx.commit().map_err(storage(UNSAVED))?;
    Ok(value)
}

/// Refuses a note the learner may not write now. Runs in the transaction
/// that writes it.
fn may_write(conn: &Connection, title: Option<&str>, body: &str) -> Result<(), String> {
    ai_access::no_attempt_in_progress(conn, Surface::CourseNotes).map_err(refused)?;
    if body.is_empty() {
        return Err(refuse(
            ChatErrorCode::InvalidInput,
            "write something before saving a note",
        ));
    }
    if body.chars().count() > MAX_BODY_CHARS {
        return Err(refuse(ChatErrorCode::InvalidInput, "this note is too long"));
    }
    if bank_guard::matches_assessment_item(conn, body)
        || title.is_some_and(|title| bank_guard::matches_assessment_item(conn, title))
    {
        return Err(refuse(
            ChatErrorCode::AssessmentItem,
            "notes cannot hold assessment questions",
        ));
    }
    Ok(())
}

// ── Storage ─────────────────────────────────────────────────────────

const ROW_COLUMNS: &str =
    "id, created_at, title, body, updated_at, versions, filed_at, course_id, \
     pinned, conflict_of, trashed_at, trashed_versions, purged, origin, source_course_id, \
     source_course_title, element_id, element_title, anchor_kind, anchor_label, \
     anchor_subscreen, video_timestamp_seconds, quote";

fn versions(json: String) -> rusqlite::Result<Versions> {
    serde_json::from_str(&json).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
    })
}

fn stored_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Row> {
    let trash = match (r.get(10)?, r.get::<_, Option<String>>(11)?) {
        (Some(at), Some(seen)) => Some(Trash {
            at,
            seen: versions(seen)?,
            purged: r.get(12)?,
        }),
        _ => None,
    };
    Ok(Row {
        id: r.get(0)?,
        created_at: r.get(1)?,
        text: Text {
            title: r.get(2)?,
            body: r.get(3)?,
            updated_at: r.get(4)?,
        },
        versions: versions(r.get(5)?)?,
        shelf: Shelf {
            filed_at: r.get(6)?,
            course_id: r.get(7)?,
            pinned: r.get(8)?,
            conflict_of: r.get(9)?,
            trash,
        },
        source: Source {
            origin: r.get(13)?,
            course_id: r.get(14)?,
            course_title: r.get(15)?,
            element_id: r.get(16)?,
            element_title: r.get(17)?,
            anchor_kind: r.get(18)?,
            anchor_label: r.get(19)?,
            anchor_subscreen: r.get(20)?,
            video_timestamp_seconds: r.get(21)?,
            quote: r.get(22)?,
        },
    })
}

fn row(conn: &Connection, id: &str) -> Result<Option<Row>, String> {
    conn.query_row(
        &format!("SELECT {ROW_COLUMNS} FROM notes WHERE id = ?1"),
        [id],
        stored_row,
    )
    .optional()
    .map_err(storage(UNREADABLE))
}

/// A note the learner can still see, in Trash or not.
fn kept_row(conn: &Connection, id: &str) -> Result<Row, String> {
    row(conn, id)?
        .filter(|r| !r.purged())
        .ok_or_else(no_such_note)
}

/// Writes a note and its search entry. The only place notes are written.
fn put(conn: &Connection, note: &Row) -> Result<(), String> {
    let json = |v: &Versions| serde_json::to_string(v).map_err(|e| e.to_string());
    let heading = heading(note.text.title.as_deref(), &note.text.body);
    let trash = note.shelf.trash.as_ref();
    conn.execute(
        &format!(
            "INSERT OR REPLACE INTO notes ({ROW_COLUMNS}, heading)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16,
                     ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24)"
        ),
        params![
            note.id,
            note.created_at,
            note.text.title,
            note.text.body,
            note.text.updated_at,
            json(&note.versions)?,
            note.shelf.filed_at,
            note.shelf.course_id,
            note.shelf.pinned,
            note.shelf.conflict_of,
            trash.map(|t| &t.at),
            trash.map(|t| json(&t.seen)).transpose()?,
            trash.is_some_and(|t| t.purged),
            note.source.origin,
            note.source.course_id,
            note.source.course_title,
            note.source.element_id,
            note.source.element_title,
            note.source.anchor_kind,
            note.source.anchor_label,
            note.source.anchor_subscreen,
            note.source.video_timestamp_seconds,
            note.source.quote,
            heading,
        ],
    )
    .map_err(storage(UNSAVED))?;
    search::index(conn, &note.id, &heading, &note.text.body).map_err(storage(UNSAVED))
}

// ── Reading ─────────────────────────────────────────────────────────

const NOTE_COLUMNS: &str = "n.id, n.title, n.heading, n.body, c.id, c.title, n.source_course_id, \
     COALESCE(sc.title, n.source_course_title), n.element_id, COALESCE(el.title, n.element_title), \
     n.origin, n.anchor_kind, n.anchor_label, n.anchor_subscreen, n.video_timestamp_seconds, \
     n.quote, n.pinned, n.conflict_of, n.trashed_at, n.created_at, n.updated_at";

const NOTE_TABLES: &str = "notes n
     LEFT JOIN courses c ON c.id = n.course_id
     LEFT JOIN courses sc ON sc.id = n.source_course_id
     LEFT JOIN course_elements el ON el.id = n.element_id";

fn note_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Note> {
    let body: String = r.get(3)?;
    let title: Option<String> = r.get(1)?;
    Ok(Note {
        summary: NoteSummary {
            id: r.get(0)?,
            preview: preview(title.is_some(), &body),
            title,
            heading: r.get(2)?,
            course_id: r.get(4)?,
            course_title: r.get(5)?,
            source_course_id: r.get(6)?,
            source_course_title: r.get(7)?,
            element_id: r.get(8)?,
            element_title: r.get(9)?,
            origin: r.get(10)?,
            anchor_kind: r.get(11)?,
            anchor_label: r.get(12)?,
            anchor_subscreen: r.get(13)?,
            video_timestamp_seconds: r.get(14)?,
            quote: r.get(15)?,
            pinned: r.get(16)?,
            conflict_of: r.get(17)?,
            trashed_at: r.get(18)?,
            created_at: r.get(19)?,
            updated_at: r.get(20)?,
        },
        body,
    })
}

fn select(
    conn: &Connection,
    filter: &str,
    values: &[&dyn rusqlite::ToSql],
) -> Result<Vec<Note>, String> {
    let sql = format!("SELECT {NOTE_COLUMNS} FROM {NOTE_TABLES} WHERE n.purged = 0 AND {filter}");
    conn.prepare(&sql)
        .and_then(|mut stmt| stmt.query_map(values, note_row)?.collect())
        .map_err(storage("notes could not be read"))
}

/// Reads a single note outside Trash without failing when absent.
pub fn get_opt(conn: &Connection, id: &str) -> Result<Option<Note>, String> {
    Ok(select(conn, "n.id = ?1 AND n.trashed_at IS NULL", &[&id])?.pop())
}

/// One note with its text, in Trash or not.
pub fn get(conn: &Connection, id: &str) -> Result<Note, String> {
    ai_access::no_attempt_in_progress(conn, Surface::CourseNotes).map_err(refused)?;
    select(conn, "n.id = ?1", &[&id])?
        .pop()
        .ok_or_else(no_such_note)
}

/// Look up a course's title for notebook attachment labels.
pub fn course_title(conn: &Connection, course_id: &str) -> Result<Option<String>, String> {
    conn.query_row(
        "SELECT title FROM courses WHERE id = ?1",
        [course_id],
        |r| r.get(0),
    )
    .optional()
    .map_err(storage("the course could not be read"))
}

/// The notes written in a course or filed there, newest first.
pub fn for_course(conn: &Connection, course_id: &str) -> Result<Vec<Note>, String> {
    ai_access::no_attempt_in_progress(conn, Surface::CourseNotes).map_err(refused)?;
    select(
        conn,
        &format!(
            "n.trashed_at IS NULL AND (n.source_course_id = ?1 OR n.course_id = ?1)
             ORDER BY n.updated_at DESC, n.id LIMIT {MAX_LISTED}"
        ),
        &[&course_id],
    )
}

/// The position after the last note of a page.
#[derive(Debug, Serialize, Deserialize)]
struct Cursor {
    pinned: bool,
    key: String,
    id: String,
}

/// One page of the notebook.
pub fn page(conn: &Connection, req: &NotesRequest) -> Result<NotesPage, String> {
    ai_access::no_attempt_in_progress(conn, Surface::CourseNotes).map_err(refused)?;
    purge_expired(conn)?;
    let (scope, course) = match &req.filter {
        NoteFilter::All => ("n.trashed_at IS NULL", None),
        NoteFilter::Inbox => ("n.trashed_at IS NULL AND c.id IS NULL", None),
        NoteFilter::Course { course_id } => ("n.trashed_at IS NULL AND c.id = ?1", Some(course_id)),
        NoteFilter::Trash => ("n.trashed_at IS NOT NULL", None),
    };
    if !req.query.trim().is_empty() {
        return found(conn, scope, course, req);
    }
    let bad = || refuse(ChatErrorCode::InvalidInput, "start from the first page");
    let after: Option<Cursor> = match &req.cursor {
        Some(cursor) => Some(serde_json::from_str(cursor).map_err(|_| bad())?),
        None => None,
    };
    let (start, order) = match req.order {
        NoteOrder::Recent => (
            "(?2 IS NULL OR (n.pinned, n.updated_at) < (?2, ?3)
              OR ((n.pinned, n.updated_at) = (?2, ?3) AND n.id > ?4))",
            "n.pinned DESC, n.updated_at DESC, n.id",
        ),
        NoteOrder::Title => (
            "(?2 IS NULL OR n.heading > ?3 COLLATE NOCASE
              OR (n.heading = ?3 COLLATE NOCASE AND n.id > ?4))",
            "n.heading COLLATE NOCASE, n.id",
        ),
    };
    let notes = select(
        conn,
        &format!(
            "{scope} AND ?1 IS ?1 AND {start} ORDER BY {order} LIMIT {}",
            PAGE + 1
        ),
        &[
            &course,
            &after.as_ref().map(|a| a.pinned),
            &after.as_ref().map(|a| &a.key),
            &after.as_ref().map(|a| &a.id),
        ],
    )?;
    let more = notes.len() > PAGE;
    let notes: Vec<_> = notes.into_iter().take(PAGE).map(|n| n.summary).collect();
    let next_cursor = notes.last().filter(|_| more).and_then(|last| {
        serde_json::to_string(&Cursor {
            pinned: last.pinned,
            key: match req.order {
                NoteOrder::Recent => last.updated_at.clone(),
                NoteOrder::Title => last.heading.clone(),
            },
            id: last.id.clone(),
        })
        .ok()
    });
    Ok(NotesPage { notes, next_cursor })
}

/// One page of search results, best match first.
fn found(
    conn: &Connection,
    scope: &str,
    course: Option<&String>,
    req: &NotesRequest,
) -> Result<NotesPage, String> {
    let Some(expression) = search::expression(&req.query) else {
        return Ok(NotesPage {
            notes: Vec::new(),
            next_cursor: None,
        });
    };
    let offset: usize = req
        .cursor
        .as_ref()
        .and_then(|c| c.parse().ok())
        .unwrap_or(0);
    let sql = format!(
        "SELECT {NOTE_COLUMNS} FROM notes_search JOIN {NOTE_TABLES}
          WHERE n.id = notes_search.note_id AND n.purged = 0 AND {scope}
            AND ?1 IS ?1 AND notes_search MATCH ?2
          ORDER BY bm25(notes_search, 0.0, 5.0, 1.0), n.updated_at DESC, n.id
          LIMIT {} OFFSET ?3",
        PAGE + 1
    );
    let mut notes: Vec<Note> = conn
        .prepare(&sql)
        .and_then(|mut stmt| {
            stmt.query_map(params![course, expression, offset as i64], note_row)?
                .collect()
        })
        .map_err(storage("notes could not be searched"))?;
    let more = notes.len() > PAGE;
    notes.truncate(PAGE);
    Ok(NotesPage {
        notes: notes
            .into_iter()
            .map(|note| NoteSummary {
                preview: search::snippet(&note.body, &req.query, PREVIEW_CHARS)
                    .unwrap_or(note.summary.preview),
                ..note.summary
            })
            .collect(),
        next_cursor: more.then(|| (offset + PAGE).to_string()),
    })
}

/// How many notes there are in each place.
pub fn overview(conn: &Connection) -> Result<NotesOverview, String> {
    ai_access::no_attempt_in_progress(conn, Surface::CourseNotes).map_err(refused)?;
    purge_expired(conn)?;
    let failed = storage("notes could not be read");
    let (all, inbox, trash) = conn
        .query_row(
            "SELECT COUNT(*) FILTER (WHERE n.trashed_at IS NULL),
                    COUNT(*) FILTER (WHERE n.trashed_at IS NULL AND c.id IS NULL),
                    COUNT(*) FILTER (WHERE n.trashed_at IS NOT NULL)
               FROM notes n LEFT JOIN courses c ON c.id = n.course_id WHERE n.purged = 0",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .map_err(&failed)?;
    let courses = conn
        .prepare(
            "SELECT c.id, c.title, COUNT(n.id) AS held
               FROM courses c LEFT JOIN notes n
                 ON n.course_id = c.id AND n.purged = 0 AND n.trashed_at IS NULL
              GROUP BY c.id
             HAVING held > 0 OR EXISTS(SELECT 1 FROM enrollments e
                                        WHERE e.course_id = c.id AND e.status != 'dropped')
              ORDER BY c.title COLLATE NOCASE, c.id",
        )
        .and_then(|mut stmt| {
            stmt.query_map([], |r| {
                Ok(NoteCourse {
                    course_id: r.get(0)?,
                    title: r.get(1)?,
                    count: r.get(2)?,
                })
            })?
            .collect()
        })
        .map_err(&failed)?;
    Ok(NotesOverview {
        all,
        inbox,
        trash,
        courses,
    })
}

// ── Writing ─────────────────────────────────────────────────────────

fn is_taking(conn: &Connection, course_id: &str) -> Result<bool, String> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM enrollments WHERE course_id = ?1 AND status != 'dropped')",
        [course_id],
        |r| r.get(0),
    )
    .map_err(storage("enrollments could not be read"))
}

fn existing_course(conn: &Connection, id: Option<&str>) -> Result<Option<String>, String> {
    match id.map(str::trim).filter(|id| !id.is_empty()) {
        None => Ok(None),
        Some(id) => match course_title(conn, id)? {
            Some(_) => Ok(Some(id.to_string())),
            None => Err(refuse(ChatErrorCode::NotFound, "no such course")),
        },
    }
}

/// The lesson, when it is still part of the course.
fn lesson(
    conn: &Connection,
    course_id: &str,
    id: &str,
) -> Result<Option<(String, String)>, String> {
    conn.query_row(
        "SELECT el.id, el.title FROM course_elements el
           JOIN course_chapters ch ON ch.id = el.chapter_id
          WHERE el.id = ?1 AND ch.course_id = ?2",
        [id, course_id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .optional()
    .map_err(storage("the lesson could not be read"))
}

fn add(
    conn: &Connection,
    title: Option<String>,
    body: &str,
    course_id: Option<String>,
    source: Source,
) -> Result<Note, String> {
    let at = now(conn)?;
    let mut versions = Versions::default();
    versions.bump(&device(conn)?);
    let note = Row {
        id: uuid::Uuid::new_v4().to_string(),
        created_at: at.clone(),
        text: Text {
            updated_at: at.clone(),
            title,
            body: body.to_string(),
        },
        versions,
        shelf: Shelf {
            filed_at: at,
            course_id,
            pinned: false,
            conflict_of: None,
            trash: None,
        },
        source,
    };
    put(conn, &note)?;
    get(conn, &note.id)
}

/// Keeps a note the learner wrote.
pub fn create(conn: &Connection, req: &CreateNoteRequest) -> Result<Note, String> {
    transact(conn, |conn| {
        let body = req.body.trim();
        let title = clean_opt(req.title.as_deref(), MAX_LABEL_CHARS);
        let quote = clean_opt(req.quote.as_deref(), MAX_QUOTE_CHARS);
        may_write(conn, title.as_deref(), body)?;
        if let Some(quote) = &quote {
            may_write(conn, None, quote)?;
        }
        if req.video_timestamp_seconds.is_some_and(|ts| ts < 0) {
            return Err(refuse(
                ChatErrorCode::InvalidInput,
                "video timestamp must be non-negative",
            ));
        }
        let source_course = existing_course(conn, req.source_course_id.as_deref())?;
        let course_id = match (
            existing_course(conn, req.course_id.as_deref())?,
            &source_course,
        ) {
            (Some(chosen), _) => Some(chosen),
            (None, Some(source)) if is_taking(conn, source)? => Some(source.clone()),
            _ => None,
        };
        let (element_id, element_title) = match (&source_course, req.element_id.as_deref()) {
            (Some(course), Some(element)) => lesson(conn, course, element.trim())?.unzip(),
            _ => (None, None),
        };
        let anchor_subscreen = clean_opt(req.anchor_subscreen.as_deref(), MAX_LABEL_CHARS);
        let source = Source {
            origin: Some("learner".into()),
            course_title: match &source_course {
                Some(id) => course_title(conn, id)?,
                None => None,
            },
            anchor_kind: normalize_anchor_kind(
                req.anchor_kind.as_deref(),
                element_id.is_some(),
                anchor_subscreen.is_some(),
                req.video_timestamp_seconds.is_some(),
            )
            .into(),
            course_id: source_course,
            element_id,
            element_title,
            anchor_label: clean_opt(req.anchor_label.as_deref(), MAX_LABEL_CHARS),
            anchor_subscreen,
            video_timestamp_seconds: req.video_timestamp_seconds,
            quote,
        };
        add(conn, title, body, course_id, source)
    })
}

/// Saves a note's title and text. Saving what is already there does nothing,
/// so that it never counts as an edit made apart from another device's.
///
/// `base` is the `updated_at` of the text the learner started from. When
/// another text has arrived since, that one is kept as a note of its own, and
/// a note thrown away since comes back with what the learner typed.
pub fn update(
    conn: &Connection,
    id: &str,
    title: Option<&str>,
    body: &str,
    base: Option<&str>,
) -> Result<Note, String> {
    transact(conn, |conn| {
        let body = body.trim_end();
        let title = clean_opt(title, MAX_LABEL_CHARS);
        may_write(conn, title.as_deref(), body.trim())?;
        let mut note = row(conn, id)?.ok_or_else(no_such_note)?;
        if note.shelf.trash.is_some() && base.is_none() {
            return Err(no_such_note());
        }
        if note.text.title != title || note.text.body != body {
            let at = now(conn)?;
            if base.is_some_and(|base| base != note.text.updated_at) && !note.purged() {
                let other = merge::split(&note, &note);
                if row(conn, &other.id)?.is_none() {
                    put(conn, &other)?;
                }
            }
            if note.shelf.trash.take().is_some() {
                note.shelf.filed_at = later(conn, &at, &note.shelf.filed_at)?;
            }
            note.versions.bump(&device(conn)?);
            note.text = Text {
                updated_at: at,
                title,
                body: body.to_string(),
            };
            put(conn, &note)?;
        }
        get(conn, id)
    })
}

/// Changes where a note is kept.
fn shelve(
    conn: &Connection,
    id: &str,
    change: impl FnOnce(&mut Row, &str) -> Result<(), String>,
) -> Result<(), String> {
    transact(conn, |conn| {
        ai_access::no_attempt_in_progress(conn, Surface::CourseNotes).map_err(refused)?;
        let mut note = kept_row(conn, id)?;
        let at = now(conn)?;
        change(&mut note, &at)?;
        // Later than the change it follows, even if this clock is behind.
        note.shelf.filed_at = later(conn, &at, &note.shelf.filed_at)?;
        put(conn, &note)
    })
}

fn later(conn: &Connection, at: &str, previous: &str) -> Result<String, String> {
    if at > previous {
        return Ok(at.to_string());
    }
    conn.query_row(
        "SELECT strftime('%Y-%m-%dT%H:%M:%fZ', ?1, '+0.001 seconds')",
        [previous],
        |r| r.get(0),
    )
    .map_err(storage(UNSAVED))
}

/// Files a note in a course, or back in the Inbox.
pub fn file(conn: &Connection, id: &str, course_id: Option<&str>) -> Result<Note, String> {
    let course_id = existing_course(conn, course_id)?;
    shelve(conn, id, |note, _| {
        note.shelf.course_id = course_id;
        Ok(())
    })?;
    get(conn, id)
}

pub fn pin(conn: &Connection, id: &str, pinned: bool) -> Result<Note, String> {
    shelve(conn, id, |note, _| {
        note.shelf.pinned = pinned;
        Ok(())
    })?;
    get(conn, id)
}

/// Moves a note to Trash.
pub fn trash(conn: &Connection, id: &str) -> Result<(), String> {
    shelve(conn, id, |note, at| {
        if note.shelf.trash.is_some() {
            return Err(no_such_note());
        }
        note.shelf.trash = Some(Trash {
            at: at.to_string(),
            seen: note.versions.clone(),
            purged: false,
        });
        Ok(())
    })
}

/// Takes a note out of Trash.
pub fn restore(conn: &Connection, id: &str) -> Result<Note, String> {
    shelve(conn, id, |note, _| {
        note.shelf.trash = None;
        Ok(())
    })?;
    get(conn, id)
}

/// Deletes one note in Trash for good, or all of them.
pub fn delete_forever(conn: &Connection, id: Option<&str>) -> Result<i64, String> {
    transact(conn, |conn| {
        ai_access::no_attempt_in_progress(conn, Surface::CourseNotes).map_err(refused)?;
        let at = now(conn)?;
        purge_where(conn, "(?1 IS NULL OR id = ?1)", id, Some(&at))
    })
}

/// Deletes for good the notes that have been in Trash for [`TRASH_DAYS`].
/// Dated just after the note was thrown away, so that every device agrees
/// and a note taken out of Trash elsewhere since then stays.
pub fn purge_expired(conn: &Connection) -> Result<i64, String> {
    let limit = clock(conn, &format!("-{TRASH_DAYS} days"))?;
    transact(conn, |conn| {
        purge_where(conn, "trashed_at < ?1", Some(&limit), None)
    })
}

fn purge_where(
    conn: &Connection,
    filter: &str,
    value: Option<&str>,
    at: Option<&str>,
) -> Result<i64, String> {
    let gone: Vec<Row> = conn
        .prepare(&format!(
            "SELECT {ROW_COLUMNS} FROM notes
              WHERE trashed_at IS NOT NULL AND purged = 0 AND {filter}"
        ))
        .and_then(|mut stmt| stmt.query_map([value], stored_row)?.collect())
        .map_err(storage("notes could not be read"))?;
    for mut note in gone.iter().cloned() {
        // With no time given, right after the change it follows.
        let at = later(conn, at.unwrap_or_default(), &note.shelf.filed_at)?;
        note.purge(at);
        put(conn, &note)?;
    }
    Ok(gone.len() as i64)
}

/// Settles a note that was split from another after both were edited apart.
/// `id` is the split-off version. Returns the note to show next.
pub fn resolve(conn: &Connection, id: &str, choice: ConflictChoice) -> Result<Note, String> {
    transact(conn, |conn| {
        let other = get(conn, id)?;
        let Some(original) = other.summary.conflict_of.clone() else {
            return Err(refuse(
                ChatErrorCode::InvalidInput,
                "this note has no other version",
            ));
        };
        // The original may be gone by now; the split-off version then stays.
        let original = get_opt(conn, &original)?;
        shelve(conn, id, |note, _| {
            note.shelf.conflict_of = None;
            Ok(())
        })?;
        match (choice, original) {
            (ConflictChoice::KeepNote, Some(note)) => {
                trash(conn, id)?;
                get(conn, &note.summary.id)
            }
            (ConflictChoice::KeepOther, Some(note)) => {
                let kept = update(
                    conn,
                    &note.summary.id,
                    other.summary.title.as_deref(),
                    &other.body,
                    None,
                )?;
                // What the note said before goes to Trash, not the text chosen.
                let mut rejected = kept_row(conn, id)?;
                rejected.versions.bump(&device(conn)?);
                rejected.text = Text {
                    updated_at: now(conn)?,
                    title: note.summary.title,
                    body: note.body,
                };
                put(conn, &rejected)?;
                trash(conn, id)?;
                Ok(kept)
            }
            _ => get(conn, id),
        }
    })
}

// ── Sync ────────────────────────────────────────────────────────────

/// Every note as it goes to a paired device.
pub fn sync_rows(conn: &Connection) -> Result<Vec<SyncRow>, String> {
    let rows: Vec<Row> = conn
        .prepare(&format!("SELECT {ROW_COLUMNS} FROM notes ORDER BY id"))
        .and_then(|mut stmt| stmt.query_map([], stored_row)?.collect())
        .map_err(storage("notes could not be read"))?;
    rows.into_iter()
        .map(|note| {
            Ok(SyncRow {
                row_id: note.id.clone(),
                operation: "update".to_string(),
                updated_at: note
                    .text
                    .updated_at
                    .clone()
                    .max(note.shelf.filed_at.clone()),
                data: Some(serde_json::to_value(note).map_err(|e| e.to_string())?),
            })
        })
        .collect()
}

/// Merges notes from a paired device. Returns how many changed here. A note
/// this version cannot read is left out; the rest still arrive.
pub fn apply_sync_rows(conn: &Connection, rows: &[SyncRow]) -> Result<i64, String> {
    let mut changed = 0;
    for sent in rows {
        let Some(theirs) = sent
            .data
            .clone()
            .and_then(|data| serde_json::from_value::<Row>(data).ok())
            .filter(|note| note.id == sent.row_id && is_anchor_kind(&note.source.anchor_kind))
        else {
            log::warn!("sync: a note from a paired device could not be read");
            continue;
        };
        let (kept, copy) = match row(conn, &theirs.id)? {
            None => (theirs, None),
            Some(mine) => {
                let (kept, copy) = merge::merge(&mine, &theirs);
                if kept == mine && copy.is_none() {
                    continue;
                }
                (kept, copy)
            }
        };
        put(conn, &kept)?;
        changed += 1;
        if let Some(copy) = copy {
            if row(conn, &copy.id)?.is_none() {
                put(conn, &copy)?;
                changed += 1;
            }
        }
    }
    Ok(changed)
}

// ── Chat ────────────────────────────────────────────────────────────

/// Formats a single note as plain markdown for AI chat context.
fn format_note_markdown(note: &Note) -> String {
    let n = &note.summary;
    let mut out = format!("### {}\n", n.heading);
    let mut meta: Vec<String> = Vec::new();
    if let Some(course) = n.source_course_title.as_ref().or(n.course_title.as_ref()) {
        meta.push(format!("Course: {course}"));
    }
    if let Some(el) = n.element_title.as_deref() {
        meta.push(format!("Lesson: {el}"));
    }
    if let Some(ts) = n.video_timestamp_seconds {
        let mut anchor = format!("Timestamp: {}", format_timestamp(ts));
        if let Some(lbl) = n.anchor_label.as_deref() {
            anchor.push_str(&format!(" ({lbl})"));
        }
        meta.push(anchor);
    } else if let Some(lbl) = n.anchor_label.as_deref() {
        meta.push(format!("Section: {lbl}"));
    }
    if !meta.is_empty() {
        out.push_str(&format!("*{}*\n\n", meta.join(" · ")));
    }
    out.push_str(&note.body);
    out
}

/// Renders one note for AI chat context, returning `(text, truncated)`.
pub fn render_note_for_chat(
    conn: &Connection,
    note_id: &str,
    max_chars: usize,
) -> Result<Option<(String, bool)>, String> {
    let Some(n) = get_opt(conn, note_id)? else {
        return Ok(None);
    };
    let rendered = format_note_markdown(&n);
    if rendered.chars().count() > max_chars {
        Ok(Some((rendered.chars().take(max_chars).collect(), true)))
    } else {
        Ok(Some((rendered, false)))
    }
}

/// Renders one course's notes for AI chat context, returning `(text, truncated)`.
pub fn render_notebook_for_chat(
    conn: &Connection,
    course_id: &str,
    max_chars: usize,
) -> Result<(String, bool), String> {
    let notes = for_course(conn, course_id)?;
    if notes.is_empty() {
        return Ok((
            "The learner has no notes on this course.".to_string(),
            false,
        ));
    }
    let mut out = String::new();
    let mut chars_used = 0usize;
    let mut truncated = false;
    for (idx, n) in notes.iter().enumerate() {
        let entry = format_note_markdown(n);
        let sep = if idx == 0 { "" } else { "\n\n---\n\n" };
        let needed = sep.chars().count() + entry.chars().count();
        if chars_used + needed > max_chars {
            let remaining = max_chars.saturating_sub(chars_used + sep.chars().count());
            if remaining > 32 {
                out.push_str(sep);
                out.extend(entry.chars().take(remaining));
            }
            truncated = true;
            break;
        }
        out.push_str(sep);
        out.push_str(&entry);
        chars_used += needed;
    }
    Ok((out, truncated))
}

/// Keeps a saved chat note in the notebook, at the first lesson it cites.
/// Keeping the same note twice makes one note.
pub fn save_from_chat(conn: &Connection, artifact_id: &str) -> Result<Note, String> {
    ai_access::no_attempt_in_progress(conn, Surface::ChatState).map_err(refused)?;
    let item = chat_store::artifact(conn, artifact_id).map_err(|e| e.to_string())?;
    let artifact::Body::Note { text } = &item.body else {
        return Err(refuse(
            ChatErrorCode::InvalidInput,
            "only a note can be saved to the notebook",
        ));
    };
    if item.status != "saved" {
        return Err(refuse(ChatErrorCode::InvalidInput, "save the note first"));
    }
    let lesson = item.sources.iter().find(|s| s.kind == "lesson");
    insert(
        conn,
        lesson.map(|s| (s.course_id.as_str(), s.element_id.as_str())),
        &item.title,
        text,
    )
}

/// Adds a note from chat, at the lesson it is about. It is filed in the
/// lesson's course when the learner is taking it, and left in the Inbox
/// otherwise. The same text at the same lesson is kept once.
///
/// Refused during an attempt (not flagged here: callers apply their own
/// check first, which flags where it should) and for text that holds an
/// assessment item. Both checks run in the same transaction as the write:
/// the caller's, or one of its own when the caller has none.
pub fn insert(
    conn: &Connection,
    at: Option<(&str, &str)>,
    title: &str,
    text: &str,
) -> Result<Note, String> {
    transact(conn, |conn| {
        let title = clean_opt(Some(title), MAX_LABEL_CHARS);
        may_write(conn, title.as_deref(), text.trim())?;
        // The course or lesson may have been removed since chat cited it.
        let mut source = Source {
            origin: Some("chat".into()),
            anchor_kind: "course".into(),
            ..Source::default()
        };
        let mut course_id = None;
        if let Some((course, element)) = at {
            if let Some(title) = course_title(conn, course)? {
                source.course_id = Some(course.to_string());
                source.course_title = Some(title);
                if let Some((id, title)) = lesson(conn, course, element)? {
                    source.element_id = Some(id);
                    source.element_title = Some(title);
                    source.anchor_kind = "element".into();
                }
                course_id = is_taking(conn, course)?.then(|| course.to_string());
            }
        }
        let existing = select(
            conn,
            "n.trashed_at IS NULL AND n.source_course_id IS ?1 AND n.element_id IS ?2
             AND n.body = ?3",
            &[&source.course_id, &source.element_id, &text],
        )?
        .pop();
        match existing {
            Some(note) => Ok(note),
            None => add(conn, title, text, course_id, source),
        }
    })
}

#[cfg(test)]
mod tests;
