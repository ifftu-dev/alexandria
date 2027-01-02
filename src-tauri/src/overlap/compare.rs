//! What a course shares with the others this device knows, each passage
//! confirmed in the text of both. It says what matches, never who copied.

use std::collections::{BTreeSet, HashMap};

use futures::stream::{self, StreamExt};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

use super::course::CourseFingerprint;
use super::index::{self, LessonBody};
use super::{covered, job, passages, Passage, Span, Text};
use crate::content_store::node::ContentNode;
use crate::content_store::resolver::ContentResolver;
use crate::council::cases::paragraphs;
use crate::domain::course_credit::{
    sources_from_json, LessonSource, Licence, SourceKind, SourceRef, SourceUse,
};
use crate::domain::people::PersonRef;
use crate::packages::PackageDb;

/// Courses looked at closely, and how many the index is asked for so that
/// the author's own, which are left out, do not crowd out the rest.
const MAX_COURSES: usize = 10;
const MAX_CANDIDATES: u32 = 40;
/// Lesson pairs of one course whose text is compared.
const MAX_PAIRS: usize = 30;
const PARALLEL_FETCHES: usize = 4;
/// Passages shown for one pair of lessons. The rest are counted.
const MAX_SHOWN: usize = 3;
/// Characters of a passage shown, and of the text on each side of it.
const MAX_PASSAGE: usize = 600;
const CONTEXT: usize = 90;

/// What the matches panel shows. Mirrors `CourseMatches` in the app's types.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CourseMatches {
    /// Other people's courses the comparison covered.
    pub compared: u32,
    /// When one of them was last read, in Unix seconds.
    pub updated_at: Option<i64>,
    /// Courses this device knows but could not compare yet.
    pub waiting: u32,
    /// Uncredited first, then the longest.
    pub matches: Vec<LessonMatch>,
}

/// Two lessons that share passages.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LessonMatch {
    pub lesson_id: String,
    pub lesson_title: String,
    pub course_id: String,
    pub course_title: String,
    /// The credit that would cover it.
    pub credit: LessonSource,
    /// Whether the lesson already has one.
    pub credited: bool,
    pub passages: Vec<SharedPassage>,
    /// All of them, with those not shown.
    pub total: u32,
    /// Letters shared.
    pub letters: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SharedPassage {
    pub ours: Excerpt,
    pub theirs: Excerpt,
}

/// A passage as written, with a little of the text around it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Excerpt {
    pub before: String,
    pub passage: String,
    pub after: String,
}

/// A lesson of the author's course.
pub(super) struct OurLesson {
    title: String,
    sources: Vec<LessonSource>,
}

impl OurLesson {
    pub(super) fn credits(&self, wanted: &LessonSource) -> bool {
        self.sources.iter().any(|source| covers(source, wanted))
    }
}

/// Another course, as far as a match names it.
pub(super) struct TheirCourse {
    pub(super) id: String,
    title: String,
    author: Option<String>,
    licence: Option<Licence>,
    /// Hash of its signed document. Courses that come with the app have none.
    document: Option<String>,
    fingerprint_cid: Option<String>,
    lessons: Vec<(String, LessonBody)>,
    titles: HashMap<String, String>,
}

/// A lesson's paragraphs beside what is compared of them.
struct Lesson {
    paragraphs: Vec<String>,
    text: Text,
}

impl Lesson {
    fn new(body: &str) -> Self {
        let paragraphs = paragraphs(body);
        let text = Text::new(&paragraphs);
        Self { paragraphs, text }
    }
}

