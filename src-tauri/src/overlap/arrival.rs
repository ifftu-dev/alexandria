//! Compares each published course this device learns of with the others. What
//! two courses share without credit is kept for the note on the course page
//! and for search, and the author of the one that was here first is told.
//! It never says who copied.

use std::collections::{BTreeSet, HashMap};

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

use super::compare::{self, SharedPair};
use super::job;
use crate::content_store::node::ContentNode;
use crate::content_store::resolver::ContentResolver;
use crate::notifications::{self, NewNotification, NotificationKind};
use crate::packages::PackageDb;

/// More than this part of a course makes a match a large one.
const LARGE: f64 = 0.5;
/// Seconds before a course is compared again with one that could not be read.
const RETRY: i64 = 6 * 60 * 60;

/// Courses that mostly match one this device saw earlier, which search puts
/// last. The earlier one keeps its place, or copying a course would be a way
/// to bury it.
pub const LATER_MATCHES: &str = "SELECT o.course_id FROM course_overlaps o
     JOIN courses a ON a.id = o.course_id JOIN courses b ON b.id = o.other_id
     WHERE o.share > 0.5 AND a.status = 'published' AND b.status = 'published'
       AND a.created_at > b.created_at";

pub fn later_matches(conn: &Connection) -> rusqlite::Result<BTreeSet<String>> {
    conn.prepare(LATER_MATCHES)?
        .query_map([], |row| row.get(0))?
        .collect()
}

/// A large match without credit. Mirrors `CourseOverlap` in the app's types.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CourseOverlap {
    pub other_id: String,
    pub other_title: String,
    pub other_author: Option<String>,
    /// When this device first saw each, in Unix seconds.
    pub first_seen: i64,
    pub other_first_seen: i64,
}

/// The largest match of a course, if it is a large one.
pub fn large_match(conn: &Connection, course_id: &str) -> rusqlite::Result<Option<CourseOverlap>> {
    conn.query_row(
        "SELECT b.id, b.title, b.author_name, unixepoch(a.created_at), unixepoch(b.created_at)
         FROM course_overlaps o
         JOIN courses a ON a.id = o.course_id JOIN courses b ON b.id = o.other_id
         WHERE o.course_id = ?1 AND o.share > ?2
           AND a.status = 'published' AND b.status = 'published'
         ORDER BY o.share DESC, b.id LIMIT 1",
        params![course_id, LARGE],
        |row| {
            Ok(CourseOverlap {
                other_id: row.get(0)?,
                other_title: row.get(1)?,
                other_author: row.get(2)?,
                first_seen: row.get(3)?,
                other_first_seen: row.get(4)?,
            })
        },
    )
    .optional()
}

/// What one course shares with another, without credit on either side.
struct Found {
    other_id: String,
    passages: u32,
    share: f64,
    other_share: f64,
}

pub(super) async fn compare_waiting(
    db: &impl PackageDb,
    node: &ContentNode,
    resolver: Option<&ContentResolver>,
) -> Result<(), String> {
    loop {
        let now = chrono::Utc::now().timestamp();
        let next = db
            .run("overlap.compare-next", move |db| {
                next(db.conn(), now).map_err(|e| e.to_string())
            })
            .await?;
        let Some((course_id, release)) = next else {
            return Ok(());
        };
        let found = compare(db, node, resolver, &course_id).await?;
        db.run("overlap.compare-store", move |db| {
            crate::db::with_transaction(db.conn(), || {
                store(db.conn(), &course_id, &release, found, now)
            })
        })
        .await?;
    }
}

fn next(conn: &Connection, now: i64) -> rusqlite::Result<Option<(String, String)>> {
    conn.query_row(
        "SELECT p.course_id, p.release FROM course_prints p
         JOIN courses c ON c.id = p.course_id
         WHERE c.status = 'published' AND p.source != 'missing'
           AND (p.compared IS NOT p.release OR (p.compare_after > 0 AND p.compare_after <= ?1))
         ORDER BY p.compared IS NOT NULL, p.id LIMIT 1",
        [now],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )
    .optional()
}

