//! Course lengths and time-based progress for every course on this device.
//! The rules for an element's length are in [`crate::domain::course_timing`];
//! this module reads the elements and the learner's progress from the
//! database and adds them up.

use std::collections::{BTreeMap, HashMap, HashSet};

use rusqlite::params;

use crate::domain::course_timing::{
    element_seconds, percent_by_time, CourseTiming, CourseTimingProgress, ElementLengthInput,
};
use crate::enrollment::{self, EnrollmentError};

struct TimedElement {
    id: String,
    title: String,
    seconds: i64,
}

#[derive(Default)]
struct CourseElements {
    elements: Vec<TimedElement>,
    estimated: bool,
}

/// Length and, where the learner is enrolled, time-based progress for every
/// local course and tutorial.
pub fn list(db: &crate::db::Database) -> Result<Vec<CourseTiming>, EnrollmentError> {
    let mut by_course: BTreeMap<String, CourseElements> = BTreeMap::new();
    {
        let mut stmt = db.conn().prepare("SELECT id FROM courses")?;
        for id in stmt.query_map([], |row| row.get::<_, String>(0))? {
            by_course.entry(id?).or_default();
        }
    }
    {
        let mut stmt = db.conn().prepare(
            "SELECT c.course_id, e.id, e.title, e.element_type, e.duration_seconds, e.content_inline \
             FROM course_elements e JOIN course_chapters c ON c.id = e.chapter_id \
             ORDER BY c.course_id, c.position, e.position",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, Option<i64>>(4)?,
                row.get::<_, Option<String>>(5)?,
            ))
        })?;
        for row in rows {
            let (course_id, id, title, element_type, duration_seconds, content_inline) = row?;
            let (seconds, estimated) = element_seconds(ElementLengthInput {
                element_type: &element_type,
                duration_seconds,
                content_inline: content_inline.as_deref(),
            });
            let entry = by_course.entry(course_id).or_default();
            entry.estimated |= estimated;
            entry.elements.push(TimedElement { id, title, seconds });
        }
    }

    // The most recently active enrolment per course: the one the player
    // shows and records into.
    let mut latest: HashMap<String, crate::domain::enrollment::Enrollment> = HashMap::new();
    for e in enrollment::list(db, None)? {
        latest.entry(e.course_id.clone()).or_insert(e);
    }

    let mut out = Vec::with_capacity(by_course.len());
    for (course_id, course) in by_course {
        let total_seconds: i64 = course.elements.iter().map(|e| e.seconds).sum();
        let progress = match latest.get(&course_id) {
            Some(enrolment) => Some(progress_for(
                db,
                &course_id,
                &course,
                total_seconds,
                enrolment,
            )?),
            None => None,
        };
        out.push(CourseTiming {
            course_id,
            total_seconds,
            element_count: course.elements.len() as i64,
            estimated: course.estimated,
            progress,
        });
    }
    Ok(out)
}

