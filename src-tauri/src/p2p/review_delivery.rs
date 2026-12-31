//! Private review RPC. The libp2p connection authenticates a device, while a signature binds
//! its current profile DID to both ends of this stream and the request nonce.
use super::{inbound::InboundDatabase, network::SwarmCommand};
use crate::{
    course_staff,
    db::Database,
    domain::{council::CouncilRecord, course_staff::CourseStaffList, plugin::ReviewQueueItem},
    plugins::{
        irl_attempts::{
            self,
            delivery::{self, Chunk, Feedback, Manifest, Transfer},
            review,
        },
        irl_review,
    },
};
use alexandria_verify::did::{Did, IdentityPublicKeys};
use alexandria_verify::vc::sign::HybridSigningKey;
use anyhow::{anyhow, ensure, Context, Result};
use ed25519_dalek::{Signature, Signer};
use libp2p::PeerId;
use serde::{Deserialize, Serialize};
use std::{sync::Arc, time::Duration};
use tokio::sync::{mpsc, oneshot};

#[derive(Debug, Serialize, Deserialize)]
pub(crate) enum Request {
    Hello,
    Offer(Box<Manifest>),
    Chunk(Chunk),
    Feedback(Feedback),
    Replacement {
        course: String,
        id: String,
        at: chrono::DateTime<chrono::Utc>,
    },
    Queue {
        course: String,
        cached: Vec<String>,
    },
    Act {
        course: String,
        id: String,
        action: review::StaffAction,
    },
    File {
        course: String,
        id: String,
        revision: u32,
        position: u32,
        offset: usize,
    },
    Decide {
        course: String,
        id: String,
        decision: review::Decision,
    },
    Staff(CourseStaffList),
    /// Which public council records this device holds in a range of ids. The
    /// answer says what each side is missing there.
    CouncilSync(councils::Page),
    CouncilRecords(Vec<CouncilRecord>),
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) enum Reply {
    Ok,
    Denied,
    Transfer(Transfer),
    Queue {
        items: Vec<ReviewQueueItem>,
        actions: Vec<String>,
        expired: Vec<String>,
    },
    Review(Box<review::Review>),
    Bytes(review::FileChunk),
    Decision(review::DecisionReceipt),
    Councils {
        records: Vec<CouncilRecord>,
        wanted: Vec<String>,
        /// The answer is complete up to here; everything asked when `None`.
        upto: Option<String>,
        /// Councils this device wants no records of.
        skip: Vec<String>,
    },
}