pub async fn course_matches(
    db: &impl PackageDb,
    node: &ContentNode,
    resolver: Option<&ContentResolver>,
    course_id: String,
) -> Result<CourseMatches, String> {
    let id = course_id.clone();
    let (bodies, ours) = db
        .run("matches.course", move |db| {
            read_course(db.conn(), &id).map_err(|e| e.to_string())
        })
        .await?;
    let texts = texts_of(node, resolver, &bodies)
        .await
        .ok_or("matches_unavailable: a lesson of this course is not on this device")?;
    let print = job::fingerprint_of(texts.clone()).await.unwrap_or_default();

    let for_index = print.clone();
    let (mut found, others) = db
        .run("matches.candidates", move |db| {
            look_up(db.conn(), &course_id, &for_index).map_err(|e| e.to_string())
        })
        .await?;
    for their in others {
        let Some(shared) = shared_with(node, resolver, &texts, &print, &their).await? else {
            found.waiting += 1;
            continue;
        };
        found.waiting += u32::from(shared.partial);
        found.matches.extend(named(shared.pairs, &ours, &their));
    }
    found
        .matches
        .sort_by_key(|m| (m.credited, std::cmp::Reverse(m.letters)));
    Ok(found)
}

/// Two lessons and what they share.
pub(super) struct SharedPair {
    pub ours: String,
    pub theirs: String,
    /// Whether it is most of our lesson.
    most: bool,
    shown: Vec<SharedPassage>,
    pub total: u32,
    pub letters: u32,
}

pub(super) struct Shared {
    pub pairs: Vec<SharedPair>,
    /// Some of their lessons could not be read.
    pub partial: bool,
    /// Letters in all of their lessons.
    pub their_letters: u64,
}

/// What `texts` share with another course. `None` when nothing of it can be
/// read.
pub(super) async fn shared_with(
    node: &ContentNode,
    resolver: Option<&ContentResolver>,
    texts: &[(String, String)],
    print: &CourseFingerprint,
    their: &TheirCourse,
) -> Result<Option<Shared>, String> {
    let their_print = match job::own(node, &their.lessons).await {
        Some(print) => Some(print),
        None => job::published(resolver, their.fingerprint_cid.as_deref()).await,
    };
    let Some(their_print) = their_print else {
        return Ok(None);
    };
    let mut pairs = print.pairs(&their_print);
    pairs.truncate(MAX_PAIRS);

    let needed: Vec<(String, LessonBody)> = their
        .lessons
        .iter()
        .filter(|(id, _)| pairs.iter().any(|pair| pair.theirs == *id))
        .cloned()
        .collect();
    let wanted = needed.len();
    let mut fetches = Vec::with_capacity(wanted);
    for (id, body) in needed {
        fetches.push(named_text(node, resolver, id, body));
    }
    let read: Vec<Option<(String, String)>> = stream::iter(fetches)
        .buffer_unordered(PARALLEL_FETCHES)
        .collect()
        .await;
    let their_texts: HashMap<String, String> = read.into_iter().flatten().collect();
    let partial = their_texts.len() < wanted;
    let our_texts: HashMap<String, String> = texts
        .iter()
        .filter(|(id, _)| pairs.iter().any(|pair| pair.ours == *id))
        .cloned()
        .collect();
    let pairs = tokio::task::spawn_blocking(move || {
        let read = |texts: HashMap<String, String>| -> HashMap<String, Lesson> {
            let lessons = texts.into_iter();
            lessons.map(|(id, text)| (id, Lesson::new(&text))).collect()
        };
        let (our_texts, their_texts) = (read(our_texts), read(their_texts));
        let mut matched = Vec::new();
        for pair in pairs {
            let (Some(a), Some(b)) = (our_texts.get(&pair.ours), their_texts.get(&pair.theirs))
            else {
                continue;
            };
            let shared = passages(&a.text, &b.text);
            if !shared.is_empty() {
                matched.push(SharedPair {
                    ours: pair.ours,
                    theirs: pair.theirs,
                    most: covered(&a.text, &shared) > 0.5,
                    shown: excerpts(a, b, &shared),
                    total: shared.len() as u32,
                    letters: shared.iter().map(|passage| passage.letters).sum(),
                });
            }
        }
        matched
    })
    .await
    .map_err(|e| e.to_string())?;
    Ok(Some(Shared {
        pairs,
        partial,
        their_letters: their_print.letters(),
    }))
}

