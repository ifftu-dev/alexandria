//! Keeps the index in step with the courses this device knows. It runs after
//! courses arrive or one is published, works through what waits, and ends.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use super::course::{CourseFingerprint, MAX_BYTES};
use super::index::{self, LessonBody, Source};
use super::Text;
use crate::content_store::content;
use crate::content_store::node::ContentNode;
use crate::content_store::resolver::ContentResolver;
use crate::council::cases::paragraphs;
use crate::db::executor::DatabaseWorkload;
use crate::jobs::ProfileJob;
use crate::packages::{OwnedExecutorDb, PackageDb};
use crate::profile::scope::ProfileState;
use crate::AppState;

/// A longer lesson is left out of a fingerprint.
const MAX_LESSON_BYTES: usize = 1024 * 1024;
const FETCH_TIMEOUT: Duration = Duration::from_secs(20);

/// The fingerprint of lessons given as written. `None` when they hold no
/// passage long enough to compare, or too many to publish.
pub async fn fingerprint_of(lessons: Vec<(String, String)>) -> Option<CourseFingerprint> {
    let course = tokio::task::spawn_blocking(move || {
        CourseFingerprint::new(
            lessons
                .into_iter()
                .map(|(id, body)| (id, Text::new(&paragraphs(&body)))),
        )
    })
    .await
    .ok()?;
    (!course.marks().is_empty() && course.encode().len() <= MAX_BYTES).then_some(course)
}

/// A stored lesson's text, if this device has it.
pub async fn stored_lesson(node: &ContentNode, hash: &str) -> Option<String> {
    let bytes = content::get_bytes_bounded(node, hash, MAX_LESSON_BYTES)
        .await
        .ok()?;
    String::from_utf8(bytes).ok()
}

/// Indexes the courses that wait, unless a run is already at it.
pub(crate) async fn start(state: &ProfileState<'_, AppState>) {
    static RUNNING: AtomicBool = AtomicBool::new(false);
    struct Run;
    impl Drop for Run {
        fn drop(&mut self) {
            RUNNING.store(false, Ordering::SeqCst);
        }
    }
    if RUNNING.swap(true, Ordering::SeqCst) {
        return;
    }
    let run = Run;
    let db = OwnedExecutorDb {
        executor: state.db_executor.clone(),
        lease: state.profile_lease(),
        workload: DatabaseWorkload::Background,
    };
    let node = state.content_node.clone();
    let resolver = state.resolver.lock().await.clone();
    state
        .profile_operations
        .spawn_job(ProfileJob::CourseFingerprints, async move {
            let _run = run;
            if let Err(error) = index_waiting(&db, &node, resolver.as_ref()).await {
                log::debug!("course fingerprints stopped: {error}");
                return;
            }
            if let Err(error) = super::arrival::compare_waiting(&db, &node, resolver.as_ref()).await
            {
                log::debug!("course comparison stopped: {error}");
            }
        })
        .await;
}

pub(super) async fn index_waiting(
    db: &impl PackageDb,
    node: &ContentNode,
    resolver: Option<&ContentResolver>,
) -> Result<(), String> {
    loop {
        let now = chrono::Utc::now().timestamp();
        let Some(pending) = db
            .run("overlap.next", move |db| {
                index::next_pending(db.conn(), now).map_err(|e| e.to_string())
            })
            .await?
        else {
            return Ok(());
        };
        let found = match own(node, &pending.lessons).await {
            Some(print) => Some((Source::Text, print)),
            None => published(resolver, pending.fingerprint_cid.as_deref())
                .await
                .map(|print| (Source::Published, print)),
        };
        db.run("overlap.store", move |db| {
            let found = found.as_ref().map(|(source, print)| (*source, print));
            index::store(db.conn(), &pending, found, now)
        })
        .await?;
    }
}

/// Worked out here, when every written lesson is on this device. That is
/// worth more than the author's word.
pub(super) async fn own(
    node: &ContentNode,
    lessons: &[(String, LessonBody)],
) -> Option<CourseFingerprint> {
    let mut texts = Vec::with_capacity(lessons.len());
    for (id, body) in lessons {
        let text = match body {
            LessonBody::Here(text) => text.clone(),
            LessonBody::Named(hash) => stored_lesson(node, hash).await?,
        };
        texts.push((id.clone(), text));
    }
    Some(fingerprint_of(texts).await.unwrap_or_default())
}

