use std::collections::HashSet;

use base64::Engine as _;
use rusqlite::OptionalExtension;
use tokio::sync::Mutex;

use crate::db::Database;
use crate::p2p::types::SignedGossipMessage;

use super::keys;
use super::sync;
use super::types::{
    classroom_message_topic, classroom_meta_topic, recipient_tag, ClassroomMessageEvent,
    ClassroomMessageInfo, ClassroomMessagePayload, ClassroomMetaEvent, ClassroomMetaTauriEvent,
    MetaWire, NoticeOutcome, SealedPayload,
};

/// Tauri event carrying a committed incoming classroom text message.
pub const MESSAGE_EVENT: &str = "classroom:message";
/// Tauri event carrying a committed incoming classroom meta change.
pub const META_EVENT: &str = "classroom:meta";

/// Manages the set of classroom topics the local node is subscribed to.
///
/// Does not own any background tasks — it is a lightweight registry.
/// All media/call delegation is handled by `TutoringManager`.
pub struct ClassroomManager {
    subscriptions: Mutex<HashSet<String>>,
}

impl Default for ClassroomManager {
    fn default() -> Self {
        Self {
            subscriptions: Mutex::new(HashSet::new()),
        }
    }
}

impl ClassroomManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn mark_subscribed(&self, classroom_id: &str) {
        self.subscriptions
            .lock()
            .await
            .insert(classroom_id.to_string());
    }

    pub async fn mark_unsubscribed(&self, classroom_id: &str) {
        self.subscriptions.lock().await.remove(classroom_id);
    }

    pub async fn is_subscribed(&self, classroom_id: &str) -> bool {
        self.subscriptions.lock().await.contains(classroom_id)
    }

    /// The classrooms whose topics this device has joined.
    pub async fn subscribed(&self) -> Vec<String> {
        self.subscriptions.lock().await.iter().cloned().collect()
    }

    pub async fn clear_subscriptions(&self) {
        self.subscriptions.lock().await.clear();
    }
}

fn classroom_role(db: &Database, classroom_id: &str, did: &str) -> Option<String> {
    db.conn()
        .query_row(
            "SELECT role FROM classroom_members WHERE classroom_id = ?1 AND did = ?2",
            rusqlite::params![classroom_id, did],
            |row| row.get(0),
        )
        .optional()
        .ok()
        .flatten()
}

fn classroom_owner(db: &Database, classroom_id: &str) -> Option<String> {
    db.conn()
        .query_row(
            "SELECT owner_did FROM classrooms WHERE id = ?1",
            rusqlite::params![classroom_id],
            |row| row.get(0),
        )
        .optional()
        .ok()
        .flatten()
}

fn is_canonical_owner(owner_did: Option<&str>, did: &str) -> bool {
    owner_did == Some(did)
}

fn can_moderate(role: Option<&str>, canonical_owner: bool) -> bool {
    canonical_owner || role == Some("moderator")
}

fn is_assignable_role(role: &str) -> bool {
    matches!(role, "moderator" | "member")
}

fn apply_classroom_message(
    db: &Database,
    payload: &ClassroomMessagePayload,
    sender: &Sender,
    local_did: Option<&str>,
) -> Result<Option<(String, String)>, String> {
    let owner_did = classroom_owner(db, &payload.classroom_id);
    let standing = sync::standing(db.conn(), &payload.classroom_id, &sender.key);
    let Some(sender_did) = standing.did.clone().filter(|_| standing.member()) else {
        return Ok(None);
    };
    let local_is_member = local_did.is_some_and(|local| {
        is_canonical_owner(owner_did.as_deref(), local)
            || classroom_role(db, &payload.classroom_id, local).is_some()
    });
    if !local_is_member {
        return Ok(None);
    }

    let channel_exists = db
        .conn()
        .query_row(
            "SELECT 1 FROM classroom_channels WHERE id = ?1 AND classroom_id = ?2",
            rusqlite::params![payload.channel_id, payload.classroom_id],
            |_| Ok(()),
        )
        .optional()
        .map_err(|error| error.to_string())?
        .is_some();
    if !channel_exists {
        return Ok(None);
    }

    if payload.is_delete {
        let original_sender = db
            .conn()
            .query_row(
                "SELECT sender_did FROM classroom_messages \
                 WHERE id = ?1 AND classroom_id = ?2 AND channel_id = ?3 AND deleted = 0",
                rusqlite::params![payload.id, payload.classroom_id, payload.channel_id],
                |row| row.get::<_, String>(0),
            )
            .optional()
            .map_err(|error| error.to_string())?;
        if original_sender.as_deref() != Some(sender_did.as_str()) && !standing.moderator() {
            return Ok(None);
        }
        db.conn()
            .execute(
                "UPDATE classroom_messages SET deleted = 1 \
                 WHERE id = ?1 AND classroom_id = ?2 AND channel_id = ?3 AND deleted = 0",
                rusqlite::params![payload.id, payload.classroom_id, payload.channel_id],
            )
            .map_err(|error| error.to_string())?;
        return Ok(None);
    }

    if payload.content.trim().is_empty() || payload.content.len() > 4000 {
        return Ok(None);
    }
    let sent_at = i64::try_from(payload.sent_at)
        .ok()
        .and_then(chrono::DateTime::from_timestamp_millis)
        .map(|timestamp| timestamp.to_rfc3339())
        .ok_or_else(|| "classroom message timestamp is outside the supported range".to_string())?;
    // The sender's name comes from the classroom's member list, never from
    // the payload.
    let sender_name = member_name(db, &payload.classroom_id, &sender_did);
    let inserted = db
        .conn()
        .execute(
            "INSERT OR IGNORE INTO classroom_messages \
             (id, channel_id, classroom_id, sender_did, sender_name, content, sent_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            rusqlite::params![
                payload.id,
                payload.channel_id,
                payload.classroom_id,
                sender_did,
                sender_name,
                payload.content,
                sent_at,
            ],
        )
        .map_err(|error| error.to_string())?;
    Ok((inserted == 1).then_some((sender_did, sent_at)))
}

