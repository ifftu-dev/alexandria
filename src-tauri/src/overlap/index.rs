//! Which courses may share text with one: the hashes of every known course,
//! or an even sample of them once they outgrow a phone. It names candidates
//! and proves nothing.

use rusqlite::{params, Connection, OptionalExtension};

use super::course::CourseFingerprint;

/// Stored hashes a device keeps at most, about 15 MB. Past it half of them go
/// instead of a whole course. A long copy is still found then; a single
/// paragraph may not be.
const MAX_MARKS: i64 = 1_000_000;

/// Where a course's fingerprint came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Text,
    Published,
}

/// A published course whose fingerprint is not in the index yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pending {
    pub course_id: String,
    pub release: String,
    pub fingerprint_cid: Option<String>,
    /// Each written lesson: its id, and its text or the hash that names it.
    pub lessons: Vec<(String, LessonBody)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LessonBody {
    Here(String),
    Named(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub course_id: String,
    /// Sampled hashes in common.
    pub shared: u32,
}

/// Names one release of a course. Courses that come with the app have no
/// document to name them.
const RELEASE: &str = "COALESCE(c.content_cid, 'v' || c.version)";

/// The next course to index. One that could not be read waits ten minutes,
/// then twice as long each time, up to about three days.
pub fn next_pending(conn: &Connection, now: i64) -> rusqlite::Result<Option<Pending>> {
    let found = conn
        .query_row(
            &format!(
                "SELECT c.id, {RELEASE}, c.fingerprint_cid FROM courses c
                 LEFT JOIN course_prints p ON p.course_id = c.id
                 WHERE c.status = 'published' AND (p.id IS NULL OR p.release != {RELEASE}
                     OR (p.source = 'missing'
                         AND p.checked_at + (600 << min(p.attempts, 9)) <= ?1))
                 ORDER BY p.id IS NOT NULL, p.checked_at, c.id LIMIT 1"
            ),
            [now],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;
    let Some((course_id, release, fingerprint_cid)) = found else {
        return Ok(None);
    };
    let course_id: String = course_id;
    let lessons = written_lessons(conn, &course_id)?;
    Ok(Some(Pending {
        course_id,
        release,
        fingerprint_cid,
        lessons,
    }))
}

/// The written lessons of a course in order, each with its text or the hash
/// that names it.
pub fn written_lessons(
    conn: &Connection,
    course_id: &str,
) -> rusqlite::Result<Vec<(String, LessonBody)>> {
    conn.prepare(
        "SELECT e.id, e.content_inline, e.content_cid FROM course_elements e
             JOIN course_chapters ch ON ch.id = e.chapter_id
             WHERE ch.course_id = ?1 AND e.element_type = 'text'
             ORDER BY ch.position, e.position, e.id",
    )?
    .query_map([course_id], |row| {
        let (here, named): (Option<String>, Option<String>) = (row.get(1)?, row.get(2)?);
        let body = match (here, named) {
            (Some(text), _) => LessonBody::Here(text),
            (None, Some(hash)) => LessonBody::Named(hash),
            (None, None) => LessonBody::Here(String::new()),
        };
        Ok((row.get(0)?, body))
    })?
    .collect()
}

/// Keeps a course's sampled hashes in place of those of its last release.
pub fn store(
    conn: &Connection,
    pending: &Pending,
    found: Option<(Source, &CourseFingerprint)>,
    now: i64,
) -> Result<(), String> {
    store_within(conn, pending, found, now, MAX_MARKS)
}

fn store_within(
    conn: &Connection,
    pending: &Pending,
    found: Option<(Source, &CourseFingerprint)>,
    now: i64,
    limit: i64,
) -> Result<(), String> {
    crate::db::with_transaction(conn, || {
        write(conn, pending, found, now, limit).map_err(|e| e.to_string())
    })
}

fn write(
    conn: &Connection,
    pending: &Pending,
    found: Option<(Source, &CourseFingerprint)>,
    now: i64,
    limit: i64,
) -> rusqlite::Result<()> {
    // Deleted or republished while the fingerprint was worked out.
    let current = conn.query_row(
        &format!("SELECT EXISTS(SELECT 1 FROM courses c WHERE c.id = ?1 AND {RELEASE} = ?2)"),
        params![pending.course_id, pending.release],
        |row| row.get::<_, bool>(0),
    )?;
    if !current {
        return Ok(());
    }
    let (source, letters) = match found {
        Some((Source::Text, print)) => ("text", print.letters()),
        Some((Source::Published, print)) => ("published", print.letters()),
        None => ("missing", 0),
    };
    let id: i64 = conn.query_row(
        "INSERT INTO course_prints (course_id, release, source, letters, checked_at)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(course_id) DO UPDATE SET
             attempts = CASE WHEN release = excluded.release AND excluded.source = 'missing'
                 THEN attempts + 1 ELSE 0 END,
             release = excluded.release, source = excluded.source,
             letters = excluded.letters, checked_at = excluded.checked_at
         RETURNING id",
        params![
            pending.course_id,
            pending.release,
            source,
            letters as i64,
            now
        ],
        |row| row.get(0),
    )?;
    conn.execute("DELETE FROM course_marks WHERE print_id = ?1", [id])?;
    let Some((_, print)) = found else {
        return Ok(());
    };
    let bits = sample_bits(conn)?;
    {
        let mut insert =
            conn.prepare("INSERT OR IGNORE INTO course_marks (hash, print_id) VALUES (?1, ?2)")?;
        for hash in sampled(print, bits) {
            insert.execute(params![hash, id])?;
        }
    }
    coarsen(conn, bits, limit)
}

/// Halves the sample until it fits.
fn coarsen(conn: &Connection, mut bits: u32, limit: i64) -> rusqlite::Result<()> {
    let count = || {
        conn.query_row("SELECT count(*) FROM course_marks", [], |row| {
            row.get::<_, i64>(0)
        })
    };
    while count()? > limit && bits < 32 {
        bits += 1;
        conn.execute(
            "DELETE FROM course_marks WHERE hash & ?1 != 0",
            [(1_i64 << bits) - 1],
        )?;
        conn.execute("UPDATE course_marks_sample SET bits = ?1", [bits])?;
    }
    Ok(())
}

fn sample_bits(conn: &Connection) -> rusqlite::Result<u32> {
    conn.query_row("SELECT bits FROM course_marks_sample", [], |row| row.get(0))
}

/// The winnowed hashes are the small ones of their windows, which shows in
/// the high bits only, so the low bits sample evenly.
fn sampled(print: &CourseFingerprint, bits: u32) -> Vec<i64> {
    let mut hashes: Vec<i64> = print
        .marks()
        .iter()
        .map(|mark| mark.hash as i64)
        .filter(|hash| hash & ((1 << bits) - 1) == 0)
        .collect();
    hashes.dedup();
    hashes
}

/// Courses that may share text with `print`, most likely first, without
/// `course_id` itself.
pub fn candidates(
    conn: &Connection,
    course_id: &str,
    print: &CourseFingerprint,
    most: u32,
) -> rusqlite::Result<Vec<Candidate>> {
    let hashes = sampled(print, sample_bits(conn)?);
    let hashes = serde_json::to_string(&hashes)
        .map_err(|e| rusqlite::Error::ToSqlConversionFailure(e.into()))?;
    conn.prepare(
        "SELECT p.course_id, count(*) AS shared FROM json_each(?1) h
         CROSS JOIN course_marks m ON m.hash = h.value
         JOIN course_prints p ON p.id = m.print_id
         WHERE p.course_id != ?2
         GROUP BY p.id
         ORDER BY shared DESC, p.course_id LIMIT ?3",
    )?
    .query_map(params![hashes, course_id, most], |row| {
        Ok(Candidate {
            course_id: row.get(0)?,
            shared: row.get(1)?,
        })
    })?
    .collect()
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::super::Text;
    use super::*;
    use crate::db::Database;

    fn database() -> Database {
        let db = Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        db.conn().execute("DELETE FROM courses", []).unwrap();
        db
    }

    fn publish(db: &Database, id: &str, text: &str) {
        db.conn()
            .execute_batch(&format!(
                "INSERT INTO courses (id, title, author_address, content_cid, status)
                     VALUES ('{id}', '{id}', 'author', 'release-{id}', 'published');
                 INSERT INTO course_chapters (id, course_id, title, position)
                     VALUES ('ch-{id}', '{id}', 'One', 0);
                 INSERT INTO course_elements (id, chapter_id, title, element_type, content_inline, position)
                     VALUES ('el-{id}', 'ch-{id}', 'One', 'text', '{text}', 0);"
            ))
            .unwrap();
    }

    fn prose(seed: u64, words: u64) -> String {
        let mut state = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
        (0..words)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                format!("{} ", state % 100_000)
            })
            .collect()
    }

    fn print(text: &str) -> CourseFingerprint {
        CourseFingerprint::new([("one".to_string(), Text::new(&[text]))])
    }

    /// Indexes everything that waits, as the job does, reading inline text.
    fn index(db: &Database, now: i64, limit: i64) {
        while let Some(pending) = next_pending(db.conn(), now).unwrap() {
            let LessonBody::Here(text) = &pending.lessons[0].1 else {
                store_within(db.conn(), &pending, None, now, limit).unwrap();
                continue;
            };
            let found = print(text);
            store_within(
                db.conn(),
                &pending,
                Some((Source::Text, &found)),
                now,
                limit,
            )
            .unwrap();
        }
    }

    #[test]
    fn a_copy_finds_its_source_and_only_its_source() {
        let db = database();
        let text = prose(1, 600);
        publish(&db, "source", &text);
        for n in 2..20 {
            publish(&db, &format!("other-{n}"), &prose(n, 600));
        }
        index(&db, 0, MAX_MARKS);
        let copy = print(&format!("{} {text}", prose(50, 400)));
        let found = candidates(db.conn(), "copy", &copy, 10).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].course_id, "source");
        assert!(candidates(db.conn(), "source", &copy, 10)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn a_new_release_replaces_the_old_and_a_deleted_course_leaves() {
        let db = database();
        let (first, second) = (prose(1, 600), prose(2, 600));
        publish(&db, "course", &first);
        index(&db, 0, MAX_MARKS);
        assert_eq!(next_pending(db.conn(), 0).unwrap(), None);
        db.conn()
            .execute_batch(&format!(
                "UPDATE courses SET content_cid = 'next' WHERE id = 'course';
                 UPDATE course_elements SET content_inline = '{second}' WHERE id = 'el-course';"
            ))
            .unwrap();
        index(&db, 0, MAX_MARKS);
        let find = |text| candidates(db.conn(), "x", &print(text), 10).unwrap().len();
        assert_eq!((find(&first), find(&second)), (0, 1));
        db.conn().execute("DELETE FROM courses", []).unwrap();
        assert_eq!(find(&second), 0);
    }

    #[test]
    fn a_course_that_cannot_be_read_waits_longer_each_time() {
        let db = database();
        publish(&db, "course", "");
        db.conn()
            .execute(
                "UPDATE course_elements SET content_inline = NULL, content_cid = 'away'",
                [],
            )
            .unwrap();
        let waits = |now| next_pending(db.conn(), now).unwrap().is_none();
        index(&db, 0, MAX_MARKS);
        assert!(waits(599));
        assert!(!waits(600));
        index(&db, 600, MAX_MARKS);
        assert!(waits(1_799));
        assert!(!waits(1_800));
    }

    #[test]
    fn a_full_index_gets_coarser_and_still_finds_a_copy() {
        let db = database();
        let text = prose(1, 4_000);
        publish(&db, "source", &text);
        for n in 2..30 {
            publish(&db, &format!("other-{n}"), &prose(n, 1_000));
        }
        index(&db, 0, 1_000);
        let kept: i64 = db
            .conn()
            .query_row("SELECT count(*) FROM course_marks", [], |row| row.get(0))
            .unwrap();
        assert!(kept <= 1_000 && kept > 300, "{kept}");
        assert!(sample_bits(db.conn()).unwrap() > 0);
        let found = candidates(db.conn(), "copy", &print(&text), 10).unwrap();
        assert_eq!(found[0].course_id, "source");
    }

    /// Size and speed of a full index. Run with `--ignored --nocapture`.
    #[test]
    #[ignore = "measures a full index"]
    fn measure_a_full_index() {
        let folder = tempfile::tempdir().unwrap();
        let conn = Connection::open(folder.path().join("marks.db")).unwrap();
        conn.execute_batch(
            "CREATE TABLE courses (id TEXT PRIMARY KEY, content_cid TEXT, version INTEGER);",
        )
        .unwrap();
        let schema = include_str!("../db/course_overlap.sql");
        conn.execute_batch(schema).unwrap();
        conn.execute("UPDATE course_marks_sample SET bits = 0", [])
            .unwrap();
        // A course of about 8,000 words: 3,000 hashes, no two courses alike.
        let synthetic = |course: u64| {
            CourseFingerprint::with_hashes((0..3_000).map(|n| {
                let x = (course * 3_000 + n + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15);
                let x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
                let x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
                x ^ (x >> 31)
            }))
        };
        let mut slowest = std::time::Duration::ZERO;
        let started = Instant::now();
        for n in 0..1_000_u64 {
            let id = format!("course-{n}");
            conn.execute("INSERT INTO courses VALUES (?1, 'r', 1, NULL)", [&id])
                .unwrap();
            let pending = Pending {
                course_id: id,
                release: "r".into(),
                fingerprint_cid: None,
                lessons: vec![],
            };
            let found = synthetic(n);
            let one = Instant::now();
            store(&conn, &pending, Some((Source::Published, &found)), 0).unwrap();
            slowest = slowest.max(one.elapsed());
        }
        let count: i64 = conn
            .query_row("SELECT count(*) FROM course_marks", [], |row| row.get(0))
            .unwrap();
        let bytes: i64 = conn
            .query_row(
                "SELECT page_count * page_size FROM pragma_page_count, pragma_page_size",
                [],
                |r| r.get(0),
            )
            .unwrap();
        let one = Instant::now();
        let found = candidates(&conn, "x", &synthetic(7), 10).unwrap();
        eprintln!(
            "1,000 courses of 3,000 marks in {:?}, slowest {slowest:?}; {count} marks at {} bits, {:.1} MB; lookup {:?}, {found:?}",
            started.elapsed(),
            sample_bits(&conn).unwrap(),
            bytes as f64 / 1e6,
            one.elapsed(),
        );
    }
}