/// The one the signed course document names, not kept after this.
pub(super) async fn published(
    resolver: Option<&ContentResolver>,
    fingerprint_cid: Option<&str>,
) -> Option<CourseFingerprint> {
    CourseFingerprint::decode(&fetched(resolver?, fingerprint_cid?, MAX_BYTES).await?)
}

/// A lesson's text, from this device or another, not kept after this.
pub(super) async fn lesson_text(
    node: &ContentNode,
    resolver: Option<&ContentResolver>,
    body: &LessonBody,
) -> Option<String> {
    let hash = match body {
        LessonBody::Here(text) => return Some(text.clone()),
        LessonBody::Named(hash) => hash,
    };
    if let Some(text) = stored_lesson(node, hash).await {
        return Some(text);
    }
    String::from_utf8(fetched(resolver?, hash, MAX_LESSON_BYTES).await?).ok()
}

async fn fetched(resolver: &ContentResolver, hash: &str, most: usize) -> Option<Vec<u8>> {
    let fetch = resolver.resolve_preview_bounded(hash, most);
    let found = tokio::time::timeout(FETCH_TIMEOUT, fetch).await.ok()?;
    Some(found.ok()?.bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content_store::http::HttpClient;
    use crate::db::Database;
    use std::sync::{Arc, Mutex};

    #[tokio::test]
    async fn text_here_beats_the_published_fingerprint_and_absent_text_uses_it() {
        let folder = tempfile::tempdir().unwrap();
        let node = ContentNode::new(folder.path());
        node.start_on_loopback_for_test().await.unwrap();
        let words = |from: u32| -> String {
            (from..from + 300)
                .map(|n| format!("word{} ", n * n))
                .collect()
        };
        let (here, away) = (words(1), words(1_000));
        let stored = content::add_bytes_unencrypted(&node, format!("<p>{here}</p>").as_bytes())
            .await
            .unwrap();
        let claim = fingerprint_of(vec![("el-away".into(), away.clone())])
            .await
            .unwrap();
        let claimed = content::add_bytes_unencrypted(&node, &claim.encode())
            .await
            .unwrap();
        let absent = blake3::hash(b"not on this device").to_hex().to_string();

        let db = Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        db.conn().execute("DELETE FROM courses", []).unwrap();
        for (id, lesson) in [("here", &stored.hash), ("away", &absent)] {
            db.conn()
                .execute_batch(&format!(
                    "INSERT INTO courses (id, title, author_address, content_cid, status, fingerprint_cid)
                         VALUES ('{id}', '{id}', 'author', 'r', 'published', '{}');
                     INSERT INTO course_chapters (id, course_id, title, position)
                         VALUES ('ch-{id}', '{id}', 'One', 0);
                     INSERT INTO course_elements (id, chapter_id, title, element_type, content_cid, position)
                         VALUES ('el-{id}', 'ch-{id}', 'One', 'text', '{lesson}', 0);",
                    claimed.hash
                ))
                .unwrap();
        }
        let (node, db) = (Arc::new(node), Arc::new(Mutex::new(Some(db))));
        let resolver = ContentResolver::new(
            node.clone(),
            HttpClient::new(FETCH_TIMEOUT).unwrap(),
            db.clone(),
        );
        index_waiting(&*db, &node, Some(&resolver)).await.unwrap();

        let (here, away) = (
            fingerprint_of(vec![("x".into(), here)]).await.unwrap(),
            fingerprint_of(vec![("x".into(), away)]).await.unwrap(),
        );
        let guard = db.lock().unwrap();
        let db = guard.as_ref().unwrap();
        let source = |id: &str| -> String {
            db.conn()
                .query_row(
                    "SELECT source FROM course_prints WHERE course_id = ?1",
                    [id],
                    |r| r.get(0),
                )
                .unwrap()
        };
        assert_eq!((&*source("here"), &*source("away")), ("text", "published"));
        for (print, expected) in [(here, "here"), (away, "away")] {
            let found = index::candidates(db.conn(), "copy", &print, 5).unwrap();
            assert_eq!(found.len(), 1);
            assert_eq!(found[0].course_id, expected);
        }
    }
}