fn member_name(db: &Database, classroom_id: &str, did: &str) -> Option<String> {
    db.conn()
        .query_row(
            "SELECT display_name FROM classroom_members \
             WHERE classroom_id = ?1 AND did = ?2",
            rusqlite::params![classroom_id, did],
            |row| row.get::<_, Option<String>>(0),
        )
        .optional()
        .ok()
        .flatten()
        .flatten()
}

/// The signer of an inbound classroom event: only its envelope key counts.
struct Sender {
    /// Hex of the envelope's Ed25519 key.
    key: String,
}

fn envelope_sender(signed_msg: &SignedGossipMessage) -> Sender {
    Sender {
        key: sync::key_hex(&signed_msg.public_key),
    }
}

/// Decode an incoming classroom text-channel payload. Runs before the
/// database job so the database thread only decrypts, checks and writes.
/// Only an encrypted payload for the topic's own classroom is kept.
pub fn decode_incoming_message(signed_msg: &SignedGossipMessage) -> Option<SealedPayload> {
    let sealed: SealedPayload = serde_json::from_slice(&signed_msg.payload)
        .map_err(|e| log::debug!("[classroom] Invalid message payload: {e}"))
        .ok()?;
    (signed_msg.topic == classroom_message_topic(&sealed.classroom_id)).then_some(sealed)
}

/// Open an encrypted payload with the group key it was sent under. What the
/// signer may do is judged after it opens. A payload from a member under a
/// key newer than any this device holds means the owner moved the classroom
/// to a new key: ask for a fresh copy.
fn open_sealed(
    db: &Database,
    sealed: &SealedPayload,
    sender: &Sender,
    topic: keys::Topic,
) -> Option<Vec<u8>> {
    let conn = db.conn();
    match keys::open(conn, sealed, topic) {
        Ok(keys::Opened::Plain(plain)) => Some(plain),
        Ok(keys::Opened::Newer) => {
            if !sync::standing(conn, &sealed.classroom_id, &sender.key).member() {
                return None;
            }
            if let Err(error) = conn.execute(
                "UPDATE classrooms SET wanted_revision = MAX(wanted_revision, revision + 1) \
                 WHERE id = ?1",
                rusqlite::params![sealed.classroom_id],
            ) {
                log::debug!("[classroom] fresh copy not requested: {error}");
            }
            None
        }
        Ok(keys::Opened::Unreadable) => None,
        Err(error) => {
            log::debug!("[classroom] payload not opened: {error}");
            None
        }
    }
}

/// Apply an incoming gossip message on a classroom text channel topic.
///
/// Runs inside the inbound P2P database job. Decrypts, validates membership
/// and persists the message; the returned event is emitted by the caller
/// only after the job has returned, so the UI never sees an uncommitted
/// message.
pub fn apply_incoming_message(
    db: &Database,
    signed_msg: &SignedGossipMessage,
    sealed: SealedPayload,
) -> Option<ClassroomMessageEvent> {
    let sender = envelope_sender(signed_msg);
    let plain = open_sealed(db, &sealed, &sender, keys::Topic::Message)?;
    let payload: ClassroomMessagePayload = serde_json::from_slice(&plain)
        .map_err(|e| log::debug!("[classroom] Invalid message payload: {e}"))
        .ok()?;
    if payload.classroom_id != sealed.classroom_id {
        return None;
    }
    let local_did = sync::local_did(db.conn());
    let (sender_did, sent_at) =
        match apply_classroom_message(db, &payload, &sender, local_did.as_deref()) {
            Ok(Some(applied)) => applied,
            Ok(None) => return None,
            Err(error) => {
                log::error!("[classroom] Failed to apply message: {error}");
                return None;
            }
        };

    let sender_name = member_name(db, &payload.classroom_id, &sender_did);
    Some(ClassroomMessageEvent {
        classroom_id: payload.classroom_id.clone(),
        channel_id: payload.channel_id.clone(),
        message: ClassroomMessageInfo {
            id: payload.id,
            channel_id: payload.channel_id,
            classroom_id: payload.classroom_id,
            sender_did,
            sender_name,
            content: payload.content,
            sent_at,
        },
    })
}