fn progress_for(
    db: &crate::db::Database,
    course_id: &str,
    course: &CourseElements,
    total_seconds: i64,
    enrolment: &crate::domain::enrollment::Enrollment,
) -> Result<CourseTimingProgress, EnrollmentError> {
    let mut completed_ids: HashSet<String> = HashSet::new();
    let mut any_activity = false;
    {
        let mut stmt = db
            .conn()
            .prepare("SELECT element_id, status FROM element_progress WHERE enrollment_id = ?1")?;
        let rows = stmt.query_map(params![enrolment.id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        for row in rows {
            let (element_id, status) = row?;
            any_activity = true;
            if status == "completed" {
                completed_ids.insert(element_id);
            }
        }
    }
    let finished = enrolment.completed_at.is_some();
    // Progress rows for lessons the course no longer has count for nothing.
    let completed_seconds: i64 = if finished {
        total_seconds
    } else {
        course
            .elements
            .iter()
            .filter(|e| completed_ids.contains(&e.id))
            .map(|e| e.seconds)
            .sum()
    };
    let next = if finished {
        None
    } else {
        enrollment::resume_lesson(db, course_id, None)?
            .and_then(|lesson| course.elements.iter().find(|e| e.id == lesson.element_id))
    };
    Ok(CourseTimingProgress {
        enrollment_id: enrolment.id.clone(),
        started: finished || any_activity || enrolment.last_element_id.is_some(),
        completed: finished,
        completed_seconds,
        remaining_seconds: (total_seconds - completed_seconds).max(0),
        percent: percent_by_time(completed_seconds, total_seconds, finished),
        next_element_id: next.map(|e| e.id.clone()),
        next_element_title: next.map(|e| e.title.clone()),
        next_element_seconds: next.map(|e| e.seconds),
    })
}

#[cfg(test)]
mod tests {
    use super::list;
    use crate::db::Database;
    use rusqlite::params;

    fn test_db() -> Database {
        let db = Database::open_in_memory().expect("in-memory db");
        db.run_migrations().expect("migrations");
        db
    }

    fn insert_course(db: &Database, id: &str) {
        db.conn()
            .execute(
                "INSERT INTO courses (id, title, author_address) VALUES (?1, ?1, 'author')",
                params![id],
            )
            .unwrap();
    }

    fn insert_element(
        db: &Database,
        chapter: &str,
        id: &str,
        position: i64,
        kind: &str,
        duration: Option<i64>,
        inline: Option<&str>,
    ) {
        db.conn()
            .execute(
                "INSERT INTO course_elements (id, chapter_id, title, element_type, position, duration_seconds, content_inline) \
                 VALUES (?1, ?2, ?1, ?3, ?4, ?5, ?6)",
                params![id, chapter, kind, position, duration, inline],
            )
            .unwrap();
    }

    fn enrol(db: &Database, id: &str, course: &str) {
        db.conn()
            .execute(
                "INSERT INTO enrollments (id, course_id) VALUES (?1, ?2)",
                params![id, course],
            )
            .unwrap();
    }

    fn complete(db: &Database, enrolment: &str, element: &str) {
        db.conn()
            .execute(
                "INSERT INTO element_progress (id, enrollment_id, element_id, status) VALUES (?1, ?2, ?3, 'completed')",
                params![format!("{enrolment}-{element}"), enrolment, element],
            )
            .unwrap();
    }

    /// A course of 20 minutes of video, 10 minutes of reading and a
    /// three-question quiz, in that order.
    fn seeded() -> Database {
        let db = test_db();
        insert_course(&db, "c1");
        db.conn()
            .execute(
                "INSERT INTO course_chapters (id, course_id, title, position) VALUES ('ch1', 'c1', 'One', 0)",
                [],
            )
            .unwrap();
        let reading = vec!["word"; 2000].join(" ");
        insert_element(&db, "ch1", "video", 0, "video", Some(1200), None);
        insert_element(&db, "ch1", "reading", 1, "text", None, Some(&reading));
        insert_element(
            &db,
            "ch1",
            "quiz",
            2,
            "quiz",
            None,
            Some(r#"{"questions":[{},{},{}]}"#),
        );
        db
    }

    #[test]
    fn totals_add_recorded_and_estimated_lengths() {
        let db = seeded();
        insert_course(&db, "empty");
        let timings = list(&db).unwrap();
        let c1 = timings.iter().find(|t| t.course_id == "c1").unwrap();
        assert_eq!(c1.total_seconds, 1200 + 600 + 180);
        assert_eq!(c1.element_count, 3);
        assert!(c1.estimated);
        assert!(c1.progress.is_none());
        let empty = timings.iter().find(|t| t.course_id == "empty").unwrap();
        assert_eq!(empty.total_seconds, 0);
        assert!(!empty.estimated);
    }

    #[test]
    fn enrolled_but_untouched_is_not_started() {
        let db = seeded();
        enrol(&db, "e1", "c1");
        let progress = list(&db).unwrap()[0].progress.clone().unwrap();
        assert!(!progress.started);
        assert_eq!(progress.percent, Some(0));
        assert_eq!(progress.remaining_seconds, 1980);
        assert_eq!(progress.next_element_id.as_deref(), Some("video"));
        assert_eq!(progress.next_element_seconds, Some(1200));
    }

    #[test]
    fn percent_is_completed_time_over_total_time_not_lesson_count() {
        let db = seeded();
        enrol(&db, "e1", "c1");
        complete(&db, "e1", "video");
        let progress = list(&db).unwrap()[0].progress.clone().unwrap();
        assert!(progress.started);
        // One lesson of three, but 1200 of 1980 seconds: 60%, not 33%.
        assert_eq!(progress.completed_seconds, 1200);
        assert_eq!(progress.percent, Some(60));
        assert_eq!(progress.remaining_seconds, 780);
        assert_eq!(progress.next_element_id.as_deref(), Some("reading"));
        assert_eq!(progress.next_element_seconds, Some(600));
    }

    #[test]
    fn a_finished_course_is_complete_with_nothing_next() {
        let db = seeded();
        enrol(&db, "e1", "c1");
        db.conn()
            .execute(
                "UPDATE enrollments SET completed_at = datetime('now'), status = 'completed' WHERE id = 'e1'",
                [],
            )
            .unwrap();
        let progress = list(&db).unwrap()[0].progress.clone().unwrap();
        assert!(progress.completed);
        assert_eq!(progress.percent, Some(100));
        assert_eq!(progress.remaining_seconds, 0);
        assert_eq!(progress.next_element_id, None);
    }

    #[test]
    fn progress_on_a_removed_lesson_counts_for_nothing() {
        let db = seeded();
        enrol(&db, "e1", "c1");
        complete(&db, "e1", "video");
        db.conn().execute("PRAGMA foreign_keys = OFF", []).unwrap();
        db.conn()
            .execute("DELETE FROM course_elements WHERE id = 'video'", [])
            .unwrap();
        let progress = list(&db).unwrap()[0].progress.clone().unwrap();
        // Activity exists, so the course counts as started, at 0% by time.
        assert!(progress.started);
        assert_eq!(progress.completed_seconds, 0);
        assert_eq!(progress.percent, Some(0));
    }
}
