use crate::council::effects::stopped_courses;
use crate::db::executor::DatabaseWorkload;
use crate::keyword_search::{search, KeywordHit};
use crate::overlap::arrival::later_matches;
use crate::profile::scope::ProfileState as State;
use crate::AppState;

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
                hits.retain(|hit| !is_one_of(&stopped, hit));
                let later = later_matches(db.conn()).map_err(|err| err.to_string())?;
                hits.sort_by_key(|hit| is_one_of(&later, hit));
                Ok(hits)
            },
        )
        .await
}

/// Whether this hit is one of `courses`.
pub(super) fn is_one_of(courses: &std::collections::BTreeSet<String>, hit: &KeywordHit) -> bool {
    matches!(hit.kind.as_str(), "course" | "catalog") && courses.contains(&hit.id)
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
    fn absent_index_empty_index_and_punctuation_return_empty_results() {
        let db = Database::open_in_memory().unwrap();
        assert!(ids(&db, "algebra").is_empty());
        db.run_migrations().unwrap();
        assert!(ids(&db, "algebra").is_empty());
        assert!(ids(&db, r#"* '" ( ) -"#).is_empty());
        assert!(ids(&db, "").is_empty());
    }
}