/// Remove a member on this device after a verified leave or removal. When
/// the member is this device's own person, the whole copy goes. On the
/// owner's device the classroom moves to a new group key.
fn remove_member(
    db: &Database,
    classroom_id: &str,
    did: &str,
    local_did: Option<&str>,
    at: u64,
) -> Result<bool, String> {
    if local_did == Some(did) {
        sync::drop_local_copy(db.conn(), classroom_id)?;
        return Ok(true);
    }
    let tx =
        rusqlite::Transaction::new_unchecked(db.conn(), rusqlite::TransactionBehavior::Immediate)
            .map_err(|error| error.to_string())?;
    let removed = tx
        .execute(
            "DELETE FROM classroom_members WHERE classroom_id = ?1 AND did = ?2",
            rusqlite::params![classroom_id, did],
        )
        .map_err(|error| error.to_string())?;
    sync::record_member_event(&tx, classroom_id, did, "removed", at)?;
    if removed == 1 {
        sync::bump_revision(&tx, classroom_id)?;
        keys::rotate(&tx, classroom_id)?;
    }
    tx.commit().map_err(|error| error.to_string())?;
    Ok(removed == 1)
}

fn apply_classroom_meta(
    db: &Database,
    event: &ClassroomMetaEvent,
    sender: &Sender,
    local_did: Option<&str>,
    at: u64,
) -> Result<bool, String> {
    let classroom_id = event.classroom_id().to_string();
    let conn = db.conn();
    let owner_did = classroom_owner(db, &classroom_id);
    let local_role = local_did.and_then(|local| classroom_role(db, &classroom_id, local));
    let local_is_owner =
        local_did.is_some_and(|local| is_canonical_owner(owner_did.as_deref(), local));
    let local_is_member = local_is_owner || local_role.is_some();
    let local_is_moderator = can_moderate(local_role.as_deref(), local_is_owner);
    let standing = sync::standing(conn, &classroom_id, &sender.key);
    let sender_did = standing.did.as_deref();
    let is_local = |did: &str| local_did == Some(did);
    let addressed_here = |recipient: &str| {
        local_did.is_some_and(|local| *recipient == recipient_tag(&classroom_id, local))
    };

    match event {
        ClassroomMetaEvent::JoinRequest {
            classroom_id,
            request_id,
            name,
            message: request_message,
            invite_code,
            did_document,
        } => {
            if !local_is_moderator {
                return Ok(false);
            }
            let code: Option<String> = conn
                .query_row(
                    "SELECT invite_code FROM classrooms WHERE id = ?1",
                    rusqlite::params![classroom_id],
                    |row| row.get(0),
                )
                .map_err(|error| error.to_string())?;
            if code.as_deref() != Some(invite_code.as_str()) || name.validate().is_err() {
                return Ok(false);
            }
            // The requester is the DID their document names, and that
            // document must belong to the key that signed the request.
            let Ok((_, requester)) = sync::check_document(did_document, &sender.key) else {
                return Ok(false);
            };
            // Someone already in the classroom whose copy went missing.
            if standing.member() {
                if local_is_owner && sender_did == Some(requester.as_str()) {
                    keep_member_document(conn, classroom_id, &requester, did_document)?;
                    sync::queue(
                        conn,
                        classroom_id,
                        &requester,
                        "snapshot",
                        Some(did_document),
                    )?;
                }
                return Ok(false);
            }
            let message = request_message
                .as_deref()
                .map(|m| m.chars().take(500).collect::<String>());
            let existing: Option<String> = conn
                .query_row(
                    "SELECT status FROM classroom_join_requests \
                     WHERE id = ?1 AND classroom_id = ?2 AND did = ?3",
                    rusqlite::params![request_id, classroom_id, requester],
                    |row| row.get(0),
                )
                .optional()
                .map_err(|error| error.to_string())?;
            match existing.as_deref() {
                None => conn
                    .execute(
                        "INSERT OR IGNORE INTO classroom_join_requests \
                         (id, classroom_id, did, display_name, username, message, \
                          signing_key, did_document, status, requested_at) \
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'pending', datetime('now'))",
                        rusqlite::params![
                            request_id,
                            classroom_id,
                            requester,
                            name.display_name,
                            name.username,
                            message,
                            sender.key,
                            did_document,
                        ],
                    )
                    .map(|changed| changed == 1)
                    .map_err(|error| error.to_string()),
                Some("denied") => {
                    if local_is_owner {
                        sync::queue(conn, classroom_id, &requester, "denied", None)?;
                    }
                    Ok(false)
                }
                // Approved here but never admitted by the owner: ask again,
                // unless the person was removed since.
                Some("approved") => {
                    if sync::member_event(conn, classroom_id, &requester)
                        .is_some_and(|(kind, _)| kind == "removed")
                    {
                        return Ok(false);
                    }
                    conn.execute(
                        "UPDATE classroom_join_requests SET status = 'pending', \
                           reviewed_by = NULL, reviewed_at = NULL, signing_key = ?4, \
                           did_document = ?5 \
                         WHERE id = ?1 AND classroom_id = ?2 AND did = ?3",
                        rusqlite::params![
                            request_id,
                            classroom_id,
                            requester,
                            sender.key,
                            did_document
                        ],
                    )
                    .map(|changed| changed == 1)
                    .map_err(|error| error.to_string())
                }
                _ => Ok(false),
            }
        }
        ClassroomMetaEvent::MemberApproved {
            classroom_id,
            did,
            name,
            signing_key,
        } => {
            // A person's own device is admitted by the owner's copy.
            if !standing.moderator() || !local_is_member || is_local(did) {
                return Ok(false);
            }
            if name.validate().is_err()
                || !sync::is_key_hex(signing_key)
                || !crate::crypto::did::is_short_peer_did_4(did)
            {
                return Ok(false);
            }
            if sync::member_event(conn, classroom_id, did).is_some_and(|(_, when)| when > at) {
                return Ok(false);
            }
            let tx = rusqlite::Transaction::new_unchecked(
                conn,
                rusqlite::TransactionBehavior::Immediate,
            )
            .map_err(|error| error.to_string())?;
            let inserted = tx
                .execute(
                    "INSERT OR IGNORE INTO classroom_members \
                     (classroom_id, did, display_name, username, signing_key, role, joined_at) \
                     VALUES (?1, ?2, ?3, ?4, ?5, 'member', datetime('now'))",
                    rusqlite::params![
                        classroom_id,
                        did,
                        name.display_name,
                        name.username,
                        signing_key,
                    ],
                )
                .map_err(|error| error.to_string())?;
            let reviewed = tx
                .execute(
                    "UPDATE classroom_join_requests \
                     SET status = 'approved', reviewed_by = ?3, reviewed_at = datetime('now') \
                     WHERE classroom_id = ?1 AND did = ?2 AND status = 'pending'",
                    rusqlite::params![classroom_id, did, sender_did],
                )
                .map_err(|error| error.to_string())?;
            sync::record_member_event(&tx, classroom_id, did, "added", at)?;
            if local_is_owner && inserted == 1 {
                sync::bump_revision(&tx, classroom_id)?;
                let document: Option<String> = tx
                    .query_row(
                        "SELECT did_document FROM classroom_join_requests \
                         WHERE classroom_id = ?1 AND did = ?2 AND signing_key = ?3 \
                           AND did_document IS NOT NULL \
                         ORDER BY requested_at DESC LIMIT 1",
                        rusqlite::params![classroom_id, did, signing_key],
                        |row| row.get(0),
                    )
                    .optional()
                    .map_err(|error| error.to_string())?;
                let document = document.filter(|document| {
                    sync::check_document(document, signing_key)
                        .is_ok_and(|(_, named)| named == *did)
                });
                if let Some(document) = document {
                    keep_member_document(&tx, classroom_id, did, &document)?;
                    sync::queue(&tx, classroom_id, did, "snapshot", Some(&document))?;
                }
            }
            tx.commit().map_err(|error| error.to_string())?;
            Ok(inserted + reviewed > 0)
        }
        ClassroomMetaEvent::MemberDenied { classroom_id, did } => {
            if !standing.moderator() || !local_is_member {
                return Ok(false);
            }
            conn.execute(
                "UPDATE classroom_join_requests \
                 SET status = 'denied', reviewed_by = ?3, reviewed_at = datetime('now') \
                 WHERE classroom_id = ?1 AND did = ?2 AND status = 'pending'",
                rusqlite::params![classroom_id, did, sender_did],
            )
            .map(|changed| changed == 1)
            .map_err(|error| error.to_string())
        }
        ClassroomMetaEvent::Notice {
            classroom_id,
            recipient,
            outcome,
        } => {
            // Only the owner's key the invite or the copy committed to.
            if !addressed_here(recipient) {
                return Ok(false);
            }
            let Some((owner_key, _)) = sync::expected_owner(conn, classroom_id) else {
                return Ok(false);
            };
            if sender.key != owner_key {
                return Ok(false);
            }
            match outcome {
                NoticeOutcome::Denied => conn
                    .execute(
                        "UPDATE classroom_joins SET status = 'denied' \
                         WHERE classroom_id = ?1 AND owner_key = ?2 AND status = 'pending'",
                        rusqlite::params![classroom_id, sender.key],
                    )
                    .map(|changed| changed == 1)
                    .map_err(|error| error.to_string()),
                NoticeOutcome::Removed => {
                    if !local_is_member || local_is_owner {
                        return Ok(false);
                    }
                    sync::drop_local_copy(conn, classroom_id)?;
                    Ok(true)
                }
            }
        }
        ClassroomMetaEvent::MemberLeft { classroom_id, did } => {
            if sender_did != Some(did.as_str())
                || standing.role.is_none()
                || is_canonical_owner(owner_did.as_deref(), did)
                || !local_is_member
            {
                return Ok(false);
            }
            remove_member(db, classroom_id, did, local_did, at)
        }
        ClassroomMetaEvent::MemberKicked { classroom_id, did } => {
            if !standing.moderator()
                || is_canonical_owner(owner_did.as_deref(), did)
                || !local_is_member
            {
                return Ok(false);
            }
            remove_member(db, classroom_id, did, local_did, at)
        }
        ClassroomMetaEvent::RoleChanged {
            classroom_id,
            did,
            new_role,
        } => {
            if !standing.owner
                || !is_assignable_role(new_role)
                || is_canonical_owner(owner_did.as_deref(), did)
                || !local_is_member
            {
                return Ok(false);
            }
            conn.execute(
                "UPDATE classroom_members SET role = ?3 \
                 WHERE classroom_id = ?1 AND did = ?2",
                rusqlite::params![classroom_id, did, new_role],
            )
            .map(|changed| changed == 1)
            .map_err(|error| error.to_string())
        }
        ClassroomMetaEvent::ChannelCreated {
            classroom_id,
            channel_id,
            name,
            description,
            channel_type,
            position,
        } => {
            let valid = !name.trim().is_empty()
                && name.chars().count() <= 100
                && *channel_id == crate::crypto::hash::entity_id(&[classroom_id, name])
                && matches!(channel_type.as_str(), "text" | "announcement");
            if !standing.moderator() || !local_is_member || !valid {
                return Ok(false);
            }
            let inserted = conn
                .execute(
                    "INSERT OR IGNORE INTO classroom_channels \
                     (id, classroom_id, name, description, channel_type, position) \
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    rusqlite::params![
                        channel_id,
                        classroom_id,
                        name,
                        description,
                        channel_type,
                        position
                    ],
                )
                .map_err(|error| error.to_string())?;
            if inserted == 1 {
                sync::bump_revision(conn, classroom_id)?;
            }
            Ok(inserted == 1)
        }
        ClassroomMetaEvent::ChannelDeleted {
            classroom_id,
            channel_id,
        } => {
            if !standing.owner || !local_is_member {
                return Ok(false);
            }
            conn.execute(
                "DELETE FROM classroom_channels WHERE id = ?1 AND classroom_id = ?2",
                rusqlite::params![channel_id, classroom_id],
            )
            .map(|changed| changed == 1)
            .map_err(|error| error.to_string())
        }
        ClassroomMetaEvent::Revision {
            classroom_id,
            revision,
        } => {
            if !standing.owner || !local_is_member || local_is_owner {
                return Ok(false);
            }
            let revision = i64::try_from(*revision).map_err(|_| "revision out of range")?;
            conn.execute(
                "UPDATE classrooms SET wanted_revision = MAX(wanted_revision, ?2) WHERE id = ?1",
                rusqlite::params![classroom_id, revision],
            )
            .map_err(|error| error.to_string())?;
            Ok(false)
        }
        ClassroomMetaEvent::SyncRequest {
            classroom_id,
            did_document,
        } => {
            if !local_is_owner {
                return Ok(false);
            }
            let Ok((_, requester)) = sync::check_document(did_document, &sender.key) else {
                return Ok(false);
            };
            if standing.role.is_some() && sender_did == Some(requester.as_str()) {
                keep_member_document(conn, classroom_id, &requester, did_document)?;
                sync::queue(
                    conn,
                    classroom_id,
                    &requester,
                    "snapshot",
                    Some(did_document),
                )?;
            } else if standing.did.is_none()
                && sync::member_event(conn, classroom_id, &requester)
                    .is_some_and(|(kind, _)| kind == "removed")
            {
                sync::queue(conn, classroom_id, &requester, "removed", None)?;
            }
            Ok(false)
        }
        ClassroomMetaEvent::Snapshot {
            classroom_id,
            recipient,
            revision,
            nonce,
            sealed,
        } => {
            if !addressed_here(recipient) {
                return Ok(false);
            }
            let Some((owner_key, expected_nonce)) = sync::expected_owner(conn, classroom_id) else {
                return Ok(false);
            };
            if sender.key != owner_key
                || *nonce != expected_nonce
                || sync::classroom_id_for(&owner_key, nonce) != *classroom_id
            {
                return Ok(false);
            }
            let Ok(sealed) = base64::engine::general_purpose::STANDARD.decode(sealed) else {
                return Ok(false);
            };
            sync::receive_snapshot(conn, classroom_id, *revision, &sealed)?;
            Ok(false)
        }
        ClassroomMetaEvent::CallStarted {
            classroom_id,
            call_id,
            ticket,
            started_by,
        } => {
            if !standing.member() || !local_is_member || sender_did != Some(started_by.as_str()) {
                return Ok(false);
            }
            if crate::tutoring::safety::check(conn, ticket).is_err() {
                return Ok(false);
            }
            conn.execute(
                "INSERT OR IGNORE INTO classroom_calls \
                 (id, classroom_id, title, ticket, started_by, status, started_at) \
                 VALUES (?1, ?2, 'Voice Call', ?3, ?4, 'active', datetime('now'))",
                rusqlite::params![call_id, classroom_id, ticket, started_by],
            )
            .map(|changed| changed == 1)
            .map_err(|error| error.to_string())
        }
        ClassroomMetaEvent::CallEnded {
            classroom_id,
            call_id,
        } => {
            if !standing.member() || !local_is_member {
                return Ok(false);
            }
            let started_by = conn
                .query_row(
                    "SELECT started_by FROM classroom_calls \
                     WHERE id = ?1 AND classroom_id = ?2 AND status = 'active'",
                    rusqlite::params![call_id, classroom_id],
                    |row| row.get::<_, String>(0),
                )
                .optional()
                .map_err(|error| error.to_string())?;
            if started_by.as_deref() != sender_did && !standing.moderator() {
                return Ok(false);
            }
            conn.execute(
                "UPDATE classroom_calls SET status = 'ended', ended_at = datetime('now') \
                 WHERE id = ?1 AND classroom_id = ?2 AND status = 'active'",
                rusqlite::params![call_id, classroom_id],
            )
            .map(|changed| changed == 1)
            .map_err(|error| error.to_string())
        }
        // Kept by the presence store, which announces its own changes; the
        // classroom itself does not change.
        ClassroomMetaEvent::OnlineStatus { status, .. } => {
            let (true, true, Some(sender)) = (standing.member(), local_is_member, sender_did)
            else {
                return Ok(false);
            };
            if let Err(refused) = crate::presence::store::receive(
                conn,
                sender,
                status,
                chrono::Utc::now().timestamp(),
            ) {
                log::debug!("[classroom] online status not kept: {refused:?}");
            }
            Ok(false)
        }
    }
}