fn named(
    pairs: Vec<SharedPair>,
    ours: &HashMap<String, OurLesson>,
    their: &TheirCourse,
) -> Vec<LessonMatch> {
    let named = pairs.into_iter().filter_map(|pair| {
        let lesson = ours.get(&pair.ours)?;
        let credit = their.credit(&pair.theirs, pair.most);
        Some(LessonMatch {
            credited: lesson.credits(&credit),
            lesson_id: pair.ours,
            lesson_title: lesson.title.clone(),
            course_id: their.id.clone(),
            course_title: their.title.clone(),
            credit,
            passages: pair.shown,
            total: pair.total,
            letters: pair.letters,
        })
    });
    named.collect()
}

/// The passages two courses share, for a reader who wants to compare them.
pub async fn between(
    db: &impl PackageDb,
    node: &ContentNode,
    resolver: Option<&ContentResolver>,
    course_id: String,
    other_id: String,
) -> Result<Vec<LessonMatch>, String> {
    let (bodies, ours, their) = db
        .run("matches.between", move |db| {
            let read = || -> rusqlite::Result<_> {
                let (bodies, ours) = read_course(db.conn(), &course_id)?;
                Ok((bodies, ours, their_course(db.conn(), other_id)?))
            };
            read().map_err(|e| e.to_string())
        })
        .await?;
    let their = their.ok_or("matches_unavailable: the other course is not on this device")?;
    let texts = texts_of(node, resolver, &bodies)
        .await
        .ok_or("matches_unavailable: a lesson of this course is not on this device")?;
    let print = job::fingerprint_of(texts.clone()).await.unwrap_or_default();
    let shared = shared_with(node, resolver, &texts, &print, &their)
        .await?
        .ok_or("matches_unavailable: the other course could not be read")?;
    let mut matches = named(shared.pairs, &ours, &their);
    matches.sort_by_key(|m| std::cmp::Reverse(m.letters));
    Ok(matches)
}

pub(super) async fn texts_of(
    node: &ContentNode,
    resolver: Option<&ContentResolver>,
    bodies: &[(String, LessonBody)],
) -> Option<Vec<(String, String)>> {
    let mut texts = Vec::with_capacity(bodies.len());
    for (lesson, body) in bodies {
        texts.push((
            lesson.clone(),
            job::lesson_text(node, resolver, body).await?,
        ));
    }
    Some(texts)
}

async fn named_text(
    node: &ContentNode,
    resolver: Option<&ContentResolver>,
    id: String,
    body: LessonBody,
) -> Option<(String, String)> {
    Some((id, job::lesson_text(node, resolver, &body).await?))
}

pub(super) type Bodies = Vec<(String, LessonBody)>;

pub(super) fn read_course(
    conn: &Connection,
    course_id: &str,
) -> rusqlite::Result<(Bodies, HashMap<String, OurLesson>)> {
    let lessons = conn
        .prepare(
            "SELECT e.id, e.title, e.sources_json FROM course_elements e
             JOIN course_chapters ch ON ch.id = e.chapter_id WHERE ch.course_id = ?1",
        )?
        .query_map([course_id], |row| {
            let lesson = OurLesson {
                title: row.get(1)?,
                sources: sources_from_json(row.get(2)?),
            };
            Ok((row.get(0)?, lesson))
        })?
        .collect::<Result<_, _>>()?;
    Ok((index::written_lessons(conn, course_id)?, lessons))
}

