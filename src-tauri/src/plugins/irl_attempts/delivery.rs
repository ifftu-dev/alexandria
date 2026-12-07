use super::*;
use crate::domain::course_staff::StaffAction as Permission;
use crate::{
    course_staff,
    notifications::{self, NewNotification, NotificationKind},
};

pub(crate) const CHUNK: usize = 48 * 1024;

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Manifest {
    pub attempt: Attempt,
    pub revision: Revision,
    pub base_config: String,
    pub release_proof: Option<String>,
}

impl Manifest {
    pub fn from_job(db: &Database, local: &str, job: &DeliveryJob) -> Result<Self> {
        let mut attempt = read_attempt(db.conn(), local, &job.attempt_id)?;
        let revision = attempt
            .revisions
            .drain(..)
            .find(|r| r.number == job.revision)
            .context("missing revision")?;
        attempt.outcomes.clear();
        let base_config = db.conn().query_row(
            "SELECT COALESCE(published_config,config_json) FROM irl_attempts WHERE id=?1",
            [&job.attempt_id],
            |r| r.get(0),
        )?;
        let release_proof = db
            .conn()
            .query_row(
                "SELECT document FROM irl_release_proofs WHERE release=?1",
                [&attempt.course_document_cid],
                |r| r.get(0),
            )
            .optional()?;
        Ok(Self {
            attempt,
            revision,
            base_config,
            release_proof,
        })
    }
    fn validate(&self, db: &Database, learner: &str) -> Result<()> {
        let a = &self.attempt;
        let r = &self.revision;
        ensure!(
            a.number > 0
                && r.number > 0
                && a.id
                    == entity_id(&[
                        "irl-attempt",
                        learner,
                        &a.enrollment_id,
                        &a.element_id,
                        &a.number.to_string()
                    ]),
            "invalid attempt identity"
        );
        ensure!(
            a.revisions.is_empty()
                && a.outcomes.is_empty()
                && r.evidence_hash.parse::<blake3::Hash>().is_ok(),
            "invalid evidence manifest"
        );
        let config = IrlReviewConfig::parse_json(&self.base_config).map_err(|e| anyhow!(e))?;
        config.validate().map_err(|e| anyhow!(e))?;
        let base_hash = config.config_hash().map_err(|e| anyhow!(e))?;
        let db_hash = blake3::hash(self.base_config.as_bytes())
            .to_hex()
            .to_string();
        let archived: Option<String> = db
            .conn()
            .query_row(
                "SELECT document FROM irl_release_proofs WHERE release=?1",
                [&a.course_document_cid],
                |row| row.get(0),
            )
            .optional()?;
        let raw = archived
            .as_ref()
            .or(self.release_proof.as_ref())
            .context("unknown published course release")?;
        let doc = crate::content_store::course::decode_course_document(raw.as_bytes())?;
        crate::content_store::course::verify_course_document(&doc)?;
        ensure!(
            Some(blake3::hash(raw.as_bytes()).to_hex().as_str())
                == a.course_document_cid.as_deref()
                && doc.author_did.as_ref()
                    == Some(&course_staff::resolve_course_owner_did(
                        db.conn(),
                        &a.course_id
                    )?)
                && doc.course_id == a.course_id
                && Some(i64::from(doc.version)) == a.course_document_version,
            "incorrect signed course release"
        );
        ensure!(
            doc.chapters
                .iter()
                .flat_map(|ch| &ch.elements)
                .any(|el| el.id == a.element_id
                    && el.element_type == "plugin"
                    && el.plugin_config_cid.as_deref() == Some(db_hash.as_str())
                    && el.plugin.as_ref().is_some_and(
                        |p| p.plugin_id == IRL_REVIEW_PLUGIN_ID && p.accepts(&a.plugin_version)
                    )),
            "activity does not match the signed course release"
        );
        ensure!(
            a.activity_version == entity_id(&[&a.element_id, &base_hash, &a.plugin_cid]),
            "unknown published activity"
        );
        let installed:bool=db.conn().query_row("SELECT EXISTS(SELECT 1 FROM plugin_installed WHERE plugin_cid=?1 AND plugin_id=?2 AND version=?3)",params![a.plugin_cid,IRL_REVIEW_PLUGIN_ID,a.plugin_version],|r|r.get(0))?;
        let bundled = crate::plugins::builtins::find_bundle_by_cid(&a.plugin_cid)
            .and_then(|b| crate::plugins::builtins::bundle_ref(b).ok())
            .is_some_and(|p| {
                p.plugin_id == IRL_REVIEW_PLUGIN_ID && p.min_version == a.plugin_version
            });
        ensure!(installed || bundled, "unrecognised IRL Review plugin");
        let started: DateTime<Utc> = a.started_at.parse()?;
        let at: DateTime<Utc> = r.submitted_at.parse()?;
        ensure!(started <= at, "submission precedes attempt");
        if r.number == 1 {
            validate_grant(db.conn(), learner, a, config, started)?;
        } else {
            let original = read_attempt(db.conn(), learner, &a.id)?;
            ensure!(
                a.config == original.config
                    && a.started_at == original.started_at
                    && a.course_document_cid == original.course_document_cid
                    && a.activity_version == original.activity_version
                    && a.revision_of_attempt_id == original.revision_of_attempt_id,
                "replacement changed frozen terms"
            );
        }
        let expected = &a.config;
        ensure!(
            !past(expected.cutoff_at.as_deref(), at)?
                && r.late == past(expected.due_at.as_deref(), at)?,
            "invalid submission time"
        );
        ensure!(
            !r.files.is_empty() && r.files.len() <= expected.max_files as usize,
            "invalid file count"
        );
        for f in &r.files {
            ensure!(
                u64::from(f.size) <= expected.max_file_bytes
                    && !f.name.trim().is_empty()
                    && accepts(&expected.accept, &f.name, &f.mime),
                "invalid attachment"
            );
        }
        Ok(())
    }
}