/// On the owner's device: keep the identity document a member last proved
/// their key with, so a new group key can be sealed to them.
fn keep_member_document(
    conn: &rusqlite::Connection,
    classroom_id: &str,
    did: &str,
    did_document: &str,
) -> Result<(), String> {
    conn.execute(
        "UPDATE classroom_members SET did_document = ?3 WHERE classroom_id = ?1 AND did = ?2",
        rusqlite::params![classroom_id, did, did_document],
    )
    .map(drop)
    .map_err(|error| error.to_string())
}

/// Decode an incoming classroom meta payload before the database job. An
/// encrypted payload is kept for the job to open; a plain one only when it
/// is an event that travels open. Either must name the topic's classroom.
pub fn decode_incoming_meta(signed_msg: &SignedGossipMessage) -> Option<MetaWire> {
    let wire = match serde_json::from_slice::<SealedPayload>(&signed_msg.payload) {
        Ok(sealed) => MetaWire::Sealed(sealed),
        Err(_) => {
            let event: ClassroomMetaEvent = serde_json::from_slice(&signed_msg.payload)
                .map_err(|e| log::debug!("[classroom] Invalid meta payload: {e}"))
                .ok()?;
            if !event.travels_open() {
                log::debug!(
                    "[classroom] dropped {} sent without the group key",
                    event.event_type()
                );
                return None;
            }
            MetaWire::Open(event)
        }
    };
    let classroom_id = match &wire {
        MetaWire::Sealed(sealed) => sealed.classroom_id.as_str(),
        MetaWire::Open(event) => event.classroom_id(),
    };
    (signed_msg.topic == classroom_meta_topic(classroom_id)).then_some(wire)
}

