//! Commands for test councils. See `crate::council`.

use std::collections::BTreeSet;

use alexandria_verify::vc::sign::HybridSigningKey;
use rusqlite::{Connection, OptionalExtension};
use x_wing::DecapsulationKey;

use crate::council::cases::{self, NewReport};
use crate::council::{self, Action, CouncilError};
use crate::db::{executor::DatabaseWorkload, with_typed_transaction};
use crate::domain::council::*;
use crate::domain::council_case::*;
use crate::domain::course_document::SignedCourseDocument;
use crate::profile::scope::ProfileState as State;
use crate::AppState;

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

/// This person's keys: one signs, the other opens what was sealed to them.
struct Keys {
    sign: HybridSigningKey,
    open: DecapsulationKey,
}

async fn keys(state: &AppState) -> Result<Keys, String> {
    let guard = state.keystore.lock().await;
    let mnemonic = guard
        .as_ref()
        .ok_or("profile is locked")?
        .retrieve_mnemonic()
        .map_err(|e| e.to_string())?;
    crate::crypto::wallet::wallet_from_mnemonic(&mnemonic)
        .map(|w| Keys {
            sign: w.hybrid_signing_key(),
            open: (*w.sealing_xwing_key).clone(),
        })
        .map_err(|e| e.to_string())
}

/// Run `operation` between two swaps with this device's other profiles: the
/// first so it sees their records, the second so they see what it signed.
async fn run<T: Send + 'static>(
    state: &State<'_, AppState>,
    label: &'static str,
    operation: impl FnOnce(&Connection, i64) -> Result<T, CouncilError> + Send + 'static,
) -> Result<T, String> {
    council::network().map_err(|e| e.to_string())?;
    let app_data_dir = state.app_data_dir.clone();
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            label,
            move |db| {
                let conn = db.conn();
                with_typed_transaction(conn, || {
                    let now = now();
                    council::mailbox::exchange(conn, &app_data_dir, now)?;
                    let result = operation(conn, now)?;
                    council::effects::rebuild(conn)?;
                    council::mailbox::exchange(conn, &app_data_dir, now)?;
                    Ok::<_, CouncilError>(result)
                })
                .map_err(|e| e.to_string())
            },
        )
        .await
}

/// `run` for work that signs. Deriving the key is slow, so reads avoid it.
/// What this device owes its councils is signed before and after: the last
/// vote may settle a proposal, and the last review opens the other two.
async fn run_signed<T: Send + 'static>(
    state: &State<'_, AppState>,
    label: &'static str,
    operation: impl FnOnce(&Connection, &HybridSigningKey, i64) -> Result<T, CouncilError>
        + Send
        + 'static,
) -> Result<T, String> {
    let Keys { sign, open } = keys(state).await?;
    run(state, label, move |conn, now| {
        council::settle(conn, &sign, Some(&open), now)?;
        let result = operation(conn, &sign, now)?;
        council::settle(conn, &sign, Some(&open), now)?;
        Ok(result)
    })
    .await
}

/// Every council this profile knows, brought up to date first.
#[tauri::command]
pub async fn council_list(state: State<'_, AppState>) -> Result<CouncilsView, String> {
    if council::network().is_err() {
        return Ok(CouncilsView {
            active: false,
            can_set_up: false,
            councils: Vec::new(),
            now: now(),
        });
    }
    let read = |conn: &Connection, now| {
        let view = council::view::councils(conn, now, super::dev_seeds::enabled())?;
        Ok((view, cases::needs_keys(conn, now)?))
    };
    let (view, sealed) = run(&state, "council.list", read).await?;
    let awaits_you = sealed
        || view.councils.iter().any(|council| {
            council.people.first().is_some_and(|seat_1| seat_1.is_you)
                && council
                    .proposals
                    .iter()
                    .any(|p| p.status == ProposalStatus::Counting)
        });
    if !awaits_you {
        return Ok(view);
    }
    run_signed(&state, "council.close", |_, _, _| Ok(())).await?;
    run(&state, "council.list", read)
        .await
        .map(|(view, _)| view)
}