/// The matches of one course, and whether every likely one could be read.
async fn compare(
    db: &impl PackageDb,
    node: &ContentNode,
    resolver: Option<&ContentResolver>,
    course_id: &str,
) -> Result<(Vec<Found>, bool), String> {
    let id = course_id.to_string();
    let (bodies, ours, us) = db
        .run("overlap.compare-course", move |db| {
            let read = || -> rusqlite::Result<_> {
                let (bodies, ours) = compare::read_course(db.conn(), &id)?;
                Ok((bodies, ours, compare::their_course(db.conn(), id.clone())?))
            };
            read().map_err(|e| e.to_string())
        })
        .await?;
    let Some(us) = us else {
        return Ok((Vec::new(), true));
    };
    let Some(texts) = compare::texts_of(node, resolver, &bodies).await else {
        return Ok((Vec::new(), false));
    };
    let Some(print) = job::fingerprint_of(texts.clone()).await else {
        return Ok((Vec::new(), true));
    };
    let (id, for_index) = (course_id.to_string(), print.clone());
    let others = db
        .run("overlap.compare-candidates", move |db| {
            let look_up = || -> rusqlite::Result<_> {
                let (_, others) = compare::look_up(db.conn(), &id, &for_index)?;
                let mut with_credits = Vec::with_capacity(others.len());
                for other in others {
                    let (_, lessons) = compare::read_course(db.conn(), &other.id)?;
                    with_credits.push((other, lessons));
                }
                Ok(with_credits)
            };
            look_up().map_err(|e| e.to_string())
        })
        .await?;
    let (mut found, mut complete) = (Vec::new(), true);
    for (their, their_lessons) in others {
        let shared = compare::shared_with(node, resolver, &texts, &print, &their).await?;
        let Some(shared) = shared else {
            complete = false;
            continue;
        };
        complete &= !shared.partial;
        // A credit on either side explains the match.
        let open: Vec<&SharedPair> = shared
            .pairs
            .iter()
            .filter(|pair| {
                let given = |lesson: Option<&compare::OurLesson>, credit| {
                    lesson.is_some_and(|lesson| lesson.credits(&credit))
                };
                !given(ours.get(&pair.ours), their.credit(&pair.theirs, false))
                    && !given(
                        their_lessons.get(&pair.theirs),
                        us.credit(&pair.ours, false),
                    )
            })
            .collect();
        if open.is_empty() {
            continue;
        }
        found.push(Found {
            other_id: their.id.clone(),
            passages: open.iter().map(|pair| pair.total).sum(),
            share: share(open.iter().map(|p| (&*p.ours, p.letters)), print.letters()),
            other_share: share(
                open.iter().map(|p| (&*p.theirs, p.letters)),
                shared.their_letters,
            ),
        });
    }
    Ok((found, complete))
}

/// The part of a course its matches cover. A lesson that matches several
/// counts once, by the longest.
fn share<'a>(pairs: impl Iterator<Item = (&'a str, u32)>, letters: u64) -> f64 {
    let mut lessons: HashMap<&str, u32> = HashMap::new();
    for (lesson, shared) in pairs {
        let most = lessons.entry(lesson).or_default();
        *most = shared.max(*most);
    }
    let shared: u64 = lessons.into_values().map(u64::from).sum();
    (shared as f64 / letters.max(1) as f64).min(1.0)
}

fn store(
    conn: &Connection,
    course_id: &str,
    release: &str,
    (found, complete): (Vec<Found>, bool),
    now: i64,
) -> Result<(), String> {
    let write = || -> rusqlite::Result<bool> {
        let current = conn.execute(
            "UPDATE course_prints SET compared = ?2, compare_after = ?3
             WHERE course_id = ?1 AND release = ?2",
            params![course_id, release, if complete { 0 } else { now + RETRY }],
        )?;
        if current == 0 {
            return Ok(false);
        }
        // What could not be read this time keeps what was known of it.
        if complete {
            conn.execute(
                "DELETE FROM course_overlaps WHERE course_id = ?1 OR other_id = ?1",
                [course_id],
            )?;
        }
        let mut insert = conn.prepare(
            "INSERT OR REPLACE INTO course_overlaps (course_id, other_id, passages, share)
             SELECT ?1, ?2, ?3, ?4 WHERE EXISTS (SELECT 1 FROM courses WHERE id = ?1)
                AND EXISTS (SELECT 1 FROM courses WHERE id = ?2)",
        )?;
        for one in &found {
            insert.execute(params![course_id, one.other_id, one.passages, one.share])?;
            insert.execute(params![
                one.other_id,
                course_id,
                one.passages,
                one.other_share
            ])?;
        }
        Ok(true)
    };
    if !write().map_err(|e| e.to_string())? {
        return Ok(());
    }
    for one in &found {
        tell(conn, course_id, &one.other_id)?;
        tell(conn, &one.other_id, course_id)?;
    }
    Ok(())
}