fn handle(db: &Database, local: &str, actor: &str, request: Request) -> Result<Reply> {
    match request {
        Request::Hello => Ok(Reply::Ok),
        Request::Offer(m) => Ok(Reply::Transfer(delivery::offer(db, local, actor, &m)?)),
        Request::Chunk(c) => Ok(Reply::Transfer(delivery::chunk(db, local, actor, c)?)),
        Request::Replacement { course, id, at } => {
            delivery::replacement(db, local, actor, &course, &id, at)?;
            Ok(Reply::Ok)
        }
        Request::Feedback(f) => {
            delivery::receive_feedback(db, local, actor, f)?;
            Ok(Reply::Ok)
        }
        Request::Queue { course, cached } => {
            delivery::require_inbox(db, local, &course)?;
            let items: Vec<_> = irl_review::course_queue(
                db.conn(),
                actor,
                Some(&course),
                Some(crate::domain::irl_review_config::IRL_REVIEW_PLUGIN_ID),
            )?
            .into_iter()
            .filter(|item| item.review_course_id.is_some())
            .collect();
            let mut actions = Vec::new();
            for item in &items {
                let action:Option<String>=db.conn().query_row(
                    "SELECT CASE WHEN reviewer_did=?2 OR reviewer_did IS NULL THEN
                        printf('%s:%d:%s:%s',id,decision_version,COALESCE(reviewer_did,'unassigned'),COALESCE(replacement_requested_at,'')) END
                     FROM irl_attempts WHERE course_id=?3 AND id=?1",
                    rusqlite::params![item.id,actor,course],|r|r.get(0))?;
                if let Some(action) = action {
                    actions.push(action);
                }
            }
            let mut expired = Vec::new();
            for id in cached {
                if !review::may_open(db, actor, &course, &id)? {
                    expired.push(id);
                }
            }
            Ok(Reply::Queue {
                items,
                actions,
                expired,
            })
        }
        Request::Act { course, id, action } => {
            delivery::require_inbox(db, local, &course)?;
            if matches!(action, review::StaffAction::Claim) {
                delivery::claim(db, actor, &course, &id)?;
            }
            Ok(Reply::Review(Box::new(review::act(
                db, actor, &course, &id, action,
            )?)))
        }
        Request::File {
            course,
            id,
            revision,
            position,
            offset,
        } => {
            delivery::require_inbox(db, local, &course)?;
            Ok(Reply::Bytes(review::attachment_chunk(
                db, actor, &course, &id, revision, position, offset,
            )?))
        }
        Request::Decide {
            course,
            id,
            decision,
        } => {
            delivery::require_inbox(db, local, &course)?;
            let receipt = review::decide(db, actor, &course, &id, &decision, chrono::Utc::now())?;
            if receipt.conflicted
                || matches!(
                    decision.decision,
                    review::DecisionKind::Escalate { .. } | review::DecisionKind::Recommend { .. }
                )
            {
                delivery::notify(
                    db.conn(),
                    &format!("review:{id}:{}", receipt.version),
                    "Review needs your decision",
                    "/instructor/inbox",
                )?;
            }
            Ok(Reply::Decision(receipt))
        }
        Request::Staff(list) => {
            let course = &list.payload.course_id;
            delivery::require_inbox(db, actor, course)?;
            let previous = course_staff::get_staff_list(db.conn(), course)?;
            ensure!(
                list.payload
                    .entries
                    .iter()
                    .any(|e| e.staff_did.as_str() == local)
                    || previous.as_ref().is_some_and(|l| l
                        .payload
                        .entries
                        .iter()
                        .any(|e| e.staff_did.as_str() == local))
                    || previous.as_ref() == Some(&list),
                "not a recipient"
            );
            if previous.as_ref() != Some(&list) {
                course_staff::apply_signed_staff_list(db.conn(), &list)?;
            }
            if !list
                .payload
                .entries
                .iter()
                .any(|e| e.staff_did.as_str() == local)
            {
                clear_staff_cache(db, course, local)?;
            }
            Ok(Reply::Ok)
        }
        Request::CouncilSync(page) => councils::answer(db, page),
        Request::CouncilRecords(records) => {
            councils::receive(db, &records)?;
            Ok(Reply::Ok)
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Frame {
    did: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    did_document: Option<String>,
    nonce: String,
    at: i64,
    body: String,
    signature: String,
}

fn clear_staff_cache(db: &Database, course: &str, reviewer: &str) -> Result<()> {
    let tx = db.conn().unchecked_transaction()?;
    tx.execute(
        "DELETE FROM irl_remote_drafts WHERE course=?1 AND reviewer=?2",
        rusqlite::params![course, reviewer],
    )?;
    // The queue and pending operations live in the authenticated reviewer's profile.
    tx.execute("DELETE FROM irl_remote_queue WHERE course=?1", [course])?;
    tx.execute(
        "UPDATE irl_pending_decisions SET status='rejected' WHERE course=?1 AND status='queued'",
        [course],
    )?;
    tx.execute("DELETE FROM irl_pending_claims WHERE course=?1", [course])?;
    tx.commit()?;
    Ok(())
}

impl Frame {
    fn signing_bytes(&self, from: PeerId, to: PeerId, reply: bool) -> Result<Vec<u8>> {
        let profile = crate::network_profile::embedded_preprod().map_err(|e| anyhow!("{e}"))?;
        let protocol = profile.wire_protocols().private_review;
        Ok(serde_json::to_vec(&(
            protocol.as_ref(),
            &profile.network_id,
            from.to_string(),
            to.to_string(),
            reply,
            &self.did,
            &self.nonce,
            self.at,
            &self.body,
        ))?)
    }
    fn sign(
        key: &HybridSigningKey,
        from: PeerId,
        to: PeerId,
        nonce: String,
        reply: bool,
        body: &impl Serialize,
    ) -> Result<Self> {
        let mut f = Self {
            did: key.short_did().0.clone(),
            did_document: Some(key.long_did().0.clone()),
            nonce,
            at: chrono::Utc::now().timestamp(),
            body: serde_json::to_string(body)?,
            signature: String::new(),
        };
        f.signature = hex::encode(
            key.ed25519()
                .sign(&f.signing_bytes(from, to, reply)?)
                .to_bytes(),
        );
        Ok(f)
    }
    fn verify(&self, from: PeerId, to: PeerId, reply: bool) -> Result<()> {
        ensure!(
            self.at.abs_diff(chrono::Utc::now().timestamp()) <= 120 && self.nonce.len() == 36,
            "expired request"
        );
        let key = IdentityPublicKeys::resolve_from_did_or_doc(
            &Did(self.did.clone()),
            self.did_document.as_deref(),
        )?
        .ed25519;
        key.verify_strict(
            &self.signing_bytes(from, to, reply)?,
            &Signature::from_slice(&hex::decode(&self.signature)?)?,
        )?;
        Ok(())
    }
}

pub(crate) fn respond(
    db: &Database,
    key: &HybridSigningKey,
    me: PeerId,
    peer: PeerId,
    f: Frame,
) -> Result<Frame> {
    f.verify(peer, me, false)?;
    let local = key.short_did();
    ensure!(
        crate::settings::SettingsStore::get(
            db.conn(),
            crate::settings::registry::keys::IDENTITY_LOCAL_DID
        ) == local.as_str(),
        "profile changed"
    );
    let request = serde_json::from_str(&f.body)?;
    let checks_access = matches!(
        request,
        Request::Queue { .. }
            | Request::File { .. }
            | Request::Act {
                action: review::StaffAction::Open,
                ..
            }
    );
    let reply = match handle(db, local.as_str(), &f.did, request) {
        Ok(reply) => reply,
        Err(error)
            if error.is::<review::EvidenceDenied>()
                || matches!(
                    error.downcast_ref::<course_staff::StaffAuthError>(),
                    Some(course_staff::StaffAuthError::Unauthorized { .. })
                ) =>
        {
            Reply::Denied
        }
        Err(error)
            if checks_access
                || error
                    .downcast_ref::<rusqlite::Error>()
                    .is_some_and(|sql| !matches!(sql, rusqlite::Error::QueryReturnedNoRows))
                || error.is::<course_staff::StaffAuthError>()
                || error.is::<serde_json::Error>() =>
        {
            return Err(error)
        }
        Err(_) => Reply::Denied,
    };
    Frame::sign(key, me, peer, f.nonce, true, &reply)
}

#[derive(Clone)]
pub(crate) struct Client {
    tx: mpsc::Sender<SwarmCommand>,
    me: PeerId,
    key: Arc<HybridSigningKey>,
    /// Opens copying reports sealed to this person.
    open: Option<x_wing::DecapsulationKey>,
    db: InboundDatabase,
    events: mpsc::Sender<super::types::P2pEvent>,
    identities: Arc<tokio::sync::RwLock<std::collections::HashMap<PeerId, String>>>,
    /// When each peer is next asked about councils.
    council_turns: councils::Turns,
}
impl Client {
    pub fn new(
        tx: mpsc::Sender<SwarmCommand>,
        me: PeerId,
        key: Arc<HybridSigningKey>,
        db: InboundDatabase,
        events: mpsc::Sender<super::types::P2pEvent>,
    ) -> Self {
        Self {
            tx,
            me,
            key,
            open: None,
            db,
            events,
            identities: Default::default(),
            council_turns: Default::default(),
        }
    }
    pub fn with_open_key(mut self, open: Option<x_wing::DecapsulationKey>) -> Self {
        self.open = open;
        self
    }
    async fn peers(&self) -> Result<Vec<PeerId>> {
        let (tx, mut rx) = mpsc::channel(1);
        self.tx
            .send(SwarmCommand::Peers { reply: tx })
            .await
            .map_err(|_| anyhow!("node stopped"))?;
        let peers = rx.recv().await.context("node stopped")?;
        self.identities
            .write()
            .await
            .retain(|peer, _| peers.contains(peer));
        Ok(peers)
    }
    async fn exchange(
        &self,
        peer: PeerId,
        expected: Option<&str>,
        request: Request,
    ) -> Result<(String, Reply)> {
        let nonce = uuid::Uuid::new_v4().to_string();
        let frame = Frame::sign(&self.key, self.me, peer, nonce.clone(), false, &request)?;
        let (tx, rx) = oneshot::channel();
        self.tx
            .send(SwarmCommand::Review {
                peer,
                frame,
                reply: tx,
            })
            .await
            .map_err(|_| anyhow!("node stopped"))?;
        let f = rx.await??;
        f.verify(peer, self.me, true)?;
        ensure!(
            f.nonce == nonce && expected.is_none_or(|did| did == f.did),
            "unexpected peer response"
        );
        Ok((f.did, serde_json::from_str(&f.body)?))
    }
    async fn identity(&self, peer: PeerId) -> Result<String> {
        if let Some(did) = self.identities.read().await.get(&peer).cloned() {
            return Ok(did);
        }
        let (did, reply) = self.exchange(peer, None, Request::Hello).await?;
        ensure!(matches!(reply, Reply::Ok), "unavailable");
        self.identities.write().await.insert(peer, did.clone());
        Ok(did)
    }
    pub(crate) async fn request(&self, did: &str, req: Request) -> Result<Reply> {
        self.run(|_, _| Ok(())).await?;
        for peer in self.peers().await? {
            if self.identity(peer).await.as_deref().ok() == Some(did) {
                return Ok(self.exchange(peer, Some(did), req).await?.1);
            }
        }
        Err(anyhow!("course inbox offline"))
    }
    async fn run<T: Send + 'static>(
        &self,
        f: impl FnOnce(&Database, &str) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let did = self.key.short_did().0.clone();
        self.db
            .run_active("p2p.review-delivery", move |db| {
                if crate::settings::SettingsStore::get(
                    db.conn(),
                    crate::settings::registry::keys::IDENTITY_LOCAL_DID,
                ) != did
                {
                    return Err("profile changed".into());
                }
                f(db, &did).map_err(|e| e.to_string())
            })
            .await
            .map_err(|e| anyhow!(e))
    }
    async fn upload(
        &self,
        peer: PeerId,
        owner: &str,
        job: irl_attempts::DeliveryJob,
    ) -> Result<()> {
        let j = job.clone();
        let dest = owner.to_string();
        let manifest = self
            .run(move |db, local| {
                let m = Manifest::from_job(db, local, &j)?;
                delivery::require_inbox(db, &dest, &m.attempt.course_id)?;
                irl_attempts::begin_transfer(db.conn(), &j)?;
                Ok(m)
            })
            .await?;
        let mut previous = None;
        let mut request = Request::Offer(Box::new(manifest));
        loop {
            match self.exchange(peer, Some(owner), request).await?.1 {
                Reply::Transfer(Transfer::Next { position, offset }) => {
                    ensure!(
                        previous.is_none_or(|cursor| cursor < (position, offset)),
                        "transfer cursor did not advance"
                    );
                    previous = Some((position, offset));
                    let j = job.clone();
                    let c = self
                        .run(move |db, local| {
                            delivery::outgoing_chunk(db, local, &j, position, offset)
                        })
                        .await?;
                    request = Request::Chunk(c);
                }
                Reply::Transfer(Transfer::ReplacementNeedsReopen) => {
                    return self
                        .run(move |db, _| irl_attempts::record_blocked_replacement(db.conn(), &job))
                        .await;
                }
                Reply::Transfer(Transfer::Received { at }) => {
                    return self
                        .run(move |db, _| irl_attempts::record_staff_receipt(db.conn(), &job, at))
                        .await
                }
                _ => return Err(anyhow!("attempt delivery refused")),
            }
        }
    }
    async fn sync(&self, peer: PeerId, did: &str) -> Result<()> {
        let dest = did.to_owned();
        let jobs = self
            .run(move |db, local| {
                let mut jobs = vec![];
                for job in irl_attempts::pending(db.conn())? {
                    if job.learner_did != local {
                        continue;
                    }
                    let course: String = db.conn().query_row(
                        "SELECT course_id FROM irl_attempts WHERE id=?1",
                        [&job.attempt_id],
                        |r| r.get(0),
                    )?;
                    if delivery::require_inbox(db, &dest, &course).is_ok() {
                        jobs.push(job);
                    }
                }
                Ok(jobs)
            })
            .await?;
        for job in jobs {
            let _ = self.upload(peer, did, job).await;
        }
        let owner = did.to_owned();
        let replacements = self.run(move |db, learner| {
            let mut stmt = db.conn().prepare(
                "SELECT a.course_id, a.id, a.replacement_requested_at FROM irl_attempts a
                 JOIN courses c ON a.course_id=c.id WHERE NOT a.remote AND a.learner_did=?1
                 AND c.creator_did=?2 AND a.replacement_requested_at IS NOT NULL AND NOT a.replacement_ack",
            )?;
            let rows = stmt.query_map(rusqlite::params![learner, owner], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?))
            })?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
        }).await?;
        for (course, id, timestamp) in replacements {
            let request = Request::Replacement {
                course,
                id: id.clone(),
                at: timestamp.parse()?,
            };
            if matches!(self.exchange(peer, Some(did), request).await?.1, Reply::Ok) {
                self.run(move |db, learner| {
                    db.conn().execute(
                        "UPDATE irl_attempts SET replacement_ack=1 WHERE id=?1 AND learner_did=?2
                         AND replacement_requested_at=?3 AND NOT remote",
                        rusqlite::params![id, learner, timestamp],
                    )?;
                    Ok(())
                })
                .await?;
            }
        }
        let dest = did.to_owned();
        let feedback = self
            .run(move |db, local| delivery::feedback(db, local, &dest))
            .await?;
        for f in feedback {
            let id = f.id.clone();
            let version = f.version;
            let state = f.state.clone().unwrap_or_default();
            if matches!(
                self.exchange(peer, Some(did), Request::Feedback(f))
                    .await?
                    .1,
                Reply::Ok
            ) {
                let dest = did.to_owned();
                self.run(move |db, local| {
                    delivery::ack_feedback(db, local, &dest, &id, version, &state)
                })
                .await?;
            }
        }
        self.sync_staff(peer, did).await
    }
    pub async fn drive(self) {
        let mut tick = tokio::time::interval(Duration::from_secs(2));
        let mut next_discovery = tokio::time::Instant::now();
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tick.tick().await;
            let events = self
                .db
                .run_in_session("irl.notification-events", |db| {
                    let tx = db
                        .conn()
                        .unchecked_transaction()
                        .map_err(|e| e.to_string())?;
                    let rows = (|| -> Result<Vec<crate::notifications::Recorded>> {
                        let unread = tx.query_row(
                            "SELECT COUNT(*) FROM notifications WHERE read_at IS NULL",
                            [],
                            |r| r.get(0),
                        )?;
                        let mut stmt = tx.prepare(
                            "SELECT row_json FROM irl_notification_events ORDER BY rowid LIMIT 64",
                        )?;
                        let raw = stmt.query_map([], |r| r.get::<_, String>(0))?;
                        raw.map(|row| {
                            Ok(crate::notifications::Recorded {
                                row: serde_json::from_str(&row?)?,
                                unread,
                            })
                        })
                        .collect()
                    })()
                    .map_err(|e| e.to_string())?;
                    for row in &rows {
                        tx.execute(
                            "DELETE FROM irl_notification_events WHERE id=?1",
                            [&row.row.id],
                        )
                        .map_err(|e| e.to_string())?;
                    }
                    tx.commit().map_err(|e| e.to_string())?;
                    Ok(rows)
                })
                .await;
            if let Ok((rows, session)) = events {
                for recorded in rows {
                    if self
                        .events
                        .send(super::types::P2pEvent::ReviewNotification {
                            session: session.clone(),
                            recorded,
                        })
                        .await
                        .is_err()
                    {
                        return;
                    }
                }
            }
            if tokio::time::Instant::now() >= next_discovery {
                next_discovery = tokio::time::Instant::now() + Duration::from_secs(15);
                self.settle_councils().await;
                let active = self
                    .run(|db, _| {
                        Ok(db.conn().query_row(
                            "SELECT EXISTS(SELECT 1 FROM course_elements WHERE plugin_id=?1)
                                 OR EXISTS(SELECT 1 FROM councils WHERE state='following')",
                            [crate::domain::irl_review_config::IRL_REVIEW_PLUGIN_ID],
                            |row| row.get::<_, bool>(0),
                        )?)
                    })
                    .await;
                if matches!(active, Ok(true)) {
                    let (reply, _ack) = mpsc::channel(1);
                    if self
                        .tx
                        .send(SwarmCommand::DiscoverPeers { reply })
                        .await
                        .is_err()
                    {
                        break;
                    }
                }
            }
            let Ok(peers) = self.peers().await else { break };
            use futures::{stream, StreamExt};
            let client = &self;
            stream::iter(peers)
                .for_each_concurrent(4, |p| async move {
                    if let Ok(did) = client.identity(p).await {
                        let _ = client.sync(p, &did).await;
                        client.sync_councils(p, &did).await;
                    }
                })
                .await;
        }
    }
}
mod councils;
mod staff;

