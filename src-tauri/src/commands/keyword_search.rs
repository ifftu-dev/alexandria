use crate::council::effects::stopped_courses;
use crate::db::executor::DatabaseWorkload;
use crate::keyword_search::{search, KeywordHit};
use crate::profile::scope::ProfileState as State;
use crate::AppState;
use rusqlite::Connection;
use serde::Serialize;

/// A lesson the palette can go to.
#[derive(Debug, PartialEq, Serialize)]
pub struct LessonTitle {
    pub id: String,
    pub title: String,
    pub course_id: String,
    pub course_title: String,
}

/// Every lesson of the courses the learner is taking or has finished, in
/// course order. The page ranks them as the learner types. Refused while an
/// assessment is in progress, like the rest of the palette.
#[tauri::command]
pub async fn lesson_titles(state: State<'_, AppState>) -> Result<Vec<LessonTitle>, String> {
    super::with_conn(&state, "palette.lesson_titles", |conn| {
        alexandria_studio::gate::require_no_assessment(conn).map_err(|err| err.to_string())?;
        lessons(conn).map_err(|err| err.to_string())
    })
    .await
}

fn lessons(conn: &Connection) -> rusqlite::Result<Vec<LessonTitle>> {
    let stopped = stopped_courses(conn)?;
    let mut stmt = conn.prepare(
        "SELECT el.id, el.title, c.id, c.title
           FROM courses c
           JOIN course_chapters ch ON ch.course_id = c.id
           JOIN course_elements el ON el.chapter_id = ch.id
          WHERE c.id IN (SELECT course_id FROM enrollments WHERE status <> 'dropped')
          ORDER BY c.title, c.id, ch.position, el.position",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(LessonTitle {
            id: r.get(0)?,
            title: r.get(1)?,
            course_id: r.get(2)?,
            course_title: r.get(3)?,
        })
    })?;
    let mut lessons = rows.collect::<rusqlite::Result<Vec<_>>>()?;
    lessons.retain(|lesson| !stopped.contains(&lesson.course_id));
    Ok(lessons)
}

#[tauri::command]
pub async fn keyword_search(
    state: State<'_, AppState>,
    query: String,
) -> Result<Vec<KeywordHit>, String> {
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "palette.keyword_search",
            move |db| {
                let mut hits = search(db.conn(), &query).map_err(|err| err.to_string())?;
                let stopped = stopped_courses(db.conn()).map_err(|err| err.to_string())?;
                hits.retain(|hit| !is_stopped(&stopped, hit));
                Ok(hits)
            },
        )
        .await
}

/// Whether a followed council keeps this hit out of search.
pub(super) fn is_stopped(stopped: &std::collections::BTreeSet<String>, hit: &KeywordHit) -> bool {
    matches!(hit.kind.as_str(), "course" | "catalog") && stopped.contains(&hit.id)
}

#[cfg(test)]
mod tests {
    use crate::db::Database;

    fn ids(db: &Database, query: &str) -> Vec<String> {
        super::search(db.conn(), query)
            .unwrap()
            .into_iter()
            .map(|hit| hit.id)
            .collect()
    }

    #[test]
    fn keyword_search_ranks_prefixes_in_a_migrated_profile() {
        let db = Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        db.conn()
            .execute_batch(
                "INSERT INTO courses (id, title, author_address) VALUES
             ('one', 'Networks', 'author'),
             ('two', 'Secure networks', 'author');",
            )
            .unwrap();
        assert_eq!(ids(&db, "sec netw"), ["two", "one"]);
    }

    #[test]
    fn edits_replacements_and_deletions_are_visible_at_the_next_search() {
        let db = Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        db.conn().execute_batch(
            "INSERT INTO subject_fields (id, name) VALUES ('field', 'Field');
             INSERT INTO subjects (id, name, subject_field_id) VALUES ('subject', 'Subject', 'field');
             INSERT INTO skills (id, name, subject_id) VALUES ('s', 'Arithmetic', 'subject');"
        ).unwrap();
        assert_eq!(ids(&db, "arith"), ["s"]);
        db.conn()
            .execute("UPDATE skills SET name = 'Études' WHERE id = 's'", [])
            .unwrap();
        assert_eq!(ids(&db, "etu"), ["s"]);
        assert!(ids(&db, "arith").is_empty());
        db.conn().execute("INSERT OR REPLACE INTO skills (id, name, subject_id) VALUES ('s', '数学', 'subject')", []).unwrap();
        assert_eq!(ids(&db, "数"), ["s"]);
        assert!(ids(&db, "etu").is_empty());
        db.conn()
            .execute("DELETE FROM skills WHERE id = 's'", [])
            .unwrap();
        assert!(ids(&db, "数").is_empty());
    }