/// Tells this person, once, that a course which came later matches theirs.
fn tell(conn: &Connection, own: &str, other: &str) -> Result<(), String> {
    let theirs_came_later: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM courses a JOIN local_identity i ON i.id = 1
             JOIN courses b ON b.id = ?2
             WHERE a.id = ?1 AND a.author_address = i.stake_address
               AND b.created_at >= a.created_at)",
            [own, other],
            |row| row.get(0),
        )
        .map_err(|e| e.to_string())?;
    if !theirs_came_later {
        return Ok(());
    }
    notifications::queue(
        conn,
        &NewNotification::new(NotificationKind::CourseMatch, "", "")
            .route(format!("/courses/{other}?compare={own}"))
            .dedupe(format!("course_match:{own}:{other}")),
    )
    .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::super::compare::tests::{lesson, World};
    use super::*;

    impl World {
        /// Two courses by other people and one by this person, each first
        /// seen a day after the one before.
        async fn with(courses: &[(&str, &str, &str)]) -> Self {
            let world = Self::new().await;
            world.sql(
                "INSERT OR REPLACE INTO local_identity (id, stake_address, payment_address)
                 VALUES (1, 'me', 'pay')",
                [],
            );
            for (day, (id, author, text)) in courses.iter().enumerate() {
                world.arrives(id, author, text, day);
            }
            world.compare().await;
            world
        }

        fn arrives(&self, id: &str, author: &str, text: &str, day: usize) {
            self.course(id, author, "published", text);
            self.sql(
                "UPDATE courses SET created_at = datetime('2026-01-01', ?2 || ' days') WHERE id = ?1",
                params![id, day as i64],
            );
        }

        async fn compare(&self) {
            job::index_waiting(&self.db, &self.node, None)
                .await
                .unwrap();
            compare_waiting(&self.db, &self.node, None).await.unwrap();
        }

        fn ask<T>(&self, read: impl FnOnce(&Connection) -> T) -> T {
            read(self.db.lock().unwrap().as_ref().unwrap().conn())
        }

        fn large(&self, id: &str) -> Option<String> {
            self.ask(|conn| large_match(conn, id).unwrap())
                .map(|found| found.other_id)
        }

        fn last_in_search(&self) -> Vec<String> {
            self.ask(|conn| later_matches(conn).unwrap().into_iter().collect())
        }

        fn told(&self) -> Vec<String> {
            self.ask(|conn| {
                conn.prepare("SELECT route FROM notifications WHERE kind = 'course_match'")
                    .unwrap()
                    .query_map([], |row| row.get(0))
                    .unwrap()
                    .collect::<Result<_, _>>()
                    .unwrap()
            })
        }
    }

    fn apart() -> String {
        let words: String = (0..400).map(|n| format!("word{} ", n * n)).collect();
        format!("<p>{words}</p>")
    }

    #[tokio::test]
    async fn a_later_course_with_the_same_text_is_noted_ranked_last_and_its_match_told_once() {
        let world = World::with(&[
            ("mine", "me", &lesson("A")),
            ("later", "leo", &lesson("B")),
            ("other", "ana", &apart()),
        ])
        .await;
        assert_eq!(world.large("later").as_deref(), Some("mine"));
        assert_eq!(world.large("mine").as_deref(), Some("later"));
        assert_eq!(world.large("other"), None);
        // The earlier course keeps its place, so copying it cannot bury it.
        assert_eq!(world.last_in_search(), ["later"]);
        assert_eq!(world.told(), ["/courses/later?compare=mine"]);

        // A new release is compared again, and nobody is told twice.
        world.sql(
            "UPDATE courses SET content_cid = 'new' WHERE id = 'later'",
            [],
        );
        world.compare().await;
        assert_eq!(world.told().len(), 1);
        assert_eq!(world.last_in_search(), ["later"]);
    }

    #[tokio::test]
    async fn a_credit_on_either_side_explains_a_match() {
        let world = World::with(&[("first", "ana", &lesson("A"))]).await;
        world.arrives("second", "leo", &lesson("B"), 1);
        let credit = world.ask(|conn| {
            let first = compare::their_course(conn, "first".into())
                .unwrap()
                .unwrap();
            serde_json::to_string(&[first.credit("el-first", true)]).unwrap()
        });
        world.sql(
            "UPDATE course_elements SET sources_json = ?1 WHERE id = 'el-second'",
            [credit],
        );
        world.compare().await;
        assert_eq!((world.large("first"), world.large("second")), (None, None));
        assert!(world.last_in_search().is_empty());
    }

    #[tokio::test]
    async fn a_short_passage_is_told_to_its_author_but_not_held_against_the_course() {
        let long = format!("{}{}", apart(), lesson("B"));
        let world = World::with(&[("mine", "me", &lesson("A")), ("later", "leo", &long)]).await;
        assert_eq!(world.large("later"), None);
        assert!(world.last_in_search().is_empty());
        assert_eq!(world.told().len(), 1);
    }

    #[tokio::test]
    async fn an_author_who_came_later_is_not_told_that_the_earlier_course_matches() {
        let world =
            World::with(&[("first", "leo", &lesson("A")), ("mine", "me", &lesson("B"))]).await;
        assert_eq!(world.large("mine").as_deref(), Some("first"));
        assert!(world.told().is_empty());
    }

    #[tokio::test]
    async fn a_match_goes_away_when_a_new_release_drops_the_text() {
        let world = World::with(&[
            ("first", "ana", &lesson("A")),
            ("second", "leo", &lesson("B")),
        ])
        .await;
        assert!(world.large("second").is_some());
        world.sql(
            "UPDATE course_elements SET content_inline = ?1 WHERE id = 'el-second'",
            [apart()],
        );
        world.sql(
            "UPDATE courses SET content_cid = 'new' WHERE id = 'second'",
            [],
        );
        world.compare().await;
        assert_eq!((world.large("first"), world.large("second")), (None, None));
    }

    #[test]
    fn a_lesson_that_matches_several_counts_once() {
        let pairs = [("a", 60), ("a", 50), ("b", 20)];
        assert_eq!(share(pairs.into_iter(), 100), 0.8);
        assert_eq!(share([].into_iter(), 0), 0.0);
    }
}
