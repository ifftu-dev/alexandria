use std::collections::HashSet;

use base64::Engine as _;
use rusqlite::OptionalExtension;
use tokio::sync::Mutex;

use crate::db::Database;
use crate::p2p::types::SignedGossipMessage;

use super::sync::{self, Sender};
use super::types::{
    ClassroomMessageEvent, ClassroomMessageInfo, ClassroomMessagePayload, ClassroomMetaEvent,
    ClassroomMetaTauriEvent,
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

fn classroom_role(db: &Database, classroom_id: &str, stake_address: &str) -> Option<String> {
    db.conn()
        .query_row(
            "SELECT role FROM classroom_members WHERE classroom_id = ?1 AND stake_address = ?2",
            rusqlite::params![classroom_id, stake_address],
            |row| row.get(0),
        )
        .optional()
        .ok()
        .flatten()
}

fn classroom_owner(db: &Database, classroom_id: &str) -> Option<String> {
    db.conn()
        .query_row(
            "SELECT owner_address FROM classrooms WHERE id = ?1",
            rusqlite::params![classroom_id],
            |row| row.get(0),
        )
        .optional()
        .ok()
        .flatten()
}

fn is_canonical_owner(owner_address: Option<&str>, stake_address: &str) -> bool {
    owner_address == Some(stake_address)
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
    sender: &Sender<'_>,
    local_address: Option<&str>,
) -> Result<Option<String>, String> {
    let owner_address = classroom_owner(db, &payload.classroom_id);
    let standing = sync::standing(db.conn(), &payload.classroom_id, sender);
    if !standing.member() {
        return Ok(None);
    }
    let local_is_member = local_address.is_some_and(|local| {
        is_canonical_owner(owner_address.as_deref(), local)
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
                "SELECT sender_address FROM classroom_messages \
                 WHERE id = ?1 AND classroom_id = ?2 AND channel_id = ?3 AND deleted = 0",
                rusqlite::params![payload.id, payload.classroom_id, payload.channel_id],
                |row| row.get::<_, String>(0),
            )
            .optional()
            .map_err(|error| error.to_string())?;
        if original_sender.as_deref() != Some(sender.address) && !standing.moderator() {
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
    let sender_name = member_name(db, &payload.classroom_id, sender.address);
    let inserted = db
        .conn()
        .execute(
            "INSERT OR IGNORE INTO classroom_messages \
             (id, channel_id, classroom_id, sender_address, sender_name, content, sent_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            rusqlite::params![
                payload.id,
                payload.channel_id,
                payload.classroom_id,
                sender.address,
                sender_name,
                payload.content,
                sent_at,
            ],
        )
        .map_err(|error| error.to_string())?;
    Ok((inserted == 1).then_some(sent_at))
}

fn member_name(db: &Database, classroom_id: &str, stake_address: &str) -> Option<String> {
    db.conn()
        .query_row(
            "SELECT display_name FROM classroom_members \
             WHERE classroom_id = ?1 AND stake_address = ?2",
            rusqlite::params![classroom_id, stake_address],
            |row| row.get::<_, Option<String>>(0),
        )
        .optional()
        .ok()
        .flatten()
        .flatten()
}

fn envelope_sender(signed_msg: &SignedGossipMessage) -> Sender<'_> {
    Sender {
        address: &signed_msg.stake_address,
        key: sync::key_hex(&signed_msg.public_key),
    }
}

fn local_address(db: &Database) -> Option<String> {
    db.conn()
        .query_row(
            "SELECT stake_address FROM local_identity WHERE id = 1",
            [],
            |row| row.get(0),
        )
        .ok()
}

/// Decode an incoming classroom text-channel payload. Runs before the
/// database job so the database thread only performs checks and writes.
pub fn decode_incoming_message(
    signed_msg: &SignedGossipMessage,
) -> Option<ClassroomMessagePayload> {
    serde_json::from_slice(&signed_msg.payload)
        .map_err(|e| log::debug!("[classroom] Invalid message payload: {e}"))
        .ok()
}

/// Apply an incoming gossip message on a classroom text channel topic.
///
/// Runs inside the inbound P2P database job. Validates membership and
/// persists the message; the returned event is emitted by the caller only
/// after the job has returned, so the UI never sees an uncommitted message.
pub fn apply_incoming_message(
    db: &Database,
    signed_msg: &SignedGossipMessage,
    payload: ClassroomMessagePayload,
) -> Option<ClassroomMessageEvent> {
    let local_address = local_address(db);
    let sender = envelope_sender(signed_msg);
    let sent_at = match apply_classroom_message(db, &payload, &sender, local_address.as_deref()) {
        Ok(Some(sent_at)) => sent_at,
        Ok(None) => return None,
        Err(error) => {
            log::error!("[classroom] Failed to apply message: {error}");
            return None;
        }
    };

    let sender_name = member_name(db, &payload.classroom_id, sender.address);
    Some(ClassroomMessageEvent {
        classroom_id: payload.classroom_id.clone(),
        channel_id: payload.channel_id.clone(),
        message: ClassroomMessageInfo {
            id: payload.id,
            channel_id: payload.channel_id,
            classroom_id: payload.classroom_id,
            sender_address: signed_msg.stake_address.clone(),
            sender_name,
            content: payload.content,
            sent_at,
        },
    })
}

/// Remove a member on this device after a verified leave or removal. When
/// the member is this device's own person, the whole copy goes.
fn remove_member(
    db: &Database,
    classroom_id: &str,
    stake_address: &str,
    local_address: Option<&str>,
    at: u64,
) -> Result<bool, String> {
    if local_address == Some(stake_address) {
        sync::drop_local_copy(db.conn(), classroom_id)?;
        return Ok(true);
    }
    let removed = db
        .conn()
        .execute(
            "DELETE FROM classroom_members WHERE classroom_id = ?1 AND stake_address = ?2",
            rusqlite::params![classroom_id, stake_address],
        )
        .map_err(|error| error.to_string())?;
    sync::record_member_event(db.conn(), classroom_id, stake_address, "removed", at)?;
    if removed == 1 {
        sync::bump_revision(db.conn(), classroom_id)?;
    }
    Ok(removed == 1)
}

fn apply_classroom_meta(
    db: &Database,
    event: &ClassroomMetaEvent,
    sender: &Sender<'_>,
    local_address: Option<&str>,
    at: u64,
) -> Result<bool, String> {
    let classroom_id = event.classroom_id().to_string();
    let conn = db.conn();
    let owner_address = classroom_owner(db, &classroom_id);
    let local_role = local_address.and_then(|local| classroom_role(db, &classroom_id, local));
    let local_is_owner =
        local_address.is_some_and(|local| is_canonical_owner(owner_address.as_deref(), local));
    let local_is_member = local_is_owner || local_role.is_some();
    let local_is_moderator = can_moderate(local_role.as_deref(), local_is_owner);
    let standing = sync::standing(conn, &classroom_id, sender);
    let is_local = |stake: &str| local_address == Some(stake);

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
            if code.as_deref() != Some(invite_code.as_str())
                || name.validate().is_err()
                || sync::check_document(did_document, &sender.key).is_err()
            {
                return Ok(false);
            }
            // Someone already in the classroom whose copy went missing.
            if standing.member() {
                if local_is_owner {
                    sync::queue(
                        conn,
                        classroom_id,
                        sender.address,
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
                     WHERE id = ?1 AND classroom_id = ?2 AND stake_address = ?3",
                    rusqlite::params![request_id, classroom_id, sender.address],
                    |row| row.get(0),
                )
                .optional()
                .map_err(|error| error.to_string())?;
            match existing.as_deref() {
                None => conn
                    .execute(
                        "INSERT OR IGNORE INTO classroom_join_requests \
                         (id, classroom_id, stake_address, display_name, username, message, \
                          signing_key, did_document, status, requested_at) \
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'pending', datetime('now'))",
                        rusqlite::params![
                            request_id,
                            classroom_id,
                            sender.address,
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
                        sync::queue(conn, classroom_id, sender.address, "denied", None)?;
                    }
                    Ok(false)
                }
                // Approved here but never admitted by the owner: ask again,
                // unless the person was removed since.
                Some("approved") => {
                    if sync::member_event(conn, classroom_id, sender.address)
                        .is_some_and(|(kind, _)| kind == "removed")
                    {
                        return Ok(false);
                    }
                    conn.execute(
                        "UPDATE classroom_join_requests SET status = 'pending', \
                           reviewed_by = NULL, reviewed_at = NULL, signing_key = ?4, \
                           did_document = ?5 \
                         WHERE id = ?1 AND classroom_id = ?2 AND stake_address = ?3",
                        rusqlite::params![
                            request_id,
                            classroom_id,
                            sender.address,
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
            stake_address,
            name,
            signing_key,
        } => {
            // A person's own device is admitted by the owner's copy.
            if !standing.moderator() || !local_is_member || is_local(stake_address) {
                return Ok(false);
            }
            if name.validate().is_err() || !sync::is_key_hex(signing_key) {
                return Ok(false);
            }
            if sync::member_event(conn, classroom_id, stake_address)
                .is_some_and(|(_, when)| when > at)
            {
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
                     (classroom_id, stake_address, display_name, username, signing_key, role, joined_at) \
                     VALUES (?1, ?2, ?3, ?4, ?5, 'member', datetime('now'))",
                    rusqlite::params![
                        classroom_id,
                        stake_address,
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
                     WHERE classroom_id = ?1 AND stake_address = ?2 AND status = 'pending'",
                    rusqlite::params![classroom_id, stake_address, sender.address],
                )
                .map_err(|error| error.to_string())?;
            sync::record_member_event(&tx, classroom_id, stake_address, "added", at)?;
            if local_is_owner && inserted == 1 {
                sync::bump_revision(&tx, classroom_id)?;
                let document: Option<String> = tx
                    .query_row(
                        "SELECT did_document FROM classroom_join_requests \
                         WHERE classroom_id = ?1 AND stake_address = ?2 AND signing_key = ?3 \
                           AND did_document IS NOT NULL \
                         ORDER BY requested_at DESC LIMIT 1",
                        rusqlite::params![classroom_id, stake_address, signing_key],
                        |row| row.get(0),
                    )
                    .optional()
                    .map_err(|error| error.to_string())?;
                if let Some(document) = document {
                    sync::queue(
                        &tx,
                        classroom_id,
                        stake_address,
                        "snapshot",
                        Some(&document),
                    )?;
                }
            }
            tx.commit().map_err(|error| error.to_string())?;
            Ok(inserted + reviewed > 0)
        }
        ClassroomMetaEvent::MemberDenied {
            classroom_id,
            stake_address,
        } => {
            // The requester's own device knows only the owner's key.
            if is_local(stake_address) {
                return conn
                    .execute(
                        "UPDATE classroom_joins SET status = 'denied' \
                         WHERE classroom_id = ?1 AND owner_key = ?2 AND status = 'pending'",
                        rusqlite::params![classroom_id, sender.key],
                    )
                    .map(|changed| changed == 1)
                    .map_err(|error| error.to_string());
            }
            if !standing.moderator() || !local_is_member {
                return Ok(false);
            }
            conn.execute(
                "UPDATE classroom_join_requests \
                 SET status = 'denied', reviewed_by = ?3, reviewed_at = datetime('now') \
                 WHERE classroom_id = ?1 AND stake_address = ?2 AND status = 'pending'",
                rusqlite::params![classroom_id, stake_address, sender.address],
            )
            .map(|changed| changed == 1)
            .map_err(|error| error.to_string())
        }
        ClassroomMetaEvent::MemberLeft {
            classroom_id,
            stake_address,
        } => {
            if sender.address != stake_address
                || standing.role.is_none()
                || is_canonical_owner(owner_address.as_deref(), stake_address)
                || !local_is_member
            {
                return Ok(false);
            }
            remove_member(db, classroom_id, stake_address, local_address, at)
        }
        ClassroomMetaEvent::MemberKicked {
            classroom_id,
            stake_address,
        } => {
            if !standing.moderator()
                || is_canonical_owner(owner_address.as_deref(), stake_address)
                || !local_is_member
            {
                return Ok(false);
            }
            remove_member(db, classroom_id, stake_address, local_address, at)
        }
        ClassroomMetaEvent::RoleChanged {
            classroom_id,
            stake_address,
            new_role,
        } => {
            if !standing.owner
                || !is_assignable_role(new_role)
                || is_canonical_owner(owner_address.as_deref(), stake_address)
                || !local_is_member
            {
                return Ok(false);
            }
            conn.execute(
                "UPDATE classroom_members SET role = ?3 \
                 WHERE classroom_id = ?1 AND stake_address = ?2",
                rusqlite::params![classroom_id, stake_address, new_role],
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
            if standing.role.is_some() {
                if sync::check_document(did_document, &sender.key).is_ok() {
                    sync::queue(
                        conn,
                        classroom_id,
                        sender.address,
                        "snapshot",
                        Some(did_document),
                    )?;
                }
            } else if sync::member_event(conn, classroom_id, sender.address)
                .is_some_and(|(kind, _)| kind == "removed")
            {
                sync::queue(conn, classroom_id, sender.address, "removed", None)?;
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
            if !is_local(recipient) {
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
            if !standing.member() || !local_is_member || sender.address != started_by {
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
            if started_by.as_deref() != Some(sender.address) && !standing.moderator() {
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
        ClassroomMetaEvent::KeyDistribution {
            classroom_id,
            stake_address,
            encrypted_group_key,
            key_version,
        } => {
            if !is_local(stake_address) {
                return Ok(false);
            }
            if !standing.moderator() {
                log::warn!(
                    "[classroom] ignoring KeyDistribution for {classroom_id} from non-moderator {}",
                    sender.address
                );
                return Ok(false);
            }
            let Ok(sealed_bytes) =
                base64::engine::general_purpose::STANDARD.decode(encrypted_group_key)
            else {
                log::warn!(
                    "[classroom] ignoring KeyDistribution for {classroom_id}: invalid base64"
                );
                return Ok(false);
            };
            if let Err(err) = crate::crypto::group_key::validate_sealed_group_key(&sealed_bytes) {
                log::warn!(
                    "[classroom] ignoring legacy or malformed KeyDistribution for {classroom_id}: {err}"
                );
                return Ok(false);
            }
            conn.execute(
                "INSERT INTO classroom_group_keys \
                 (classroom_id, group_key_enc, key_version, updated_at) \
                 VALUES (?1, ?2, ?3, datetime('now')) \
                 ON CONFLICT(classroom_id) DO UPDATE SET \
                   group_key_enc = excluded.group_key_enc, \
                   key_version = excluded.key_version, \
                   updated_at = datetime('now') \
                 WHERE excluded.key_version > classroom_group_keys.key_version",
                rusqlite::params![classroom_id, sealed_bytes, key_version],
            )
            .map(|changed| changed == 1)
            .map_err(|error| error.to_string())
        }
    }
}

/// Decode an incoming classroom meta payload before the database job.
pub fn decode_incoming_meta(signed_msg: &SignedGossipMessage) -> Option<ClassroomMetaEvent> {
    serde_json::from_slice(&signed_msg.payload)
        .map_err(|e| log::debug!("[classroom] Invalid meta payload: {e}"))
        .ok()
}

/// Apply an incoming gossip message on a classroom meta topic.
///
/// Runs inside the inbound P2P database job. Applies the membership/call
/// state change; the returned event is emitted by the caller only after the
/// job has returned.
pub fn apply_incoming_meta(
    db: &Database,
    signed_msg: &SignedGossipMessage,
    event: ClassroomMetaEvent,
) -> Option<ClassroomMetaTauriEvent> {
    let local_address = local_address(db);
    let sender = envelope_sender(signed_msg);
    match apply_classroom_meta(
        db,
        &event,
        &sender,
        local_address.as_deref(),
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
    fn key(address: &str) -> String {
        hex::encode(crate::crypto::hash::blake2b_256(address.as_bytes()))
    }

    fn who(address: &str) -> Sender<'_> {
        Sender {
            address,
            key: key(address),
        }
    }

    fn test_db() -> Database {
        let db = Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        db.conn()
            .execute(
                "INSERT INTO classrooms (id, name, owner_address, owner_key) \
                 VALUES ('classroom-1', 'Test', 'owner', ?1)",
                [key("owner")],
            )
            .unwrap();
        for (address, role) in [
            ("owner", "owner"),
            ("moderator", "moderator"),
            ("member-a", "member"),
            ("member-b", "member"),
        ] {
            db.conn()
                .execute(
                    "INSERT INTO classroom_members (classroom_id, stake_address, role, signing_key) \
                     VALUES ('classroom-1', ?1, ?2, ?3)",
                    rusqlite::params![address, role, key(address)],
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
            sender_name: None,
            sent_at: 1_700_000_000_000,
            is_delete,
            encrypted: false,
            key_version: 0,
        }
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
        let spoofed = ClassroomMetaEvent::CallStarted {
            classroom_id: "classroom-1".into(),
            call_id: "call-1".into(),
            ticket: "ticket".into(),
            started_by: "owner".into(),
        };
        assert!(!apply_classroom_meta(&db, &spoofed, &who("member-a"), Some("owner"), 0).unwrap());

        let started = ClassroomMetaEvent::CallStarted {
            classroom_id: "classroom-1".into(),
            call_id: "call-1".into(),
            ticket: "ticket".into(),
            started_by: "member-a".into(),
        };
        assert!(apply_classroom_meta(&db, &started, &who("member-a"), Some("owner"), 0).unwrap());

        let ended = ClassroomMetaEvent::CallEnded {
            classroom_id: "classroom-1".into(),
            call_id: "call-1".into(),
        };
        assert!(!apply_classroom_meta(&db, &ended, &who("member-b"), Some("owner"), 0).unwrap());
        assert!(apply_classroom_meta(&db, &ended, &who("moderator"), Some("owner"), 0).unwrap());
        let status: String = db
            .conn()
            .query_row(
                "SELECT status FROM classroom_calls WHERE id = 'call-1'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(status, "ended");
        assert!(!apply_classroom_meta(&db, &ended, &who("moderator"), Some("owner"), 0).unwrap());
    }

    #[test]
    fn incoming_approval_is_atomic_and_retryable() {
        let db = test_db();
        db.conn()
            .execute(
                "INSERT INTO classroom_join_requests (id, classroom_id, stake_address) \
                 VALUES ('request-1', 'classroom-1', 'learner')",
                [],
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
            stake_address: "learner".into(),
            name: crate::domain::people::NameSnapshot::sanitized(Some("Learner"), None),
            signing_key: key("learner"),
        };
        assert!(apply_classroom_meta(&db, &event, &who("owner"), Some("owner"), 0).is_err());
        let members: i64 = db
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM classroom_members WHERE stake_address = 'learner'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(members, 0);

        db.conn()
            .execute_batch("DROP TRIGGER fail_approval")
            .unwrap();
        assert!(apply_classroom_meta(&db, &event, &who("owner"), Some("owner"), 0).unwrap());
        assert!(!apply_classroom_meta(&db, &event, &who("owner"), Some("owner"), 0).unwrap());
    }

    #[test]
    fn incoming_group_key_replay_cannot_downgrade_the_version() {
        use base64::Engine as _;
        let db = test_db();
        let (member_id, member_sk) = crate::crypto::did::test_sealing_identity(51);
        let key_v2 = crate::crypto::group_key::generate_group_key();
        let sealed_v2 = crate::crypto::group_key::encrypt_key_for_identity(
            &key_v2,
            member_id.identity_keys(),
            b"classroom-1:2",
        )
        .unwrap();
        let sealed_v2_b64 = base64::engine::general_purpose::STANDARD.encode(&sealed_v2);

        let version_two = ClassroomMetaEvent::KeyDistribution {
            classroom_id: "classroom-1".into(),
            stake_address: "member-a".into(),
            encrypted_group_key: sealed_v2_b64,
            key_version: 2,
        };
        assert!(
            apply_classroom_meta(&db, &version_two, &who("moderator"), Some("member-a"), 0)
                .unwrap()
        );

        let key_v1 = crate::crypto::group_key::generate_group_key();
        let sealed_v1 = crate::crypto::group_key::encrypt_key_for_identity(
            &key_v1,
            member_id.identity_keys(),
            b"classroom-1:1",
        )
        .unwrap();
        let version_one = ClassroomMetaEvent::KeyDistribution {
            classroom_id: "classroom-1".into(),
            stake_address: "member-a".into(),
            encrypted_group_key: base64::engine::general_purpose::STANDARD.encode(&sealed_v1),
            key_version: 1,
        };
        assert!(
            !apply_classroom_meta(&db, &version_one, &who("moderator"), Some("member-a"), 0)
                .unwrap()
        );
        let (stored_sealed, version): (Vec<u8>, i64) = db
            .conn()
            .query_row(
                "SELECT group_key_enc, key_version FROM classroom_group_keys \
                 WHERE classroom_id = 'classroom-1'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(stored_sealed, sealed_v2);
        assert_eq!(version, 2);
        let recovered = crate::crypto::group_key::decrypt_key_from_member(
            &stored_sealed,
            &member_sk,
            b"classroom-1:2",
        )
        .unwrap();
        assert_eq!(recovered, key_v2);

        // Legacy 60-byte X25519 KeyDistribution must be rejected even at a higher version.
        let legacy_60 = crate::crypto::group_key::encrypt_message(&[3u8; 32], &key_v1).unwrap();
        let legacy_event = ClassroomMetaEvent::KeyDistribution {
            classroom_id: "classroom-1".into(),
            stake_address: "member-a".into(),
            encrypted_group_key: base64::engine::general_purpose::STANDARD.encode(&legacy_60),
            key_version: 3,
        };
        assert!(
            !apply_classroom_meta(&db, &legacy_event, &who("moderator"), Some("member-a"), 0)
                .unwrap()
        );
    }

    #[test]
    fn incoming_messages_bind_channels_and_ignore_conflicting_replays() {
        let db = test_db();
        let original = message("message-1", "channel-1", "original", false);
        assert!(
            apply_classroom_message(&db, &original, &who("member-a"), Some("owner"))
                .unwrap()
                .is_some()
        );

        let conflicting = message("message-1", "channel-1", "replacement", false);
        assert!(
            apply_classroom_message(&db, &conflicting, &who("member-a"), Some("owner"))
                .unwrap()
                .is_none()
        );
        let content: String = db
            .conn()
            .query_row(
                "SELECT content FROM classroom_messages WHERE id = 'message-1'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(content, "original");

        let wrong_channel = message("message-2", "missing-channel", "cross-scope", false);
        assert!(
            apply_classroom_message(&db, &wrong_channel, &who("member-a"), Some("owner"))
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn incoming_message_deletion_requires_sender_or_moderator() {
        let db = test_db();
        let original = message("message-1", "channel-1", "original", false);
        apply_classroom_message(&db, &original, &who("member-a"), Some("owner")).unwrap();
        let deletion = message("message-1", "channel-1", "", true);

        apply_classroom_message(&db, &deletion, &who("member-b"), Some("owner")).unwrap();
        let deleted: i64 = db
            .conn()
            .query_row(
                "SELECT deleted FROM classroom_messages WHERE id = 'message-1'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(deleted, 0);

        apply_classroom_message(&db, &deletion, &who("moderator"), Some("owner")).unwrap();
        let deleted: i64 = db
            .conn()
            .query_row(
                "SELECT deleted FROM classroom_messages WHERE id = 'message-1'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(deleted, 1);
    }

    #[test]
    fn incoming_message_rejects_unrepresentable_timestamps() {
        let db = test_db();
        let mut payload = message("message-1", "channel-1", "content", false);
        payload.sent_at = u64::MAX;
        assert!(apply_classroom_message(&db, &payload, &who("member-a"), Some("owner")).is_err());
        let messages: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM classroom_messages", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(messages, 0);
    }
}