fn validate_grant(
    conn: &Connection,
    learner: &str,
    a: &Attempt,
    config: IrlReviewConfig,
    started: DateTime<Utc>,
) -> Result<()> {
    let mut expected = config;
    let mut stmt = conn.prepare(
        "SELECT p.id, o.outcome_json, EXISTS(SELECT 1 FROM irl_attempts used
           WHERE used.revision_of_attempt_id=p.id AND used.number<?5)
         FROM irl_attempts p JOIN irl_learner_outcomes o ON o.attempt_id=p.id
         WHERE p.learner_did=?1 AND p.course_id=?2 AND p.enrollment_id=?3
           AND p.element_id=?4 AND p.number<?5
           AND json_extract(o.outcome_json,'$.kind')='revision_requested'
         ORDER BY o.version DESC",
    )?;
    let mut rows = stmt.query(params![
        learner,
        a.course_id,
        a.enrollment_id,
        a.element_id,
        a.number
    ])?;
    let mut grants = std::collections::HashSet::new();
    let mut matched_parent = false;
    while let Some(row) = rows.next()? {
        let parent: String = row.get(0)?;
        let outcome: review::LearnerOutcome = serde_json::from_str(&row.get::<_, String>(1)?)?;
        if outcome.created_at.parse::<DateTime<Utc>>()? > started {
            continue;
        }
        if a.revision_of_attempt_id.as_ref() == Some(&parent) && !matched_parent {
            if let Some(due) = outcome.new_due_at {
                extend_revision_deadline(&mut expected, due)?;
            }
            matched_parent = true;
        }
        if a.revision_of_attempt_id.is_some() || row.get::<_, bool>(2)? {
            grants.insert(parent);
        }
    }
    ensure!(
        a.revision_of_attempt_id.is_none() || matched_parent,
        "unknown revision grant"
    );
    if let (Some(base), Some(frozen)) = (expected.max_attempts, a.config.max_attempts) {
        let maximum = base.saturating_add(u32::try_from(grants.len())?);
        ensure!(
            (base..=maximum).contains(&frozen),
            "invalid attempt allowance"
        );
        expected.max_attempts = Some(frozen);
    }
    ensure!(
        a.config == expected && expected.max_attempts.is_none_or(|n| a.number <= n),
        "invalid frozen terms"
    );
    Ok(())
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) enum Transfer {
    Next { position: u32, offset: u32 },
    Received { at: DateTime<Utc> },
    ReplacementNeedsReopen,
}