/// Existing learner profiles may already have frozen work when this protocol first
/// starts. Recover its original public terms from the learner's enrolled
/// release, including releases the author has since superseded.
pub(crate) async fn recover_pending_terms(
    db: InboundDatabase,
    content: Arc<crate::content_store::node::ContentNode>,
) -> Result<()> {
    let jobs = db
        .run_active("irl.pending-release-proofs", |db| {
            let mut stmt = db
                .conn()
                .prepare(
                    "SELECT DISTINCT a.id,a.course_document_cid,a.element_id FROM irl_attempts a
             JOIN irl_evidence_revisions r ON r.attempt_id=a.id
             WHERE NOT a.remote AND a.course_document_cid IS NOT NULL
             AND (a.published_config IS NULL OR NOT EXISTS (
                 SELECT 1 FROM irl_release_proofs proof WHERE proof.release=a.course_document_cid))
             AND r.receipt!='received_by_staff'",
                )
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map([], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                    ))
                })
                .map_err(|e| e.to_string())?;
            rows.collect::<rusqlite::Result<Vec<_>>>()
                .map_err(|e| e.to_string())
        })
        .await
        .map_err(|e| anyhow!(e))?;
    for (id, release, element) in jobs {
        let Ok(document) =
            crate::content_store::course::resolve_course_document(&content, &release).await
        else {
            continue;
        };
        let Some(config) = document
            .chapters
            .iter()
            .flat_map(|ch| &ch.elements)
            .find(|e| e.id == element)
            .and_then(|e| e.plugin_config_cid.as_ref())
        else {
            continue;
        };
        let Ok(bytes) =
            crate::content_store::content::get_bytes_bounded(&content, config, 2_000_000).await
        else {
            continue;
        };
        let raw = String::from_utf8(bytes)?;
        let proof = serde_json::to_string(&document)?;
        db.run("irl.recover-pending-terms", move |db| {
            let tx = db
                .conn()
                .unchecked_transaction()
                .map_err(|e| e.to_string())?;
            tx.execute(
                "INSERT OR IGNORE INTO irl_release_proofs VALUES(?1,?2)",
                rusqlite::params![release, proof],
            )
            .map_err(|e| e.to_string())?;
            tx.execute(
                "UPDATE irl_attempts SET published_config=?1
                 WHERE id=?2 AND course_document_cid=?3 AND published_config IS NULL",
                rusqlite::params![raw, id, release],
            )
            .map_err(|e| e.to_string())?;
            tx.commit().map_err(|e| e.to_string())
        })
        .await
        .map_err(|e| anyhow!(e))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::SigningKey;

    #[test]
    fn review_uses_a_stable_stream_and_signs_the_profile_network() {
        let signer = SigningKey::from_bytes(&[63; 32]);
        let (from, to) = (PeerId::random(), PeerId::random());
        let frame = Frame::sign(
            &crate::crypto::did::test_hybrid(&signer),
            from,
            to,
            uuid::Uuid::new_v4().to_string(),
            false,
            &Request::Hello,
        )
        .unwrap();
        let domain: serde_json::Value =
            serde_json::from_slice(&frame.signing_bytes(from, to, false).unwrap()).unwrap();
        let profile = crate::network_profile::embedded_preprod().unwrap();
        assert_eq!(
            domain[0],
            format!("{}/private-review/1.0", profile.protocol_namespace)
        );
        assert_eq!(domain[1], profile.network_id);
    }

    #[test]
    fn queue_retries_database_failures_and_denies_a_non_member() {
        let db = Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        let owner = crate::crypto::did::test_hybrid(&SigningKey::from_bytes(&[61; 32]));
        let owner_did = owner.short_did().clone();
        let other = crate::crypto::did::test_hybrid(&SigningKey::from_bytes(&[62; 32]));
        db.conn().execute("INSERT INTO courses(id,title,author_address,creator_did) VALUES('c','Course','addr',?1)", [owner_did.as_str()]).unwrap();
        db.conn()
            .execute(
                "INSERT OR REPLACE INTO app_settings(key,value) VALUES('identity.local_did',?1)",
                [owner_did.as_str()],
            )
            .unwrap();
        let (client, server) = (PeerId::random(), PeerId::random());
        let queue = |key| {
            let frame = Frame::sign(
                key,
                client,
                server,
                uuid::Uuid::new_v4().to_string(),
                false,
                &Request::Queue {
                    course: "c".into(),
                    cached: vec![],
                },
            )
            .unwrap();
            respond(&db, &owner, server, client, frame)
                .map(|r| serde_json::from_str::<Reply>(&r.body).unwrap())
        };
        assert!(matches!(queue(&other).unwrap(), Reply::Denied));
        assert!(matches!(queue(&owner).unwrap(), Reply::Queue { .. }));
        db.conn()
            .execute_batch("ALTER TABLE irl_evidence_revisions RENAME TO unavailable")
            .unwrap();
        assert!(queue(&owner).is_err());
        db.conn()
            .execute_batch("ALTER TABLE unavailable RENAME TO irl_evidence_revisions")
            .unwrap();
        assert!(matches!(queue(&owner).unwrap(), Reply::Queue { .. }));
    }
}