    #[test]
    fn arriving_course_announcements_are_searchable_before_install() {
        let db = Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        db.conn().execute(
            "INSERT INTO catalog (course_id, title, author_address, content_cid, published_at, signature)
             VALUES ('course', 'Optical engineering', 'author', 'content', 'today', 'signature')", []
        ).unwrap();
        let hits = super::search(db.conn(), "optic eng").unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!((&*hits[0].kind, &*hits[0].id), ("catalog", "course"));
    }

    #[test]
    fn only_active_classrooms_with_current_profile_membership_can_match() {
        let db = Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        db.conn()
            .execute_batch(
                "INSERT INTO classrooms (id, name, owner_did) VALUES
               ('mine', 'Biology lab', 'other'), ('theirs', 'Biology research', 'other');
             INSERT INTO classroom_members (classroom_id, did) VALUES
               ('mine', 'learner'), ('theirs', 'other');",
            )
            .unwrap();
        assert!(ids(&db, "biol").is_empty());
        db.conn()
            .execute(
                "INSERT INTO app_settings (key, value) VALUES ('identity.local_did', 'learner')",
                [],
            )
            .unwrap();
        assert_eq!(ids(&db, "biol"), ["mine"]);
        db.conn()
            .execute(
                "UPDATE classrooms SET status = 'archived' WHERE id = 'mine'",
                [],
            )
            .unwrap();
        assert!(ids(&db, "biol").is_empty());
        db.conn().execute_batch("UPDATE classrooms SET status = 'active'; DELETE FROM classroom_members WHERE did = 'learner';").unwrap();
        assert!(ids(&db, "biol").is_empty());
    }

    #[test]
    fn lessons_come_from_courses_being_taken_in_course_order() {
        let db = Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        db.conn()
            .execute_batch(
                "INSERT INTO courses (id, title, author_address) VALUES
                   ('taken', 'Sorting', 'a'), ('left', 'Graphs', 'a'), ('seen', 'Trees', 'a');
                 INSERT INTO enrollments (id, course_id, status) VALUES
                   ('e1', 'taken', 'active'), ('e2', 'left', 'dropped');
                 INSERT INTO course_chapters (id, course_id, title, position) VALUES
                   ('c2', 'taken', 'Two', 1), ('c1', 'taken', 'One', 0),
                   ('c3', 'left', 'One', 0), ('c4', 'seen', 'One', 0);
                 INSERT INTO course_elements (id, chapter_id, title, element_type, position) VALUES
                   ('merge', 'c2', 'Merge sort', 'text', 0), ('insert', 'c1', 'Insertion sort', 'text', 1),
                   ('bubble', 'c1', 'Bubble sort', 'text', 0), ('dfs', 'c3', 'Depth first', 'text', 0),
                   ('avl', 'c4', 'AVL', 'text', 0);",
            )
            .unwrap();
        let found = super::lessons(db.conn()).unwrap();
        let ids: Vec<_> = found.iter().map(|lesson| lesson.id.as_str()).collect();
        assert_eq!(ids, ["bubble", "insert", "merge"]);
        assert_eq!(found[0].course_title, "Sorting");
    }

    #[test]
    fn absent_index_empty_index_and_punctuation_return_empty_results() {
        let db = Database::open_in_memory().unwrap();
        assert!(ids(&db, "algebra").is_empty());
        db.run_migrations().unwrap();
        assert!(ids(&db, "algebra").is_empty());
        assert!(ids(&db, r#"* '" ( ) -"#).is_empty());
        assert!(ids(&db, "").is_empty());
    }
}
