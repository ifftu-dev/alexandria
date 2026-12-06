use super::*;
use crate::domain::course_staff::{CourseStaffRole, StaffCapabilities};
use review::{DecisionReceipt, Review};

fn verify(db: &Database, actor: &str, course: &str) -> Result<StaffCapabilities> {
    Ok(course_staff::verify_staff_action(
        db.conn(),
        course,
        actor,
        Permission::ReadEvidence,
    )?)
}

pub(crate) fn snapshot(db: &Database, actor: &str, course: &str, id: &str) -> Result<Review> {
    let caps = verify(db, actor, course)?;
    let raw: String = db.conn().query_row(
        "SELECT snapshot FROM irl_remote_drafts WHERE course=?1 AND attempt=?2 AND reviewer=?3",
        params![course, id, actor],
        |r| r.get(0),
    )?;
    let mut view: Review = serde_json::from_str(&raw)?;
    ensure!(
        view.actor_did == actor
            && view.attempt.id == id
            && view.attempt.course_id == course
            && (caps.role != Some(CourseStaffRole::TeachingAssistant)
                || view.reviewer_did.as_deref() == Some(actor)),
        "review unavailable"
    );
    view.capabilities = caps;
    if let Some(pending)=db.conn().query_row("SELECT status FROM irl_pending_decisions WHERE course=?1 AND attempt=?2 AND status IN ('queued','rejected','conflict') ORDER BY rowid DESC LIMIT 1",params![course,id],|r|r.get::<_,String>(0)).optional()? {
        view.delivery=Some(pending);
    }
    Ok(view)
}

pub(crate) fn remember(db: &Database, actor: &str, mut view: Review) -> Result<Review> {
    let course = &view.attempt.course_id;
    let id = &view.attempt.id;
    let caps = verify(db, actor, course)?;
    ensure!(
        view.actor_did == actor
            && (caps.role != Some(CourseStaffRole::TeachingAssistant)
                || view.reviewer_did.as_deref() == Some(actor)),
        "review unavailable"
    );
    view.capabilities = caps;
    match snapshot(db, actor, course, id) {
        Ok(previous) if previous.draft.is_some() => view.draft = previous.draft,
        Ok(_) => (),
        Err(error)
            if matches!(
                error.downcast_ref::<rusqlite::Error>(),
                Some(rusqlite::Error::QueryReturnedNoRows)
            ) =>
        {
            ()
        }
        Err(error) => return Err(error),
    }
    write_view(db, actor, &view)?;
    snapshot(db, actor, course, id)
}
fn write_view(db: &Database, actor: &str, view: &Review) -> Result<()> {
    db.conn().execute(
        "INSERT INTO irl_remote_drafts VALUES(?1,?2,?3,?4) ON CONFLICT(course,attempt,reviewer) DO UPDATE SET snapshot=excluded.snapshot",
        params![
            view.attempt.course_id,
            view.attempt.id,
            actor,
            serde_json::to_string(view)?
        ],
    )?;
    Ok(())
}

pub(crate) fn save_draft(
    db: &Database,
    actor: &str,
    course: &str,
    id: &str,
    draft: review::Draft,
) -> Result<Review> {
    let mut view = snapshot(db, actor, course, id)?;
    ensure!(
        !view.conflicted
            && !matches!(
                view.attempt.review_state.as_deref(),
                Some("released" | "revision_requested")
            )
            && draft.base_version == view.decision_version
            && view
                .attempt
                .revisions
                .iter()
                .any(|r| r.number == draft.revision),
        "review has changed"
    );
    view.draft = Some(draft);
    write_view(db, actor, &view)?;
    Ok(view)
}

pub(crate) fn enqueue(
    db: &Database,
    actor: &str,
    course: &str,
    id: &str,
    decision: &review::Decision,
) -> Result<DecisionReceipt> {
    let tx = db.conn().unchecked_transaction()?;
    course_staff::recheck_queued_staff_decision(
        &tx,
        course,
        actor,
        matches!(decision.decision, review::DecisionKind::Release { .. }),
    )?;
    let view = snapshot(db, actor, course, id)?;
    ensure!(
        view.attempt
            .revisions
            .iter()
            .any(|r| r.number == decision.draft.revision)
            && !decision.operation_id.trim().is_empty(),
        "unobserved evidence or missing operation"
    );
    let raw = serde_json::to_string(decision)?;
    tx.execute("INSERT OR IGNORE INTO irl_pending_decisions(course,attempt,operation,decision,status) VALUES(?1,?2,?3,?4,'queued')",params![course,id,decision.operation_id,raw])?;
    let status:String=tx.query_row("SELECT status FROM irl_pending_decisions WHERE course=?1 AND attempt=?2 AND operation=?3 AND decision=?4",params![course,id,decision.operation_id,raw],|r|r.get(0))?;
    tx.commit()?;
    Ok(DecisionReceipt {
        version: view.decision_version,
        conflicted: status == "conflict",
        delivery: status,
    })
}