/// Apply an incoming gossip message on a classroom meta topic.
///
/// Runs inside the inbound P2P database job. Opens an encrypted event and
/// applies the membership/call state change; the returned event is emitted
/// by the caller only after the job has returned.
pub fn apply_incoming_meta(
    db: &Database,
    signed_msg: &SignedGossipMessage,
    wire: MetaWire,
) -> Option<ClassroomMetaTauriEvent> {
    let sender = envelope_sender(signed_msg);
    let event = match wire {
        MetaWire::Open(event) => event,
        MetaWire::Sealed(sealed) => {
            let plain = open_sealed(db, &sealed, &sender, keys::Topic::Meta)?;
            let event: ClassroomMetaEvent = serde_json::from_slice(&plain)
                .map_err(|e| log::debug!("[classroom] Invalid meta payload: {e}"))
                .ok()?;
            if event.travels_open() || event.classroom_id() != sealed.classroom_id {
                return None;
            }
            event
        }
    };
    let local_did = sync::local_did(db.conn());
    match apply_classroom_meta(
        db,
        &event,
        &sender,
        local_did.as_deref(),
        signed_msg.timestamp,
    ) {
        Ok(true) => {}
        Ok(false) => return None,
        Err(error) => {
            log::error!("[classroom] Failed to apply meta event: {error}");
            return None;
        }
    }

    let classroom_id = event.classroom_id().to_string();
    let event_type = event.event_type().to_string();
    let data = serde_json::to_value(&event).unwrap_or(serde_json::Value::Null);

    Some(ClassroomMetaTauriEvent {
        classroom_id,
        event_type,
        data,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The key each test person signs with.
    fn key(name: &str) -> String {
        hex::encode(signing_key(name).verifying_key().as_bytes())
    }

    fn signing_key(name: &str) -> ed25519_dalek::SigningKey {
        ed25519_dalek::SigningKey::from_bytes(&crate::crypto::hash::blake2b_256(name.as_bytes()))
    }

    /// The DID each test person is known by.
    fn did(name: &str) -> String {
        crate::crypto::did::test_did(&signing_key(name)).0
    }

    fn who(name: &str) -> Sender {
        Sender { key: key(name) }
    }

    fn test_db() -> Database {
        let db = Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        db.conn()
            .execute(
                "INSERT INTO classrooms (id, name, owner_did, owner_key) \
                 VALUES ('classroom-1', 'Test', ?1, ?2)",
                [did("owner"), key("owner")],
            )
            .unwrap();
        for (name, role) in [
            ("owner", "owner"),
            ("moderator", "moderator"),
            ("member-a", "member"),
            ("member-b", "member"),
        ] {
            db.conn()
                .execute(
                    "INSERT INTO classroom_members (classroom_id, did, role, signing_key) \
                     VALUES ('classroom-1', ?1, ?2, ?3)",
                    rusqlite::params![did(name), role, key(name)],
                )
                .unwrap();
        }
        db.conn()
            .execute(
                "INSERT INTO classroom_channels (id, classroom_id, name) \
                 VALUES ('channel-1', 'classroom-1', 'general')",
                [],
            )
            .unwrap();
        keys::create_first(db.conn(), "classroom-1").unwrap();
        db
    }

    fn message(
        id: &str,
        channel_id: &str,
        content: &str,
        is_delete: bool,
    ) -> ClassroomMessagePayload {
        ClassroomMessagePayload {
            id: id.into(),
            classroom_id: "classroom-1".into(),
            channel_id: channel_id.into(),
            content: content.into(),
            sent_at: 1_700_000_000_000,
            is_delete,
        }
    }

    fn envelope(from: &str, topic: String, payload: Vec<u8>) -> SignedGossipMessage {
        crate::p2p::signing::sign_gossip_message(&topic, payload, &signing_key(from), "")
    }

    #[test]
    fn only_the_canonical_owner_or_a_moderator_can_moderate() {
        assert!(can_moderate(Some("member"), true));
        assert!(can_moderate(Some("moderator"), false));
        assert!(!can_moderate(Some("owner"), false));
        assert!(!can_moderate(Some("member"), false));
        assert!(!can_moderate(None, false));
    }

    #[test]
    fn generic_role_events_cannot_assign_owner() {
        assert!(is_assignable_role("member"));
        assert!(is_assignable_role("moderator"));
        assert!(!is_assignable_role("owner"));
        assert!(!is_assignable_role("administrator"));
    }

    #[test]
    fn incoming_call_events_bind_the_starter_and_ender() {
        let db = test_db();
        let owner = did("owner");
        let local = Some(owner.as_str());
        let spoofed = ClassroomMetaEvent::CallStarted {
            classroom_id: "classroom-1".into(),
            call_id: "call-1".into(),
            ticket: "ticket".into(),
            started_by: did("owner"),
        };
        assert!(!apply_classroom_meta(&db, &spoofed, &who("member-a"), local, 0).unwrap());

        let started = ClassroomMetaEvent::CallStarted {
            classroom_id: "classroom-1".into(),
            call_id: "call-1".into(),
            ticket: "ticket".into(),
            started_by: did("member-a"),
        };
        assert!(apply_classroom_meta(&db, &started, &who("member-a"), local, 0).unwrap());

        let ended = ClassroomMetaEvent::CallEnded {
            classroom_id: "classroom-1".into(),
            call_id: "call-1".into(),
        };
        assert!(!apply_classroom_meta(&db, &ended, &who("member-b"), local, 0).unwrap());
        assert!(apply_classroom_meta(&db, &ended, &who("moderator"), local, 0).unwrap());
        let status: String = db
            .conn()
            .query_row(
                "SELECT status FROM classroom_calls WHERE id = 'call-1'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(status, "ended");
        assert!(!apply_classroom_meta(&db, &ended, &who("moderator"), local, 0).unwrap());
    }

    #[test]
    fn incoming_approval_is_atomic_and_retryable() {
        let db = test_db();
        let learner = did("learner");
        let owner = did("owner");
        db.conn()
            .execute(
                "INSERT INTO classroom_join_requests (id, classroom_id, did) \
                 VALUES ('request-1', 'classroom-1', ?1)",
                [&learner],
            )
            .unwrap();
        db.conn()
            .execute_batch(
                "CREATE TEMP TRIGGER fail_approval BEFORE UPDATE ON classroom_join_requests \
                 BEGIN SELECT RAISE(ABORT, 'injected approval failure'); END;",
            )
            .unwrap();
        let event = ClassroomMetaEvent::MemberApproved {
            classroom_id: "classroom-1".into(),
            did: learner.clone(),
            name: crate::domain::people::NameSnapshot::sanitized(Some("Learner"), None),
            signing_key: key("learner"),
        };
        assert!(apply_classroom_meta(&db, &event, &who("owner"), Some(&owner), 0).is_err());
        let members: i64 = db
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM classroom_members WHERE did = ?1",
                [&learner],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(members, 0);

        db.conn()
            .execute_batch("DROP TRIGGER fail_approval")
            .unwrap();
        assert!(apply_classroom_meta(&db, &event, &who("owner"), Some(&owner), 0).unwrap());
        assert!(!apply_classroom_meta(&db, &event, &who("owner"), Some(&owner), 0).unwrap());
    }

    #[test]
    fn incoming_messages_bind_channels_and_ignore_conflicting_replays() {
        let db = test_db();
        let owner = did("owner");
        let local = Some(owner.as_str());
        let original = message("message-1", "channel-1", "original", false);
        assert!(
            apply_classroom_message(&db, &original, &who("member-a"), local)
                .unwrap()
                .is_some()
        );

        let conflicting = message("message-1", "channel-1", "replacement", false);
        assert!(
            apply_classroom_message(&db, &conflicting, &who("member-a"), local)
                .unwrap()
                .is_none()
        );
        let (content, sender): (String, String) = db
            .conn()
            .query_row(
                "SELECT content, sender_did FROM classroom_messages WHERE id = 'message-1'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(content, "original");
        assert_eq!(sender, did("member-a"));

        let wrong_channel = message("message-2", "missing-channel", "cross-scope", false);
        assert!(
            apply_classroom_message(&db, &wrong_channel, &who("member-a"), local)
                .unwrap()
                .is_none()
        );
        let stranger = message("message-3", "channel-1", "hello", false);
        assert!(
            apply_classroom_message(&db, &stranger, &who("stranger"), local)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn incoming_message_deletion_requires_sender_or_moderator() {
        let db = test_db();
        let owner = did("owner");
        let local = Some(owner.as_str());
        let original = message("message-1", "channel-1", "original", false);
        apply_classroom_message(&db, &original, &who("member-a"), local).unwrap();
        let deletion = message("message-1", "channel-1", "", true);
        let deleted = |db: &Database| -> i64 {
            db.conn()
                .query_row(
                    "SELECT deleted FROM classroom_messages WHERE id = 'message-1'",
                    [],
                    |row| row.get(0),
                )
                .unwrap()
        };

        apply_classroom_message(&db, &deletion, &who("member-b"), local).unwrap();
        assert_eq!(deleted(&db), 0);
        apply_classroom_message(&db, &deletion, &who("moderator"), local).unwrap();
        assert_eq!(deleted(&db), 1);
    }

    #[test]
    fn incoming_message_rejects_unrepresentable_timestamps() {
        let db = test_db();
        let owner = did("owner");
        let mut payload = message("message-1", "channel-1", "content", false);
        payload.sent_at = u64::MAX;
        assert!(apply_classroom_message(&db, &payload, &who("member-a"), Some(&owner)).is_err());
        let messages: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM classroom_messages", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(messages, 0);
    }

    #[test]
    fn encrypted_messages_arrive_and_plain_ones_are_dropped() {
        let db = test_db();
        crate::settings::SettingsStore::set(
            db.conn(),
            crate::settings::registry::keys::IDENTITY_LOCAL_DID,
            did("owner"),
        )
        .unwrap();
        let payload = message("message-1", "channel-1", "hello", false);
        let topic = classroom_message_topic("classroom-1");

        let plain = envelope(
            "member-a",
            topic.clone(),
            serde_json::to_vec(&payload).unwrap(),
        );
        assert!(decode_incoming_message(&plain).is_none());

        let wire = keys::message_wire(db.conn(), &payload).unwrap();
        // The same bytes on another classroom's topic are refused.
        let elsewhere = envelope(
            "member-a",
            classroom_message_topic("classroom-2"),
            wire.clone(),
        );
        assert!(decode_incoming_message(&elsewhere).is_none());

        let sealed = envelope("member-a", topic, wire);
        let decoded = decode_incoming_message(&sealed).expect("an encrypted payload");
        let event = apply_incoming_message(&db, &sealed, decoded).expect("applied");
        assert_eq!(event.message.content, "hello");
        assert_eq!(event.message.sender_did, did("member-a"));
    }

    #[test]
    fn members_only_events_sent_without_the_group_key_are_dropped() {
        let topic = classroom_meta_topic("classroom-1");
        let plain = ClassroomMetaEvent::MemberKicked {
            classroom_id: "classroom-1".into(),
            did: did("member-b"),
        };
        let message = envelope("owner", topic.clone(), serde_json::to_vec(&plain).unwrap());
        assert!(decode_incoming_meta(&message).is_none());

        let open = ClassroomMetaEvent::JoinRequest {
            classroom_id: "classroom-1".into(),
            request_id: "r".into(),
            name: Default::default(),
            message: None,
            invite_code: "code".into(),
            did_document: String::new(),
        };
        let message = envelope("stranger", topic, serde_json::to_vec(&open).unwrap());
        assert!(matches!(
            decode_incoming_meta(&message),
            Some(MetaWire::Open(_))
        ));
    }

    #[test]
    fn a_newer_group_key_from_a_member_asks_for_a_fresh_copy() {
        let db = test_db();
        let topic = classroom_meta_topic("classroom-1");
        let wanted = |db: &Database| -> i64 {
            db.conn()
                .query_row(
                    "SELECT wanted_revision FROM classrooms WHERE id = 'classroom-1'",
                    [],
                    |row| row.get(0),
                )
                .unwrap()
        };
        let newer = SealedPayload {
            classroom_id: "classroom-1".into(),
            key_version: 2,
            sealed: "AAAA".into(),
        };
        let payload = serde_json::to_vec(&newer).unwrap();

        let from_stranger = envelope("stranger", topic.clone(), payload.clone());
        let wire = decode_incoming_meta(&from_stranger).unwrap();
        assert!(apply_incoming_meta(&db, &from_stranger, wire).is_none());
        assert_eq!(wanted(&db), 0);

        let from_member = envelope("member-a", topic, payload);
        let wire = decode_incoming_meta(&from_member).unwrap();
        assert!(apply_incoming_meta(&db, &from_member, wire).is_none());
        assert_eq!(wanted(&db), 1);
    }
}