/// Create the seven test people as profiles on this device, and the three
/// councils five of them sit on.
#[tauri::command]
pub async fn council_set_up(
    state: State<'_, AppState>,
    password: String,
    short: bool,
) -> Result<(), String> {
    super::dev_seeds::require_enabled()?;
    super::profile::validate_password(&password)?;
    let view = council_list(state.clone()).await?;
    if !view.can_set_up {
        return Err(CouncilError::Inactive.to_string());
    }
    let manager = state.profile_manager.clone();
    tokio::task::spawn_blocking(move || {
        council::setup::create(&manager, &password, short, now()).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn council_follow(
    state: State<'_, AppState>,
    council_id: String,
    following: bool,
) -> Result<(), String> {
    run(&state, "council.follow", move |conn, _| {
        council::set_following(conn, &council_id, following)
    })
    .await
}

/// Remove a council from this profile and from this device's shared folder.
#[tauri::command]
pub async fn council_forget(state: State<'_, AppState>, council_id: String) -> Result<(), String> {
    let app_data_dir = state.app_data_dir.clone();
    run(&state, "council.forget", move |conn, _| {
        council::forget(conn, &council_id)?;
        council::mailbox::clear(&app_data_dir, &council_id)
    })
    .await
}

async fn act(
    state: State<'_, AppState>,
    label: &'static str,
    council_id: String,
    action: Action,
) -> Result<String, String> {
    run_signed(&state, label, move |conn, key, now| {
        council::act(conn, key, &council_id, action, now)
    })
    .await
}

#[tauri::command]
pub async fn council_propose(
    state: State<'_, AppState>,
    council_id: String,
    draft: ProposalDraft,
    summary: String,
) -> Result<String, String> {
    let action = Action::Propose { draft, summary };
    act(state, "council.propose", council_id, action).await
}

#[tauri::command]
pub async fn council_vote(
    state: State<'_, AppState>,
    council_id: String,
    proposal_id: String,
    ballot: Ballot,
) -> Result<String, String> {
    let action = Action::Vote {
        proposal_id,
        ballot,
    };
    act(state, "council.vote", council_id, action).await
}

#[tauri::command]
pub async fn council_comment(
    state: State<'_, AppState>,
    council_id: String,
    proposal_id: String,
    parent_id: Option<String>,
    body: String,
) -> Result<String, String> {
    let action = Action::Comment {
        proposal_id,
        parent_id,
        body,
    };
    act(state, "council.comment", council_id, action).await
}

#[tauri::command]
pub async fn council_open_voting(
    state: State<'_, AppState>,
    council_id: String,
    proposal_id: String,
) -> Result<String, String> {
    act(
        state,
        "council.open_voting",
        council_id,
        Action::Open { proposal_id },
    )
    .await
}

/// The assessments whose pass mark this council can change.
#[tauri::command]
pub async fn council_assessments(
    state: State<'_, AppState>,
    council_id: String,
) -> Result<Vec<CouncilAssessment>, String> {
    run(&state, "council.assessments", move |conn, now| {
        let council = council::Council::load(conn, &council_id)?;
        council::effects::assessments(conn, &council.charter.subject_field_id, now)
    })
    .await
}

/// Public course content by its hash: from this device, or a peer.
async fn content(state: &AppState, cid: &str) -> Result<Vec<u8>, String> {
    let limit = crate::content_store::course::COURSE_DOCUMENT_JSON_LIMITS.max_bytes;
    let resolver = state
        .resolver
        .lock()
        .await
        .as_ref()
        .cloned()
        .ok_or("content resolver not initialized")?;
    resolver
        .resolve_with_stated_size(cid, Some(limit as u64))
        .await
        .map(|resolved| resolved.bytes.to_vec())
        .map_err(|e| e.to_string())
}

async fn document(state: &AppState, cid: &str) -> Result<SignedCourseDocument, String> {
    let bytes = content(state, cid).await?;
    let document =
        crate::content_store::course::decode_course_document(&bytes).map_err(|e| e.to_string())?;
    crate::content_store::course::verify_course_document(&document).map_err(|e| e.to_string())?;
    Ok(document)
}

/// A course document and the lessons of it that `wanted` picks, as bytes a
/// report can cite.
async fn cited(
    state: &AppState,
    cid: &str,
    wanted: &BTreeSet<String>,
) -> Result<Vec<Vec<u8>>, String> {
    let document = document(state, cid).await?;
    let mut evidence = vec![content(state, cid).await?];
    for lesson in cases::text_lessons(&document).filter(|e| wanted.contains(&e.id)) {
        if let Some(cid) = &lesson.content_hash {
            evidence.push(content(state, cid).await?);
        }
    }
    Ok(evidence)
}

async fn citable(state: &AppState, cid: &str) -> Result<CitableCourse, String> {
    let document = document(state, cid).await?;
    let mut lessons = Vec::new();
    for element in cases::text_lessons(&document) {
        let Some(cid) = &element.content_hash else {
            continue;
        };
        // One lesson that cannot be fetched should not hide the others.
        match content(state, cid).await {
            Ok(bytes) => lessons.push(cases::lesson(element, &bytes)),
            Err(e) => log::warn!("lesson left out of a copying report: {e}"),
        }
    }
    lessons.retain(|lesson| !lesson.paragraphs.is_empty());
    Ok(CitableCourse {
        id: document.course_id,
        title: document.title,
        published_at: document.updated_at,
        lessons,
    })
}

/// What this profile stores about a course a report can name.
struct Listed {
    cid: String,
    author: Option<String>,
    skills: Vec<String>,
}

fn listed(conn: &Connection, course_id: &str) -> Result<Option<Listed>, CouncilError> {
    Ok(conn
        .query_row(
            "SELECT content_cid, author_name, skill_ids, creator_did FROM courses
              WHERE id = ?1 AND status = 'published' AND content_cid IS NOT NULL",
            [course_id],
            |r| {
                Ok(Listed {
                    cid: r.get(0)?,
                    author: r.get(1)?,
                    skills: r
                        .get::<_, Option<String>>(2)?
                        .and_then(|json| serde_json::from_str(&json).ok())
                        .unwrap_or_default(),
                })
            },
        )
        .optional()?)
}

/// This profile's own published courses, by document.
fn own_published(conn: &Connection) -> Result<Vec<String>, CouncilError> {
    let mut stmt = conn.prepare(
        "SELECT c.content_cid FROM courses c JOIN local_identity i ON i.id = 1
          WHERE c.author_address = i.stake_address AND c.status = 'published'
            AND c.content_cid IS NOT NULL ORDER BY c.title, c.id",
    )?;
    let cids = stmt
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(cids)
}

fn is_own(conn: &Connection, course_id: &str) -> Result<bool, CouncilError> {
    Ok(conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM courses c JOIN local_identity i ON i.id = 1
                        WHERE c.id = ?1 AND c.author_address = i.stake_address)",
        [course_id],
        |r| r.get(0),
    )?)
}

/// The council for a course: the one deciding for the subject field most of
/// its skills are in. A followed council comes before the others.
fn council_for(conn: &Connection, skills: &[String]) -> Result<Option<String>, CouncilError> {
    Ok(conn
        .query_row(
            "SELECT k.id FROM councils k
               JOIN subjects s ON s.subject_field_id = json_extract(k.charter_json, '$.subject_field_id')
               JOIN skills sk ON sk.subject_id = s.id
              WHERE k.state != 'forgotten' AND sk.id IN (SELECT value FROM json_each(?1))
              GROUP BY k.id ORDER BY COUNT(*) DESC, k.state = 'following' DESC, k.id LIMIT 1",
            [serde_json::to_string(skills)?],
            |r| r.get(0),
        )
        .optional()?)
}

fn copying(conn: &Connection, course_id: &str, now: i64) -> Result<CourseCopying, CouncilError> {
    let you = council::local_did(conn);
    let stopped = council::effects::stopped_courses(conn)?.contains(course_id);
    let mut found = CourseCopying::default();
    for council_id in council::council_ids(conn)? {
        let council = council::Council::load(conn, &council_id)?;
        for case in cases::all(conn, &council.charter, &council_id)? {
            if case.course.course_id != course_id {
                continue;
            }
            let involved = you == case.reporter || you == case.report.author;
            if involved && found.report.is_none() && cases::is_open(&case, now) {
                found.report = Some(CaseRef {
                    council_id: council_id.clone(),
                    report_id: case.id.clone(),
                });
            }
            let upheld = case.standing() == Some(Finding::Copied);
            let current = listed(conn, course_id)?
                .is_some_and(|c| !case.cleared() || c.cid == case.report.course_cid);
            if let (true, true, Some(ruling)) = (council.following, upheld && current, &case.ruling)
            {
                found.ruling = Some(CourseRuling {
                    council_id: council_id.clone(),
                    report_id: case.id.clone(),
                    council: council.charter.name.clone(),
                    at: ruling.at,
                    source_id: case.source.course_id.clone(),
                    source_title: case.source.title.clone(),
                    source_author: case
                        .names
                        .get(&case.reporter)
                        .and_then(|name| name.display_name.clone()),
                    blocks_you: stopped,
                });
            }
        }
    }
    let covered = match listed(conn, course_id)? {
        Some(course) => council_for(conn, &course.skills)?.is_some(),
        None => false,
    };
    found.can_report = covered
        && found.report.is_none()
        && !is_own(conn, course_id)?
        && !own_published(conn)?.is_empty();
    Ok(found)
}

/// What a course page shows about copying: whether the reader can report it,
/// and any ruling of a council they follow.
#[tauri::command]
pub async fn council_course(
    state: State<'_, AppState>,
    course_id: String,
) -> Result<CourseCopying, String> {
    if council::network().is_err() {
        return Ok(CourseCopying::default());
    }
    state
        .db_executor
        .execute(
            DatabaseWorkload::Learner,
            state.profile_lease(),
            "council.course",
            move |db| copying(db.conn(), &course_id, now()).map_err(|e| e.to_string()),
        )
        .await
}

/// What the report form needs: both courses' lessons, paragraph by paragraph.
#[tauri::command]
pub async fn council_report_options(
    state: State<'_, AppState>,
    course_id: String,
) -> Result<ReportOptions, String> {
    let (course, own, council_id, reply_secs, paused_until) =
        run(&state, "council.report_options", move |conn, now| {
            let course = listed(conn, &course_id)?.ok_or(CouncilError::NotFound)?;
            if is_own(conn, &course_id)? {
                return Err(CouncilError::Invalid);
            }
            let council_id = council_for(conn, &course.skills)?.ok_or(CouncilError::NotFound)?;
            let charter = council::Council::load(conn, &council_id)?.charter;
            let reports = cases::all(conn, &charter, &council_id)?;
            let paused = cases::paused_until(&reports, &council::local_did(conn), now);
            Ok((
                course,
                own_published(conn)?,
                council_id,
                cases::reply_secs(&charter),
                paused,
            ))
        })
        .await?;
    let theirs = citable(&state, &course.cid).await?;
    let mut mine = Vec::new();
    for cid in own {
        let course = citable(&state, &cid).await?;
        if !course.lessons.is_empty() {
            mine.push(course);
        }
    }
    Ok(ReportOptions {
        council_id,
        reply_secs,
        author_name: course.author,
        course: theirs,
        own: mine,
        paused_until,
    })
}

/// Send a copying report to the course's author, in private. Returns its id.
#[tauri::command]
pub async fn council_report(
    state: State<'_, AppState>,
    council_id: String,
    course_id: String,
    source_id: String,
    matches: Vec<Match>,
    statement: String,
) -> Result<String, String> {
    if matches.is_empty() || matches.len() > cases::MAX_MATCHES {
        return Err(CouncilError::Invalid.to_string());
    }
    let (course, source) = run(&state, "council.report_courses", move |conn, _| {
        if is_own(conn, &course_id)? || !is_own(conn, &source_id)? {
            return Err(CouncilError::Invalid);
        }
        let cid = |id: &str| listed(conn, id)?.ok_or(CouncilError::NotFound);
        Ok((cid(&course_id)?.cid, cid(&source_id)?.cid))
    })
    .await?;
    let lessons = matches.iter().map(|m| m.lesson_id.clone()).collect();
    let mut evidence = cited(&state, &course, &lessons).await?;
    let lessons = matches.iter().map(|m| m.source_lesson_id.clone()).collect();
    evidence.extend(cited(&state, &source, &lessons).await?);
    evidence.sort();
    evidence.dedup();
    let report = NewReport {
        course_cid: course,
        source_cid: source,
        matches,
        statement,
        evidence,
    };
    run_signed(&state, "council.report", move |conn, key, now| {
        cases::report(conn, key, &council_id, report, now)
    })
    .await
}

/// Do one thing in a copying report.
#[tauri::command]
pub async fn council_report_act(
    state: State<'_, AppState>,
    council_id: String,
    report_id: String,
    action: CaseAction,
) -> Result<(), String> {
    let evidence = if action == CaseAction::Fix {
        let (council_id, report_id) = (council_id.clone(), report_id.clone());
        let (cid, lessons) = run(&state, "council.report_fix", move |conn, _| {
            let charter = council::Council::load(conn, &council_id)?.charter;
            let case = cases::load(conn, &charter, &council_id, &report_id)?
                .ok_or(CouncilError::NotFound)?;
            let course = listed(conn, &case.course.course_id)?.ok_or(CouncilError::NotFound)?;
            let lessons = case.report.matches.iter().map(|m| m.lesson_id.clone());
            Ok((course.cid, lessons.collect()))
        })
        .await?;
        cited(&state, &cid, &lessons).await?
    } else {
        Vec::new()
    };
    run_signed(&state, "council.report_act", move |conn, key, now| {
        cases::act(conn, key, &council_id, &report_id, action, &evidence, now)
    })
    .await
}