pub(crate) fn require_inbox(db: &Database, local: &str, course: &str) -> Result<()> {
    ensure!(
        course_staff::resolve_course_owner_did(db.conn(), course)?.as_str() == local,
        "course inbox unavailable"
    );
    Ok(())
}

pub(crate) fn offer(db: &Database, local: &str, actor: &str, m: &Manifest) -> Result<Transfer> {
    let a = &m.attempt;
    let r = &m.revision;
    require_inbox(db, local, &a.course_id)?;
    let tx = db.conn().unchecked_transaction()?;
    if let Some(received) =
        complete_receipt(&tx, actor, &a.course_id, &a.id, r.number, &r.evidence_hash)?
    {
        return Ok(received);
    }
    m.validate(db, actor)?;
    if blocked_replacement(&tx, actor, &a.course_id, &a.id, r.number)? {
        tx.commit()?;
        return Ok(Transfer::ReplacementNeedsReopen);
    }
    ensure!(eligible(&tx, actor, m)?, "attempt or revision unavailable");
    let json = serde_json::to_string(m)?;
    // A retry may carry a different local receipt. Compare the immutable evidence identity.
    tx.execute("INSERT OR IGNORE INTO irl_incoming(id,revision,course,learner,manifest) VALUES(?1,?2,?3,?4,?5)",params![a.id,r.number,a.course_id,actor,json])?;
    let (position,offset)=tx.query_row("SELECT position,offset FROM irl_incoming WHERE id=?1 AND revision=?2 AND learner=?3 AND course=?4 AND json_extract(manifest,'$.revision.evidence_hash')=?5",
        params![a.id,r.number,actor,a.course_id,r.evidence_hash],|r|Ok((r.get(0)?,r.get(1)?)))?;
    tx.commit()?;
    Ok(Transfer::Next { position, offset })
}

fn blocked_replacement(
    conn: &Connection,
    learner: &str,
    course: &str,
    id: &str,
    revision: u32,
) -> Result<bool> {
    if revision <= 1 {
        return Ok(false);
    }
    let blocked = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM irl_attempts a WHERE id=?1 AND learner_did=?2 AND course_id=?3
         AND remote AND review_state IS NOT NULL AND EXISTS (
             SELECT 1 FROM irl_evidence_revisions r WHERE r.attempt_id=a.id AND r.number<?4))",
        params![id, learner, course, revision],
        |r| r.get::<_, bool>(0),
    )?;
    if blocked {
        conn.execute(
            "DELETE FROM irl_incoming WHERE id=?1 AND revision=?2 AND learner=?3 AND course=?4",
            params![id, revision, learner, course],
        )?;
    }
    Ok(blocked)
}

fn complete_receipt(
    conn: &Connection,
    actor: &str,
    course: &str,
    id: &str,
    revision: u32,
    hash: &str,
) -> Result<Option<Transfer>> {
    let received=conn.query_row(
        "SELECT r.evidence_hash,r.received_at FROM irl_evidence_revisions r JOIN irl_attempts a ON a.id=r.attempt_id
        WHERE a.id=?1 AND a.learner_did=?2 AND a.course_id=?3 AND r.number=?4 AND a.remote",
        params![id,actor,course,revision],|row|Ok((row.get::<_,String>(0)?,row.get::<_,String>(1)?))).optional()?;
    received
        .map(|(stored, at)| {
            ensure!(stored == hash, "different evidence already received");
            Ok(Transfer::Received { at: at.parse()? })
        })
        .transpose()
}