/// The people behind a course, by address and identity.
fn people(conn: &Connection, course_id: &str) -> rusqlite::Result<BTreeSet<String>> {
    let (address, did, team): (String, Option<String>, Option<String>) = conn.query_row(
        "SELECT author_address, creator_did, co_instructors_json FROM courses WHERE id = ?1",
        [course_id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    let team: Vec<PersonRef> = team
        .and_then(|json| serde_json::from_str(&json).ok())
        .unwrap_or_default();
    let team = team.into_iter().filter_map(|person| person.did);
    Ok(std::iter::once(address).chain(did).chain(team).collect())
}

/// How far the comparison reaches, and the courses likely to match. Work of
/// the same author, or of their co-authors, is never a match.
pub(super) fn look_up(
    conn: &Connection,
    course_id: &str,
    print: &CourseFingerprint,
) -> rusqlite::Result<(CourseMatches, Vec<TheirCourse>)> {
    let ours = people(conn, course_id)?;
    let known: Vec<(String, bool, Option<i64>)> = conn
        .prepare(
            "SELECT c.id, p.source IS NOT NULL AND p.source != 'missing', p.checked_at
             FROM courses c LEFT JOIN course_prints p ON p.course_id = c.id
             WHERE c.status = 'published' AND c.id != ?1",
        )?
        .query_map([course_id], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })?
        .collect::<Result<_, _>>()?;
    let mut found = CourseMatches {
        compared: 0,
        updated_at: None,
        waiting: 0,
        matches: Vec::new(),
    };
    let mut others = BTreeSet::new();
    for (id, read, checked_at) in known {
        if !people(conn, &id)?.is_disjoint(&ours) {
            continue;
        }
        if read {
            found.compared += 1;
            found.updated_at = found.updated_at.max(checked_at);
        } else {
            found.waiting += 1;
        }
        others.insert(id);
    }
    let mut courses = Vec::new();
    for candidate in index::candidates(conn, course_id, print, MAX_CANDIDATES)? {
        if courses.len() == MAX_COURSES {
            break;
        }
        if others.contains(&candidate.course_id) {
            courses.extend(their_course(conn, candidate.course_id)?);
        }
    }
    Ok((found, courses))
}

pub(super) fn their_course(conn: &Connection, id: String) -> rusqlite::Result<Option<TheirCourse>> {
    let course = conn
        .query_row(
            "SELECT title, author_name, licence, content_cid, fingerprint_cid
             FROM courses WHERE id = ?1",
            params![id],
            |row| {
                Ok(TheirCourse {
                    id: id.clone(),
                    title: row.get(0)?,
                    author: row.get(1)?,
                    licence: row
                        .get::<_, Option<String>>(2)?
                        .and_then(|licence| Licence::parse(&licence)),
                    document: row.get(3)?,
                    fingerprint_cid: row.get(4)?,
                    lessons: Vec::new(),
                    titles: HashMap::new(),
                })
            },
        )
        .optional()?;
    let Some(mut course) = course else {
        return Ok(None);
    };
    course.lessons = index::written_lessons(conn, &id)?;
    course.titles = conn
        .prepare(
            "SELECT e.id, e.title FROM course_elements e
             JOIN course_chapters ch ON ch.id = e.chapter_id WHERE ch.course_id = ?1",
        )?
        .query_map([&id], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<Result<_, _>>()?;
    Ok(Some(course))
}

impl TheirCourse {
    /// The credit for one of its lessons: adapted when it is most of the
    /// author's lesson, otherwise quoted.
    pub(super) fn credit(&self, lesson_id: &str, most: bool) -> LessonSource {
        LessonSource {
            kind: SourceKind::Course,
            title: self
                .titles
                .get(lesson_id)
                .unwrap_or(&self.title)
                .to_string(),
            authors: self.author.clone(),
            year: None,
            url: None,
            licence: self.licence,
            used: if most {
                SourceUse::Adapted
            } else {
                SourceUse::Quoted
            },
            reference: self.document.clone().map(|document| SourceRef {
                course_id: self.id.clone(),
                course_title: self.title.clone(),
                document,
                lesson_id: lesson_id.to_string(),
            }),
        }
    }
}

/// Whether a credit the author gave names the course a match is with. One
/// without an exact reference counts by its title and authors.
fn covers(given: &LessonSource, wanted: &LessonSource) -> bool {
    match (&given.reference, &wanted.reference) {
        (Some(given), Some(wanted)) => given.course_id == wanted.course_id,
        _ => {
            given.kind == SourceKind::Course
                && given.title == wanted.title
                && given.authors == wanted.authors
        }
    }
}

fn excerpts(ours: &Lesson, theirs: &Lesson, shared: &[Passage]) -> Vec<SharedPassage> {
    let mut longest: Vec<&Passage> = shared.iter().collect();
    longest.sort_by_key(|passage| std::cmp::Reverse(passage.letters));
    longest.truncate(MAX_SHOWN);
    longest.sort_by_key(|passage| (passage.ours.from_paragraph, passage.ours.from));
    longest
        .into_iter()
        .map(|passage| SharedPassage {
            ours: excerpt(&ours.paragraphs, passage.ours),
            theirs: excerpt(&theirs.paragraphs, passage.theirs),
        })
        .collect()
}

fn excerpt(paragraphs: &[String], span: Span) -> Excerpt {
    let (first, last) = (span.from_paragraph as usize, span.to_paragraph as usize);
    let (from, to) = (span.from as usize, span.to as usize);
    let passage = if first == last {
        paragraphs[first][from..to].to_string()
    } else {
        let mut parts = vec![&paragraphs[first][from..]];
        parts.extend(paragraphs[first + 1..last].iter().map(String::as_str));
        parts.push(&paragraphs[last][..to]);
        parts.join(" ")
    };
    let cut = passage.chars().count() > MAX_PASSAGE;
    Excerpt {
        before: tail(&paragraphs[first][..from]),
        after: if cut {
            String::new()
        } else {
            head(&paragraphs[last][to..], CONTEXT)
        },
        passage: if cut {
            head(&passage, MAX_PASSAGE)
        } else {
            passage
        },
    }
}

/// The start of `text`, ended at a space where there is one.
fn head(text: &str, most: usize) -> String {
    let Some((end, _)) = text.char_indices().nth(most) else {
        return text.to_string();
    };
    let end = text[..end].rfind(' ').filter(|at| *at > 0).unwrap_or(end);
    format!("{}…", &text[..end])
}

/// The end of `text`, started at a space where there is one.
fn tail(text: &str) -> String {
    let Some((start, _)) = text.char_indices().rev().nth(CONTEXT) else {
        return text.to_string();
    };
    let start = text[start..].find(' ').map_or(start, |at| start + at);
    format!("…{}", &text[start..])
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::db::Database;
    use std::sync::Mutex;

    const SHARED: &str = "Breadth-first search visits every vertex one step away before any vertex two steps away. A queue keeps the order: the vertex that has waited longest is always the next to leave.";

    pub(in crate::overlap) struct World {
        pub db: Mutex<Option<Database>>,
        pub node: ContentNode,
        _folder: tempfile::TempDir,
    }

    impl World {
        pub async fn new() -> Self {
            let folder = tempfile::tempdir().unwrap();
            let node = ContentNode::new(folder.path());
            node.start_on_loopback_for_test().await.unwrap();
            let db = Database::open_in_memory().unwrap();
            db.run_migrations().unwrap();
            db.conn().execute("DELETE FROM courses", []).unwrap();
            Self {
                db: Mutex::new(Some(db)),
                node,
                _folder: folder,
            }
        }

        pub fn sql<P: rusqlite::Params>(&self, sql: &str, params: P) {
            let db = self.db.lock().unwrap();
            db.as_ref().unwrap().conn().execute(sql, params).unwrap();
        }

        pub fn course(&self, id: &str, author: &str, status: &str, lesson: &str) {
            self.sql(
                "INSERT INTO courses (id, title, author_address, author_name, content_cid, status, licence)
                 VALUES (?1, 'Course ' || ?1, ?2, 'Name of ' || ?2, ?4, ?3, 'cc-by')",
                params![id, author, status, "ab".repeat(32)],
            );
            self.sql(
                "INSERT INTO course_chapters (id, course_id, title, position) VALUES (?1, ?2, 'One', 0)",
                params![format!("ch-{id}"), id],
            );
            self.sql(
                "INSERT INTO course_elements (id, chapter_id, title, element_type, content_inline, position)
                 VALUES (?1, ?2, 'Lesson ' || ?3, 'text', ?4, 0)",
                params![format!("el-{id}"), format!("ch-{id}"), id, lesson],
            );
        }

        async fn check(&self, course: &str) -> CourseMatches {
            job::index_waiting(&self.db, &self.node, None)
                .await
                .unwrap();
            course_matches(&self.db, &self.node, None, course.into())
                .await
                .unwrap()
        }
    }

    pub(in crate::overlap) fn lesson(around: &str) -> String {
        format!("<p>{around} starts here.</p><p>In short: {SHARED} {around} ends here.</p>")
    }

    #[tokio::test]
    async fn a_shared_passage_is_shown_in_both_texts_until_it_is_credited() {
        let world = World::new().await;
        world.course("mine", "me", "draft", &lesson("My own introduction"));
        world.course("theirs", "leo", "published", &lesson("Another beginning"));
        world.course("apart", "ana", "published", "<p>Nothing in common.</p>");

        let found = world.check("mine").await;
        assert_eq!((found.compared, found.waiting), (2, 0));
        assert!(found.updated_at.is_some());
        let [one] = found.matches.as_slice() else {
            panic!("{found:?}");
        };
        assert_eq!(
            (&*one.lesson_title, &*one.course_title),
            ("Lesson mine", "Course theirs")
        );
        assert!(!one.credited);
        assert_eq!(one.total, 1);
        let passage = &one.passages[0];
        assert!(passage.ours.passage.contains("A queue keeps the order"));
        assert!(passage.ours.after.contains("My own introduction"));
        assert!(passage.theirs.after.contains("Another beginning"));
        assert_eq!(one.credit.title, "Lesson theirs");
        assert_eq!(one.credit.authors.as_deref(), Some("Name of leo"));

        world.sql(
            "UPDATE course_elements SET sources_json = ?1 WHERE id = 'el-mine'",
            [serde_json::to_string(&[&one.credit]).unwrap()],
        );
        assert!(world.check("mine").await.matches[0].credited);
    }

    #[tokio::test]
    async fn work_by_the_same_people_is_never_a_match() {
        let world = World::new().await;
        for (id, author, status) in [
            ("mine", "me", "draft"),
            ("earlier", "me", "published"),
            ("partner", "co", "published"),
            ("stranger", "leo", "published"),
        ] {
            world.course(id, author, status, &lesson(id));
        }
        world.sql(
            "UPDATE courses SET co_instructors_json = '[{\"did\":\"did:co\"}]' WHERE id = 'mine'",
            [],
        );
        world.sql(
            "UPDATE courses SET creator_did = 'did:co' WHERE id = 'partner'",
            [],
        );
        let found = world.check("mine").await;
        assert_eq!(found.compared, 1);
        let courses: Vec<&str> = found.matches.iter().map(|m| &*m.course_id).collect();
        assert_eq!(courses, ["stranger"]);
    }

    #[tokio::test]
    async fn a_course_this_device_cannot_read_is_counted_and_not_guessed_at() {
        let world = World::new().await;
        world.course("mine", "me", "draft", &lesson("Mine"));
        world.course("gone", "leo", "published", "");
        world.sql(
            "UPDATE course_elements SET content_inline = NULL, content_cid = ?1 WHERE id = 'el-gone'",
            ["cd".repeat(32)],
        );
        let found = world.check("mine").await;
        assert_eq!((found.compared, found.waiting), (0, 1));
        assert!(found.matches.is_empty());
    }

    #[test]
    fn excerpts_are_cut_between_words_in_any_script() {
        let long = "पानी बहता है ".repeat(80);
        assert!(head(&long, MAX_PASSAGE).ends_with('…'));
        assert!(tail(&long).starts_with("… "));
        let unspaced = "图".repeat(900);
        assert_eq!(
            head(&unspaced, MAX_PASSAGE).chars().count(),
            MAX_PASSAGE + 1
        );
        assert_eq!(tail(&unspaced).chars().count(), CONTEXT + 2);
        assert_eq!(head("short", CONTEXT), "short");
    }
}