#[derive(Clone)]
pub(crate) struct File {
    pub course: String,
    pub attempt: String,
    pub revision: u32,
    pub position: u32,
}

impl File {
    fn size(&self, db: &Database, actor: &str) -> Result<usize> {
        let view = snapshot(db, actor, &self.course, &self.attempt)?;
        let revision = view
            .attempt
            .revisions
            .iter()
            .find(|r| r.number == self.revision && r.received_at.is_some())
            .context("revision unavailable")?;
        Ok(revision
            .files
            .get(self.position as usize)
            .context("attachment unavailable")?
            .size as usize)
    }
    pub fn cursor(&self, db: &Database, actor: &str) -> Result<(usize, bool)> {
        let size = self.size(db, actor)?;
        let (offset,complete):(u32,bool)=db.conn().query_row(
            "SELECT COALESCE(MAX(offset+length(bytes)),0),COALESCE(MAX(complete),0)
             FROM irl_reviewer_chunks WHERE course=?1 AND attempt=?2 AND reviewer=?3 AND revision=?4 AND position=?5",
            params![self.course,self.attempt,actor,self.revision,self.position],|r|Ok((r.get(0)?,r.get(1)?)))?;
        ensure!(
            offset as usize <= size && (!complete || offset as usize == size),
            "invalid cached file"
        );
        Ok((offset as usize, complete))
    }
    pub fn append(
        &self,
        db: &Database,
        actor: &str,
        offset: usize,
        part: review::FileChunk,
    ) -> Result<()> {
        let size = self.size(db, actor)?;
        let next = offset
            .checked_add(part.data.len())
            .context("file size overflow")?;
        ensure!(
            next <= size
                && part.end == (next == size)
                && (part.end || part.data.len() == CHUNK)
                && part.hash.parse::<blake3::Hash>().is_ok(),
            "incorrect attachment data"
        );
        let tx = db.conn().unchecked_transaction()?;
        tx.execute(
            "INSERT OR IGNORE INTO irl_reviewer_chunks VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)",
            params![
                self.course,
                self.attempt,
                actor,
                self.revision,
                self.position,
                i64::try_from(offset)?,
                part.data,
                part.hash,
                part.end
            ],
        )?;
        if part.end && self.read(db, actor).is_err() {
            tx.execute("DELETE FROM irl_reviewer_chunks WHERE course=?1 AND attempt=?2 AND reviewer=?3 AND revision=?4 AND position=?5",
                params![self.course,self.attempt,actor,self.revision,self.position])?;
            tx.commit()?;
            anyhow::bail!("attachment failed verification; reopen to retry");
        }
        tx.commit()?;
        Ok(())
    }
    pub fn read(&self, db: &Database, actor: &str) -> Result<Vec<u8>> {
        let (size, complete) = self.cursor(db, actor)?;
        ensure!(complete, "attachment transfer incomplete");
        let mut stmt=db.conn().prepare("SELECT offset,bytes,file_hash,complete FROM irl_reviewer_chunks
            WHERE course=?1 AND attempt=?2 AND reviewer=?3 AND revision=?4 AND position=?5 ORDER BY offset")?;
        let mut rows = stmt.query(params![
            self.course,
            self.attempt,
            actor,
            self.revision,
            self.position
        ])?;
        let mut bytes = Vec::with_capacity(size);
        let mut digest = None;
        while let Some(row) = rows.next()? {
            ensure!(
                row.get::<_, u32>(0)? as usize == bytes.len(),
                "missing attachment data"
            );
            bytes.extend_from_slice(row.get_ref(1)?.as_blob()?);
            if row.get::<_, bool>(3)? {
                digest = Some(row.get::<_, String>(2)?);
            }
        }
        ensure!(
            bytes.len() == size
                && digest.as_deref() == Some(blake3::hash(&bytes).to_hex().as_str()),
            "attachment integrity check failed"
        );
        Ok(bytes)
    }
}