fn eligible(conn: &Connection, actor: &str, m: &Manifest) -> Result<bool> {
    let a = &m.attempt;
    let count:u32=conn.query_row("SELECT COUNT(*) FROM irl_attempts WHERE remote AND learner_did=?1 AND course_id=?2 AND course_document_cid IS ?3 AND element_id=?4 AND number<?5",
        params![actor,a.course_id,a.course_document_cid,a.element_id,a.number],|r|r.get(0))?;
    let existing: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM irl_attempts WHERE id=?1)",
        [&a.id],
        |r| r.get(0),
    )?;
    if !existing {
        let prior:u32=conn.query_row("SELECT COUNT(*) FROM irl_attempts WHERE remote AND learner_did=?1 AND course_id=?2 AND course_document_cid IS ?3 AND element_id=?4",
            params![actor,a.course_id,a.course_document_cid,a.element_id],|r|r.get(0))?;
        return Ok(m.revision.number == 1
            && prior.checked_add(1) == Some(a.number)
            && count == prior);
    }
    Ok(conn.query_row("SELECT EXISTS(SELECT 1 FROM irl_attempts a WHERE id=?1 AND course_id=?2 AND learner_did=?3 AND remote AND review_state IS NULL AND activity_version=?4 AND
      (SELECT MAX(number)+1 FROM irl_evidence_revisions WHERE attempt_id=a.id)=?5)",params![a.id,a.course_id,actor,a.activity_version,m.revision.number],|r|r.get(0))?)
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Chunk {
    pub course: String,
    pub id: String,
    pub revision: u32,
    pub hash: String,
    pub position: u32,
    pub offset: u32,
    pub bytes: Vec<u8>,
}
pub(crate) fn chunk(db: &Database, local: &str, actor: &str, c: Chunk) -> Result<Transfer> {
    require_inbox(db, local, &c.course)?;
    let mut tx = db.conn().unchecked_transaction()?;
    if let Some(received) = complete_receipt(&tx, actor, &c.course, &c.id, c.revision, &c.hash)? {
        return Ok(received);
    }
    if blocked_replacement(&tx, actor, &c.course, &c.id, c.revision)? {
        tx.commit()?;
        return Ok(Transfer::ReplacementNeedsReopen);
    }
    let (json,position,offset):(String,u32,u32)=tx.query_row("SELECT manifest,position,offset FROM irl_incoming WHERE id=?1 AND revision=?2 AND learner=?3 AND course=?4",
        params![c.id,c.revision,actor,c.course],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
    let m: Manifest = serde_json::from_str(&json)?;
    ensure!(m.revision.evidence_hash == c.hash, "different evidence");
    if (position, offset) != (c.position, c.offset) {
        return Ok(Transfer::Next { position, offset });
    }
    let file = m
        .revision
        .files
        .get(position as usize)
        .context("invalid attachment position")?;
    let remaining = (file.size - offset) as usize;
    ensure!(c.bytes.len() == remaining.min(CHUNK), "invalid chunk size");
    tx.execute(
        "INSERT INTO irl_chunks VALUES(?1,?2,?3,?4,?5)",
        params![c.id, c.revision, position, offset, c.bytes],
    )?;
    let mut next = position;
    let mut off = offset + c.bytes.len() as u32;
    if off == file.size {
        next += 1;
        off = 0;
    }
    let result = if next as usize == m.revision.files.len() {
        ensure!(
            eligible(&tx, actor, &m)?,
            "attempt was claimed or superseded"
        );
        let at = Utc::now();
        let staged = tx.savepoint()?;
        if let Err(error) = persist(&staged, actor, &m, at) {
            drop(staged);
            if error.is::<IntegrityMismatch>() {
                tx.execute(
                    "DELETE FROM irl_incoming WHERE id=?1 AND revision=?2",
                    params![c.id, c.revision],
                )?;
                tx.commit()?;
            }
            return Err(error);
        }
        staged.commit()?;
        tx.execute(
            "DELETE FROM irl_incoming WHERE id=?1 AND revision=?2",
            params![c.id, c.revision],
        )?;
        Transfer::Received { at }
    } else {
        tx.execute(
            "UPDATE irl_incoming SET position=?3,offset=?4 WHERE id=?1 AND revision=?2",
            params![c.id, c.revision, next, off],
        )?;
        Transfer::Next {
            position: next,
            offset: off,
        }
    };
    tx.commit()?;
    Ok(result)
}

#[derive(Debug, thiserror::Error)]
#[error("attachment integrity check failed")]
struct IntegrityMismatch;

fn persist(conn: &Connection, learner: &str, m: &Manifest, now: DateTime<Utc>) -> Result<()> {
    let a = &m.attempt;
    let r = &m.revision;
    if r.number == 1 {
        conn.execute("INSERT INTO irl_attempts(id,learner_did,enrollment_id,element_id,number,course_id,course_document_cid,course_document_version,course_version,activity_version,plugin_cid,plugin_version,config_json,started_at,submitted_at,revision_of_attempt_id,remote,published_config)
          VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,1,?17)",
          params![a.id,learner,a.enrollment_id,a.element_id,a.number,a.course_id,a.course_document_cid,a.course_document_version,a.course_version,a.activity_version,a.plugin_cid,a.plugin_version,serde_json::to_string(&a.config)?,a.started_at,r.submitted_at,a.revision_of_attempt_id,m.base_config])?;
    }
    conn.execute(
        "INSERT INTO irl_evidence_revisions(attempt_id,number,submitted_at,late,receipt,received_at,evidence_hash,comment,skills_json) VALUES(?1,?2,?3,?4,'received_by_staff',?5,?6,?7,?8)",
        params![
            a.id,
            r.number,
            r.submitted_at,
            r.late,
            now.to_rfc3339(),
            r.evidence_hash,
            r.comment,
            serde_json::to_string(&r.skills)?
        ],
    )?;
    // Hash the ticket 03 Evidence encoding one file at a time, so the peak
    // allocation is bounded by an individual attachment.
    let mut hash = blake3::Hasher::new();
    hash.update(br#"{"files":["#);
    for (pos, f) in r.files.iter().enumerate() {
        let mut stmt=conn.prepare("SELECT bytes FROM irl_chunks WHERE id=?1 AND revision=?2 AND position=?3 ORDER BY offset")?;
        let mut rows = stmt.query(params![a.id, r.number, pos as u32])?;
        let mut bytes = Vec::with_capacity(f.size as usize);
        while let Some(row) = rows.next()? {
            bytes.extend_from_slice(row.get_ref(0)?.as_blob()?);
        }
        ensure!(bytes.len() == f.size as usize, "incomplete attachment");
        if pos > 0 {
            hash.update(b",");
        }
        serde_json::to_writer(
            &mut hash,
            &InputFile {
                name: f.name.clone(),
                mime: f.mime.clone(),
                data_b64: STANDARD.encode(&bytes),
            },
        )?;
        conn.execute(
            "INSERT INTO irl_private_files VALUES(?1,?2,?3,?4,?5,?6,?7)",
            params![
                a.id,
                r.number,
                pos as u32,
                f.name,
                f.mime,
                bytes,
                blake3::hash(&bytes).to_hex().as_str()
            ],
        )?;
    }
    hash.update(br#"],"comment":"#);
    serde_json::to_writer(&mut hash, &r.comment)?;
    hash.update(br#","skills":"#);
    serde_json::to_writer(&mut hash, &r.skills)?;
    hash.update(b"}");
    ensure!(
        hash.finalize().to_hex().as_str() == r.evidence_hash,
        IntegrityMismatch
    );
    let mut notify_owner = true;
    if let Some(parent) = a
        .revision_of_attempt_id
        .as_deref()
        .filter(|_| r.number == 1)
    {
        let reviewer:Option<String>=conn.query_row(
            "SELECT reviewer_did FROM irl_staff_decisions WHERE attempt_id=?1 AND applied_version IS NOT NULL
            AND json_extract(request_json,'$.decision.kind')='revision' ORDER BY applied_version DESC LIMIT 1",
            [parent],|r|r.get(0)).optional()?;
        if let Some(did) = reviewer.filter(|did| {
            course_staff::verify_staff_action(conn, &a.course_id, did, Permission::ClaimAttempt)
                .is_ok()
        }) {
            conn.execute(
                "UPDATE irl_attempts SET reviewer_did=?1, review_state='claimed' WHERE id=?2",
                params![did, a.id],
            )?;
            notify_owner =
                course_staff::resolve_course_owner_did(conn, &a.course_id)?.as_str() == did;
        }
    }
    if notify_owner {
        notify(
            conn,
            &format!("submission:{}:{}", a.id, r.number),
            "Submission ready",
            "/instructor/inbox",
        )?;
    }
    Ok(())
}

pub(crate) fn notify(conn: &Connection, key: &str, title: &str, route: &str) -> Result<()> {
    if let Some(recorded) = notifications::record_if_enabled(
        conn,
        &NewNotification::new(NotificationKind::Generic, title, "")
            .route(route)
            .payload(serde_json::json!({"review_action":title}))
            .dedupe(key),
    )? {
        conn.execute(
            "INSERT INTO irl_notification_events VALUES(?1,?2)",
            params![recorded.row.id, serde_json::to_string(&recorded.row)?],
        )?;
    }
    Ok(())
}

pub(crate) fn outgoing_chunk(
    db: &Database,
    learner: &str,
    job: &DeliveryJob,
    position: u32,
    offset: u32,
) -> Result<Chunk> {
    let (course,bytes)=db.conn().query_row("SELECT a.course_id,substr(f.bytes,?5+1,?6) FROM irl_private_files f JOIN irl_attempts a ON a.id=f.attempt_id
        WHERE a.id=?1 AND a.learner_did=?2 AND NOT a.remote AND f.revision=?3 AND f.position=?4 AND ?5<=length(f.bytes)",
        params![job.attempt_id,learner,job.revision,position,offset,CHUNK as u32],|r|Ok((r.get(0)?,r.get(1)?)))?;
    Ok(Chunk {
        course,
        id: job.attempt_id.clone(),
        revision: job.revision,
        hash: job.evidence_hash.clone(),
        position,
        offset,
        bytes,
    })
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Feedback {
    pub course: String,
    pub id: String,
    pub state: Option<String>,
    pub outcomes: Vec<review::LearnerOutcome>,
    pub version: u32,
}

pub(crate) fn feedback(db: &Database, local: &str, learner: &str) -> Result<Vec<Feedback>> {
    let mut stmt=db.conn().prepare("SELECT a.course_id,a.id,a.review_state,a.decision_version FROM irl_attempts a
        LEFT JOIN irl_feedback_delivery d ON a.id=d.attempt_id WHERE a.remote AND NOT a.conflicted AND learner_did=?1 AND review_state IS NOT NULL
        AND COALESCE(d.receipt,'') != printf('%d-%s',a.decision_version,a.review_state)")?;
    let mut rows = stmt.query([learner])?;
    let mut messages = Vec::new();
    while let Some(row) = rows.next()? {
        let course: String = row.get(0)?;
        require_inbox(db, local, &course)?;
        let id: String = row.get(1)?;
        let outcomes = review::outcomes(db.conn(), &id)?;
        let state: String = row.get(2)?;
        messages.push(Feedback {
            course,
            id,
            state: Some(if state == "recommended" {
                "claimed".into()
            } else {
                state
            }),
            version: row.get(3)?,
            outcomes,
        });
    }
    Ok(messages)
}

pub(crate) fn receive_feedback(db: &Database, local: &str, actor: &str, f: Feedback) -> Result<()> {
    require_inbox(db, actor, &f.course)?;
    let tx = db.conn().unchecked_transaction()?;
    let a = read_attempt(&tx, local, &f.id)?;
    ensure!(
        a.course_id == f.course && a.submitted_at.is_some(),
        "attempt unavailable"
    );
    ensure!(
        matches!(
            f.state.as_deref(),
            Some("claimed" | "released" | "revision_requested")
        ),
        "invalid learner state"
    );
    let current: u32 = tx.query_row(
        "SELECT decision_version FROM irl_attempts WHERE id=?1 AND NOT remote",
        [&f.id],
        |r| r.get(0),
    )?;
    if f.version < current {
        return Ok(());
    }
    for o in &f.outcomes {
        ensure!(
            o.version <= f.version && a.revisions.iter().any(|r| r.number == o.revision),
            "incorrect outcome binding"
        );
        let inserted = tx.execute(
            "INSERT OR IGNORE INTO irl_learner_outcomes VALUES(?1,?2,?3)",
            params![a.id, o.version, serde_json::to_string(o)?],
        )?;
        if inserted == 1 {
            review::apply_learner_progress(db, &a, o)?;
            let title = match o.kind {
                review::OutcomeKind::RevisionRequested => "Revision requested",
                review::OutcomeKind::Released => "Grade released",
            };
            notify(
                &tx,
                &format!("review:{}:{}", a.id, o.version),
                title,
                &format!("/learn/{}?element={}", a.course_id, a.element_id),
            )?;
        }
    }
    tx.execute(
        "UPDATE irl_attempts SET review_state=?2,decision_version=?3 WHERE id=?1",
        params![a.id, f.state, f.version],
    )?;
    tx.commit()?;
    Ok(())
}

pub(crate) fn ack_feedback(
    db: &Database,
    local: &str,
    learner: &str,
    id: &str,
    version: u32,
    state: &str,
) -> Result<()> {
    let (course,stored):(String,String)=db.conn().query_row("SELECT course_id,review_state FROM irl_attempts WHERE remote AND id=?1 AND learner_did=?2 AND decision_version=?3",params![id,learner,version],|r|Ok((r.get(0)?,r.get(1)?)))?;
    require_inbox(db, local, &course)?;
    ensure!(
        stored == state || (stored == "recommended" && state == "claimed"),
        "state changed"
    );
    db.conn().execute(
        "INSERT OR REPLACE INTO irl_feedback_delivery VALUES(?1,?2)",
        params![id, format!("{version}-{stored}")],
    )?;
    Ok(())
}

pub(crate) fn replacement(
    db: &Database,
    local: &str,
    learner: &str,
    course: &str,
    id: &str,
    at: DateTime<Utc>,
) -> Result<()> {
    require_inbox(db, local, course)?;
    let tx = db.conn().unchecked_transaction()?;
    let attempt = read_attempt(&tx, learner, id)?;
    let reviewer: Option<String> = tx.query_row(
        "SELECT reviewer_did FROM irl_attempts WHERE id=?1 AND course_id=?2 AND learner_did=?3 AND remote",
        params![id, course, learner], |r| r.get(0),
    )?;
    ensure!(
        attempt.submitted_at.is_some()
            && (attempt.review_state.is_some() || past(attempt.config.cutoff_at.as_deref(), at)?),
        "replacement request unavailable"
    );
    if let Some(previous) = attempt.replacement_requested_at {
        ensure!(
            previous.parse::<DateTime<Utc>>()? == at,
            "replacement request changed"
        );
    } else {
        tx.execute(
            "UPDATE irl_attempts SET replacement_requested_at=?2 WHERE id=?1",
            params![id, at.to_rfc3339()],
        )?;
        if reviewer.as_deref().is_none_or(|did| did == local) {
            notify(
                &tx,
                &format!("replacement:{id}"),
                "Replacement requested",
                "/instructor/inbox",
            )?;
        }
    }
    tx.commit()?;
    Ok(())
}

pub(crate) fn claim(db: &Database, actor: &str, course: &str, id: &str) -> Result<()> {
    course_staff::verify_staff_action(db.conn(), course, actor, Permission::ClaimAttempt)?;
    let snapshot=db.conn().query_row("SELECT decision_version,r.number,r.evidence_hash FROM irl_attempts a JOIN irl_evidence_revisions r ON r.attempt_id=a.id WHERE a.id=?1 AND course_id=?2 AND r.receipt='received_by_staff' AND (a.reviewer_did IS NULL OR a.reviewer_did=?3) ORDER BY r.number DESC LIMIT 1",
        params![id,course,actor],|r|Ok(review::ClaimSnapshot{version:r.get(0)?,revision:r.get(1)?,evidence_hash:r.get(2)?}))?;
    ensure!(
        review::receive_claim(db, actor, course, id, &snapshot)?,
        "already assigned"
    );
    Ok(())
}
pub(crate) mod staff;
