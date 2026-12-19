//! Classroom sync between members' devices.
//!
//! The owner's device holds the classroom. Everyone else holds a copy the
//! owner sealed to them, so a member's device can list the classroom, name
//! its owner and moderators, count its members and show their own role.
//!
//! - **Identity.** A classroom id commits to the owner's signing key and a
//!   random nonce ([`classroom_id_for`]), and an invite carries both, so a
//!   device that has never seen the classroom knows whose key may speak for
//!   it. Each member row pins the key that member signs classroom traffic
//!   with; an event counts only when its envelope key matches the pin
//!   ([`standing`]).
//! - **Joining.** The requester's device keeps its own request in
//!   `classroom_joins` and re-sends it until the owner admits or turns it
//!   down. The request carries the requester's `did:peer:4` document.
//! - **Copies.** The owner seals a [`ClassroomSnapshot`] to one member's
//!   `#key-xwing` at a time, in reply to that member's request, so nobody
//!   else can read it. A member applies a copy only if it is newer than the
//!   one it holds, and a membership change it saw after the owner made the
//!   copy is not undone by it.
//! - **Staying current.** Every change on the owner's device raises the
//!   classroom's revision; the owner announces the new revision and members
//!   holding an older copy ask for the current one.
//! - **Leaving.** A member who leaves or is removed drops the classroom from
//!   their device. A device that missed its removal learns of it when it
//!   next asks the owner for a copy.
//!
//! The sync task ([`run`]) holds the keys: it opens received copies, sends
//! queued ones and paces requests. Inbound gossip only records what arrived.

use std::collections::HashMap;

use base64::Engine as _;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use alexandria_verify::did::{Did, IdentityPublicKeys};

use crate::crypto::hash::entity_id;
use crate::crypto::seal;
use crate::domain::people::NameSnapshot;

use super::types::ClassroomMetaEvent;

/// Domain separation for sealed classroom copies.
const SNAPSHOT_SEAL_DOMAIN: &[u8] = b"alexandria-classroom-snapshot-v1";

/// Prefix of a shareable classroom invite.
pub const INVITE_PREFIX: &str = "alexandria-classroom:";

/// Seconds between re-sends of this device's own pending join request.
const JOIN_RESEND_SECS: u64 = 120;
/// Seconds between requests for a newer copy of one classroom.
const SYNC_REQUEST_SECS: u64 = 60;
/// Seconds between the owner's repeat announcements of an unchanged
/// classroom, so members who were offline learn they are behind.
const ANNOUNCE_SECS: u64 = 300;
/// Events the sync task publishes per tick. Peers rate-limit each other at
/// about one message every three seconds.
const EVENTS_PER_PLAN: usize = 2;

/// The id of a classroom owned by `owner_key` (hex Ed25519) with `nonce`.
pub fn classroom_id_for(owner_key: &str, nonce: &str) -> String {
    entity_id(&["alexandria-classroom-v1", owner_key, nonce])
}

/// Lowercase hex of a raw public key.
pub fn key_hex(bytes: &[u8]) -> String {
    hex::encode(bytes)
}

/// True for a lowercase hex Ed25519 key.
pub fn is_key_hex(key: &str) -> bool {
    key.len() == 64
        && key
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

/// Current unix time in seconds.
pub fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

// ── Invites ────────────────────────────────────────────────────────

/// What an invite tells a device that has never seen the classroom.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Invite {
    pub v: u8,
    /// Hex Ed25519 key of the owner.
    pub owner_key: String,
    pub nonce: String,
    pub code: String,
    pub name: String,
}

impl Invite {
    pub fn classroom_id(&self) -> String {
        classroom_id_for(&self.owner_key, &self.nonce)
    }

    pub fn encode(&self) -> String {
        let json = serde_json::to_vec(self).unwrap_or_default();
        format!(
            "{INVITE_PREFIX}{}",
            base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(json)
        )
    }

    pub fn decode(raw: &str) -> Result<Self, String> {
        let body = raw
            .trim()
            .strip_prefix(INVITE_PREFIX)
            .ok_or("this is not a classroom invite")?;
        if body.len() > 2048 {
            return Err("this is not a classroom invite".into());
        }
        let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(body)
            .map_err(|_| "this is not a classroom invite")?;
        let invite: Invite =
            serde_json::from_slice(&bytes).map_err(|_| "this is not a classroom invite")?;
        let valid = invite.v == 1
            && is_key_hex(&invite.owner_key)
            && (16..=64).contains(&invite.nonce.len())
            && (4..=64).contains(&invite.code.len())
            && invite.name.chars().count() <= 64
            && !invite.name.chars().any(char::is_control);
        if !valid {
            return Err("this is not a classroom invite".into());
        }
        Ok(invite)
    }
}

/// The invite for a classroom this device holds, when it has one.
pub fn invite_for(
    owner_key: Option<&str>,
    nonce: Option<&str>,
    code: Option<&str>,
    name: &str,
) -> Option<String> {
    Some(
        Invite {
            v: 1,
            owner_key: owner_key?.to_owned(),
            nonce: nonce?.to_owned(),
            code: code?.to_owned(),
            name: name.chars().take(64).collect(),
        }
        .encode(),
    )
}

// ── Who is speaking ────────────────────────────────────────────────

/// The signer of an inbound classroom event.
#[derive(Debug, Clone)]
pub struct Sender<'a> {
    pub address: &'a str,
    /// Hex of the envelope's Ed25519 key.
    pub key: String,
}

/// What a signer may do in one classroom, judged by the key pinned for
/// them. An address without its pinned key has no standing.
#[derive(Debug, Clone, Default)]
pub struct Standing {
    pub owner: bool,
    pub role: Option<String>,
}

impl Standing {
    pub fn member(&self) -> bool {
        self.owner || self.role.is_some()
    }

    pub fn moderator(&self) -> bool {
        self.owner || self.role.as_deref() == Some("moderator")
    }
}

pub fn standing(conn: &Connection, classroom_id: &str, sender: &Sender<'_>) -> Standing {
    let owner = conn
        .query_row(
            "SELECT 1 FROM classrooms WHERE id = ?1 AND owner_address = ?2 AND owner_key = ?3",
            params![classroom_id, sender.address, sender.key],
            |_| Ok(()),
        )
        .optional()
        .ok()
        .flatten()
        .is_some();
    let role = conn
        .query_row(
            "SELECT role FROM classroom_members \
             WHERE classroom_id = ?1 AND stake_address = ?2 AND signing_key = ?3",
            params![classroom_id, sender.address, sender.key],
            |row| row.get::<_, String>(0),
        )
        .optional()
        .ok()
        .flatten()
        // A stored 'owner' label grants nothing beyond membership.
        .map(|role| {
            if role == "owner" {
                "member".into()
            } else {
                role
            }
        });
    Standing { owner, role }
}

/// Check a `did:peer:4` document a signer attached: it must decode and its
/// `#key-ed25519` must be the key that signed the envelope.
pub fn check_document(did_document: &str, signer_key: &str) -> Result<IdentityPublicKeys, String> {
    if did_document.len() > 16 * 1024 {
        return Err("identity document too large".into());
    }
    let identity = IdentityPublicKeys::from_long_did(&Did(did_document.to_owned()))
        .map_err(|e| format!("invalid identity document: {e}"))?;
    if key_hex(identity.ed25519.as_bytes()) != signer_key {
        return Err("identity document does not match the signer".into());
    }
    Ok(identity)
}

// ── Owner-side bookkeeping ─────────────────────────────────────────

/// True when this device owns the classroom.
pub fn local_owns(conn: &Connection, classroom_id: &str) -> bool {
    conn.query_row(
        "SELECT 1 FROM classrooms c JOIN local_identity li ON li.id = 1 \
         WHERE c.id = ?1 AND c.owner_address = li.stake_address",
        params![classroom_id],
        |_| Ok(()),
    )
    .optional()
    .ok()
    .flatten()
    .is_some()
}

/// Raise the classroom's revision after a change on the owner's device.
/// A no-op on any other device.
pub fn bump_revision(conn: &Connection, classroom_id: &str) -> Result<(), String> {
    conn.execute(
        "UPDATE classrooms SET \
           revision = MAX(revision + 1, CAST(strftime('%s','now') AS INTEGER) * 1000), \
           updated_at = datetime('now') \
         WHERE id = ?1 AND owner_address = (SELECT stake_address FROM local_identity WHERE id = 1)",
        params![classroom_id],
    )
    .map(drop)
    .map_err(|e| e.to_string())
}

/// Record a verified membership change, keeping only the newest per person.
pub fn record_member_event(
    conn: &Connection,
    classroom_id: &str,
    stake_address: &str,
    kind: &str,
    at: u64,
) -> Result<(), String> {
    conn.execute(
        "INSERT INTO classroom_member_events (classroom_id, stake_address, kind, at) \
         VALUES (?1, ?2, ?3, ?4) \
         ON CONFLICT(classroom_id, stake_address) DO UPDATE SET kind = excluded.kind, at = excluded.at \
         WHERE excluded.at >= classroom_member_events.at",
        params![classroom_id, stake_address, kind, at as i64],
    )
    .map(drop)
    .map_err(|e| e.to_string())
}

/// The newest membership change recorded for a person, as `(kind, at)`.
pub fn member_event(
    conn: &Connection,
    classroom_id: &str,
    stake_address: &str,
) -> Option<(String, u64)> {
    conn.query_row(
        "SELECT kind, at FROM classroom_member_events WHERE classroom_id = ?1 AND stake_address = ?2",
        params![classroom_id, stake_address],
        |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?)),
    )
    .optional()
    .ok()
    .flatten()
    .map(|(kind, at)| (kind, u64::try_from(at).unwrap_or(0)))
}

/// Queue something for the owner's device to send to one person.
pub fn queue(
    conn: &Connection,
    classroom_id: &str,
    recipient: &str,
    kind: &str,
    did_document: Option<&str>,
) -> Result<(), String> {
    conn.execute(
        "INSERT INTO classroom_outbox (classroom_id, recipient, kind, did_document) \
         VALUES (?1, ?2, ?3, ?4) \
         ON CONFLICT(classroom_id, recipient, kind) DO UPDATE SET \
           did_document = COALESCE(excluded.did_document, classroom_outbox.did_document)",
        params![classroom_id, recipient, kind, did_document],
    )
    .map(drop)
    .map_err(|e| e.to_string())
}

/// Forget this device's copy of a classroom: the member left or was removed.
pub fn drop_local_copy(conn: &Connection, classroom_id: &str) -> Result<(), String> {
    conn.execute(
        "DELETE FROM classroom_messages WHERE classroom_id = ?1",
        params![classroom_id],
    )
    .map_err(|e| e.to_string())?;
    conn.execute(
        "DELETE FROM classrooms WHERE id = ?1",
        params![classroom_id],
    )
    .map_err(|e| e.to_string())?;
    for table in ["classroom_joins", "classroom_inbox", "classroom_group_keys"] {
        conn.execute(
            &format!("DELETE FROM {table} WHERE classroom_id = ?1"),
            params![classroom_id],
        )
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}

// ── Copies ─────────────────────────────────────────────────────────

/// The classroom as its owner holds it, sealed to one member.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClassroomSnapshot {
    pub classroom_id: String,
    pub recipient: String,
    pub revision: u64,
    /// Owner's clock when the copy was made (unix seconds).
    pub issued_at: u64,
    pub owner_address: String,
    pub name: String,
    pub description: Option<String>,
    pub icon_emoji: Option<String>,
    pub status: String,
    pub invite_code: Option<String>,
    pub members: Vec<SnapshotMember>,
    pub channels: Vec<SnapshotChannel>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SnapshotMember {
    pub stake_address: String,
    pub role: String,
    #[serde(default)]
    pub name: NameSnapshot,
    pub signing_key: String,
    pub joined_at: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SnapshotChannel {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    pub channel_type: String,
    pub position: i64,
}

fn snapshot_aad(classroom_id: &str, recipient: &str, revision: u64) -> Vec<u8> {
    format!("{classroom_id}\n{recipient}\n{revision}").into_bytes()
}

/// Build the owner's current copy of a classroom for `recipient`.
pub fn build_snapshot(
    conn: &Connection,
    classroom_id: &str,
    recipient: &str,
) -> Result<ClassroomSnapshot, String> {
    let (owner_address, name, description, icon_emoji, status, invite_code, revision) = conn
        .query_row(
            "SELECT owner_address, name, description, icon_emoji, status, invite_code, revision \
             FROM classrooms WHERE id = ?1",
            params![classroom_id],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, Option<String>>(2)?,
                    row.get::<_, Option<String>>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, Option<String>>(5)?,
                    row.get::<_, i64>(6)?,
                ))
            },
        )
        .map_err(|e| e.to_string())?;
    let mut stmt = conn
        .prepare(
            "SELECT stake_address, \
                    CASE WHEN stake_address = ?2 THEN 'owner' \
                         WHEN role = 'owner' THEN 'member' ELSE role END, \
                    display_name, username, signing_key, joined_at \
             FROM classroom_members WHERE classroom_id = ?1 AND signing_key IS NOT NULL \
             ORDER BY joined_at, stake_address",
        )
        .map_err(|e| e.to_string())?;
    let members = stmt
        .query_map(params![classroom_id, owner_address], |row| {
            Ok(SnapshotMember {
                stake_address: row.get(0)?,
                role: row.get(1)?,
                name: NameSnapshot::sanitized(
                    row.get::<_, Option<String>>(2)?.as_deref(),
                    row.get::<_, Option<String>>(3)?.as_deref(),
                ),
                signing_key: row.get(4)?,
                joined_at: row.get(5)?,
            })
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    let mut stmt = conn
        .prepare(
            "SELECT id, name, description, channel_type, position FROM classroom_channels \
             WHERE classroom_id = ?1 ORDER BY position, name",
        )
        .map_err(|e| e.to_string())?;
    let channels = stmt
        .query_map(params![classroom_id], |row| {
            Ok(SnapshotChannel {
                id: row.get(0)?,
                name: row.get(1)?,
                description: row.get(2)?,
                channel_type: row.get(3)?,
                position: row.get(4)?,
            })
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    Ok(ClassroomSnapshot {
        classroom_id: classroom_id.to_owned(),
        recipient: recipient.to_owned(),
        revision: u64::try_from(revision).unwrap_or(0),
        issued_at: now_secs(),
        owner_address,
        name,
        description,
        icon_emoji,
        status,
        invite_code,
        members,
        channels,
    })
}

/// Seal the owner's current copy to a member, checking that the document
/// belongs to the key pinned for them.
pub fn seal_snapshot(
    conn: &Connection,
    classroom_id: &str,
    recipient: &str,
    did_document: &str,
) -> Result<ClassroomMetaEvent, String> {
    let pinned: String = conn
        .query_row(
            "SELECT signing_key FROM classroom_members \
             WHERE classroom_id = ?1 AND stake_address = ?2 AND signing_key IS NOT NULL",
            params![classroom_id, recipient],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?
        .ok_or("recipient is not a member")?;
    let identity = check_document(did_document, &pinned)?;
    let nonce: String = conn
        .query_row(
            "SELECT id_nonce FROM classrooms WHERE id = ?1 AND id_nonce IS NOT NULL",
            params![classroom_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?
        .ok_or("this classroom cannot be shared")?;
    let snapshot = build_snapshot(conn, classroom_id, recipient)?;
    let key = seal::encapsulation_key_from_identity(&identity).map_err(|e| e.to_string())?;
    let sealed = seal::seal_json(
        &key,
        SNAPSHOT_SEAL_DOMAIN,
        &snapshot_aad(classroom_id, recipient, snapshot.revision),
        &snapshot,
    )
    .map_err(|e| e.to_string())?;
    Ok(ClassroomMetaEvent::Snapshot {
        classroom_id: classroom_id.to_owned(),
        recipient: recipient.to_owned(),
        revision: snapshot.revision,
        nonce,
        sealed: base64::engine::general_purpose::STANDARD.encode(sealed),
    })
}

/// The owner key and nonce this device expects for a classroom: from its
/// copy, or from its own pending request.
pub fn expected_owner(conn: &Connection, classroom_id: &str) -> Option<(String, String)> {
    conn.query_row(
        "SELECT owner_key, id_nonce FROM classrooms \
         WHERE id = ?1 AND owner_key IS NOT NULL AND id_nonce IS NOT NULL \
         UNION ALL SELECT owner_key, nonce FROM classroom_joins WHERE classroom_id = ?1 \
         LIMIT 1",
        params![classroom_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )
    .optional()
    .ok()
    .flatten()
}

/// Keep a sealed copy that arrived for this device until the sync task
/// opens it. Returns whether it was newer than what was held.
pub fn receive_snapshot(
    conn: &Connection,
    classroom_id: &str,
    revision: u64,
    sealed: &[u8],
) -> Result<bool, String> {
    let held: i64 = conn
        .query_row(
            "SELECT revision FROM classrooms WHERE id = ?1",
            params![classroom_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?
        .unwrap_or(-1);
    let revision = i64::try_from(revision).map_err(|_| "revision out of range")?;
    if revision <= held {
        return Ok(false);
    }
    conn.execute(
        "INSERT INTO classroom_inbox (classroom_id, revision, sealed) VALUES (?1, ?2, ?3) \
         ON CONFLICT(classroom_id) DO UPDATE SET revision = excluded.revision, \
           sealed = excluded.sealed, received_at = datetime('now') \
         WHERE excluded.revision > classroom_inbox.revision",
        params![classroom_id, revision, sealed],
    )
    .map(|changed| changed == 1)
    .map_err(|e| e.to_string())
}

/// What applying a copy did on this device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Applied {
    /// The copy was stale or did not concern this device.
    Unchanged,
    /// The classroom is now on this device, or up to date.
    Updated,
    /// The copy no longer lists this device's person: the copy is gone.
    Removed,
}

/// Apply an opened copy from the owner whose key and nonce the classroom
/// id commits to.
pub fn apply_snapshot(
    conn: &Connection,
    snapshot: &ClassroomSnapshot,
    owner_key: &str,
    nonce: &str,
    local_address: &str,
) -> Result<Applied, String> {
    if snapshot.classroom_id != classroom_id_for(owner_key, nonce)
        || snapshot.recipient != local_address
    {
        return Err("copy does not belong to this classroom".into());
    }
    validate_snapshot(snapshot)?;
    if !snapshot
        .members
        .iter()
        .any(|m| m.role == "owner" && m.signing_key == owner_key)
    {
        return Err("copy names a different owner".into());
    }
    let classroom_id = snapshot.classroom_id.as_str();
    let held: Option<i64> = conn
        .query_row(
            "SELECT revision FROM classrooms WHERE id = ?1",
            params![classroom_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    let revision = i64::try_from(snapshot.revision).map_err(|_| "revision out of range")?;
    if held.is_some_and(|held| revision <= held) {
        return Ok(Applied::Unchanged);
    }

    let tx = rusqlite::Transaction::new_unchecked(conn, rusqlite::TransactionBehavior::Immediate)
        .map_err(|e| e.to_string())?;
    if !snapshot
        .members
        .iter()
        .any(|m| m.stake_address == local_address)
    {
        if held.is_some() {
            drop_local_copy(&tx, classroom_id)?;
        }
        tx.execute(
            "DELETE FROM classroom_inbox WHERE classroom_id = ?1",
            params![classroom_id],
        )
        .map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())?;
        return Ok(if held.is_some() {
            Applied::Removed
        } else {
            Applied::Unchanged
        });
    }

    tx.execute(
        "INSERT INTO classrooms \
           (id, name, description, icon_emoji, owner_address, owner_key, id_nonce, invite_code, \
            status, revision, wanted_revision, updated_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?10, datetime('now')) \
         ON CONFLICT(id) DO UPDATE SET name = excluded.name, description = excluded.description, \
           icon_emoji = excluded.icon_emoji, owner_address = excluded.owner_address, \
           owner_key = excluded.owner_key, id_nonce = excluded.id_nonce, \
           invite_code = excluded.invite_code, status = excluded.status, \
           revision = excluded.revision, \
           wanted_revision = MAX(classrooms.wanted_revision, excluded.revision), \
           updated_at = datetime('now')",
        params![
            classroom_id,
            snapshot.name,
            snapshot.description,
            snapshot.icon_emoji,
            snapshot.owner_address,
            owner_key,
            nonce,
            snapshot.invite_code,
            snapshot.status,
            revision,
        ],
    )
    .map_err(|e| e.to_string())?;

    // Membership: the owner's copy wins unless this device saw a later change.
    let newer_here = |stake: &str| {
        member_event(&tx, classroom_id, stake).filter(|(_, at)| *at > snapshot.issued_at)
    };
    let listed: std::collections::HashSet<&str> = snapshot
        .members
        .iter()
        .map(|m| m.stake_address.as_str())
        .collect();
    for member in &snapshot.members {
        if matches!(newer_here(&member.stake_address), Some((kind, _)) if kind == "removed")
            && member.stake_address != local_address
        {
            continue;
        }
        tx.execute(
            "INSERT INTO classroom_members \
               (classroom_id, stake_address, role, display_name, username, signing_key, joined_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7) \
             ON CONFLICT(classroom_id, stake_address) DO UPDATE SET role = excluded.role, \
               display_name = excluded.display_name, username = excluded.username, \
               signing_key = excluded.signing_key, joined_at = excluded.joined_at",
            params![
                classroom_id,
                member.stake_address,
                member.role,
                member.name.display_name,
                member.name.username,
                member.signing_key,
                member.joined_at,
            ],
        )
        .map_err(|e| e.to_string())?;
    }
    let held_members: Vec<String> = {
        let mut stmt = tx
            .prepare("SELECT stake_address FROM classroom_members WHERE classroom_id = ?1")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![classroom_id], |row| row.get(0))
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        rows
    };
    for stake in held_members {
        if listed.contains(stake.as_str())
            || matches!(newer_here(&stake), Some((kind, _)) if kind == "added")
        {
            continue;
        }
        tx.execute(
            "DELETE FROM classroom_members WHERE classroom_id = ?1 AND stake_address = ?2",
            params![classroom_id, stake],
        )
        .map_err(|e| e.to_string())?;
    }

    // Channels are added and updated here; only the owner's explicit
    // deletion removes one.
    for channel in &snapshot.channels {
        tx.execute(
            "INSERT INTO classroom_channels (id, classroom_id, name, description, channel_type, position) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6) \
             ON CONFLICT(id) DO UPDATE SET description = excluded.description, \
               channel_type = excluded.channel_type, position = excluded.position",
            params![
                channel.id,
                classroom_id,
                channel.name,
                channel.description,
                channel.channel_type,
                channel.position,
            ],
        )
        .map_err(|e| e.to_string())?;
    }
    tx.execute(
        "DELETE FROM classroom_joins WHERE classroom_id = ?1",
        params![classroom_id],
    )
    .map_err(|e| e.to_string())?;
    tx.commit().map_err(|e| e.to_string())?;
    Ok(Applied::Updated)
}

fn validate_snapshot(snapshot: &ClassroomSnapshot) -> Result<(), String> {
    let bad = |what: &str| Err(format!("invalid classroom copy: {what}"));
    if snapshot.name.trim().is_empty() || snapshot.name.chars().count() > 200 {
        return bad("name");
    }
    if !matches!(snapshot.status.as_str(), "active" | "archived") {
        return bad("status");
    }
    if snapshot.members.len() > 1000 || snapshot.channels.len() > 200 {
        return bad("size");
    }
    let owners = snapshot
        .members
        .iter()
        .filter(|m| m.role == "owner")
        .collect::<Vec<_>>();
    if owners.len() != 1 || owners[0].stake_address != snapshot.owner_address {
        return bad("owner");
    }
    for member in &snapshot.members {
        if !matches!(member.role.as_str(), "owner" | "moderator" | "member")
            || !is_key_hex(&member.signing_key)
            || member.name.validate().is_err()
        {
            return bad("member");
        }
    }
    for channel in &snapshot.channels {
        if channel.id != entity_id(&[&snapshot.classroom_id, &channel.name])
            || !matches!(channel.channel_type.as_str(), "text" | "announcement")
        {
            return bad("channel");
        }
    }
    Ok(())
}

// ── The sync task's keys and plan ──────────────────────────────────

/// The keys the sync task works with, from the unlocked wallet.
pub struct LocalKeys {
    pub stake_address: String,
    /// Hex Ed25519 key this device signs classroom traffic with.
    pub signing_key: String,
    /// Long-form `did:peer:4`, attached to requests.
    pub did_document: String,
    pub xwing: x_wing::DecapsulationKey,
}

impl LocalKeys {
    pub fn from_wallet(wallet: &crate::crypto::wallet::Wallet) -> Self {
        Self {
            stake_address: wallet.stake_address.clone(),
            signing_key: key_hex(wallet.signing_key.verifying_key().as_bytes()),
            did_document: wallet.did_long.as_str().to_owned(),
            xwing: (*wallet.sealing_xwing_key).clone(),
        }
    }
}

/// Open and apply every sealed copy waiting on this device. Returns the
/// classrooms that changed.
pub fn process_inbox(
    conn: &Connection,
    keys: &LocalKeys,
) -> Result<Vec<(String, Applied)>, String> {
    let waiting: Vec<(String, i64, Vec<u8>)> = {
        let mut stmt = conn
            .prepare("SELECT classroom_id, revision, sealed FROM classroom_inbox")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        rows
    };
    let mut changed = Vec::new();
    for (classroom_id, revision, sealed) in waiting {
        let outcome = (|| {
            let (owner_key, nonce) =
                expected_owner(conn, &classroom_id).ok_or("no owner known for this classroom")?;
            let revision = u64::try_from(revision).map_err(|_| "revision out of range")?;
            let snapshot: ClassroomSnapshot = seal::open_json(
                &keys.xwing,
                SNAPSHOT_SEAL_DOMAIN,
                &snapshot_aad(&classroom_id, &keys.stake_address, revision),
                &sealed,
            )
            .map_err(|e| e.to_string())?;
            if snapshot.revision != revision || snapshot.classroom_id != classroom_id {
                return Err("copy does not match its envelope".to_string());
            }
            apply_snapshot(conn, &snapshot, &owner_key, &nonce, &keys.stake_address)
        })();
        conn.execute(
            "DELETE FROM classroom_inbox WHERE classroom_id = ?1 AND revision = ?2",
            params![classroom_id, revision],
        )
        .map_err(|e| e.to_string())?;
        match outcome {
            Ok(Applied::Unchanged) => {}
            Ok(applied) => changed.push((classroom_id, applied)),
            Err(error) => log::debug!("[classroom] copy for {classroom_id} not applied: {error}"),
        }
    }
    Ok(changed)
}

/// When this device last sent each kind of request, so requests are paced.
/// Lives only as long as the sync task: a restart asks again at once.
#[derive(Debug, Default)]
pub struct Pacing {
    sent: HashMap<(String, &'static str), u64>,
}

impl Pacing {
    fn due(&mut self, classroom_id: &str, kind: &'static str, now: u64, every: u64) -> bool {
        let key = (classroom_id.to_owned(), kind);
        match self.sent.get(&key) {
            Some(last) if now < last + every => false,
            _ => {
                self.sent.insert(key, now);
                true
            }
        }
    }
}

/// The classrooms this device should listen to: those it is in and those
/// it asked to join. A classroom without an owner key (a dev seed) has no
/// one to sync with and stays off the network.
pub fn wanted_topics(conn: &Connection) -> Result<Vec<String>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT c.id FROM classrooms c \
             JOIN local_identity li ON li.id = 1 \
             WHERE c.status = 'active' AND c.owner_key IS NOT NULL \
               AND (c.owner_address = li.stake_address OR EXISTS ( \
               SELECT 1 FROM classroom_members m \
               WHERE m.classroom_id = c.id AND m.stake_address = li.stake_address)) \
             UNION SELECT classroom_id FROM classroom_joins WHERE status = 'pending'",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |row| row.get(0))
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string());
    rows
}

/// Decide what this device should publish now, at most a couple of events.
/// Marks what it hands out as sent; publishing is best effort.
pub fn plan(
    conn: &Connection,
    keys: &LocalKeys,
    pacing: &mut Pacing,
    now: u64,
) -> Result<Vec<ClassroomMetaEvent>, String> {
    let mut out = Vec::new();

    // Owner: announce changed classrooms at once, and every classroom now
    // and then for members who missed an announcement.
    let announce: Vec<(String, i64, bool)> = {
        let mut stmt = conn
            .prepare(
                "SELECT id, revision, revision > announced_revision FROM classrooms \
                 WHERE owner_address = ?1 AND owner_key IS NOT NULL \
                 ORDER BY revision > announced_revision DESC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![keys.stake_address], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?))
            })
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        rows
    };
    for (classroom_id, revision, changed) in announce {
        if out.len() >= EVENTS_PER_PLAN {
            return Ok(out);
        }
        if changed {
            conn.execute(
                "UPDATE classrooms SET announced_revision = ?2 WHERE id = ?1",
                params![classroom_id, revision],
            )
            .map_err(|e| e.to_string())?;
            pacing.sent.insert((classroom_id.clone(), "announce"), now);
        } else if !pacing.due(&classroom_id, "announce", now, ANNOUNCE_SECS) {
            continue;
        }
        out.push(ClassroomMetaEvent::Revision {
            classroom_id,
            revision: u64::try_from(revision).unwrap_or(0),
        });
    }

    // Owner: one queued delivery per plan.
    let queued: Option<(String, String, String, Option<String>)> = conn
        .query_row(
            "SELECT o.classroom_id, o.recipient, o.kind, o.did_document FROM classroom_outbox o \
             JOIN classrooms c ON c.id = o.classroom_id AND c.owner_address = ?1 \
             ORDER BY o.queued_at LIMIT 1",
            params![keys.stake_address],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    if let Some((classroom_id, recipient, kind, did_document)) = queued {
        conn.execute(
            "DELETE FROM classroom_outbox WHERE classroom_id = ?1 AND recipient = ?2 AND kind = ?3",
            params![classroom_id, recipient, kind],
        )
        .map_err(|e| e.to_string())?;
        let event = match kind.as_str() {
            "snapshot" => did_document
                .ok_or_else(|| "no identity document to seal to".to_string())
                .and_then(|doc| seal_snapshot(conn, &classroom_id, &recipient, &doc)),
            "removed" => Ok(ClassroomMetaEvent::MemberKicked {
                classroom_id: classroom_id.clone(),
                stake_address: recipient.clone(),
            }),
            _ => Ok(ClassroomMetaEvent::MemberDenied {
                classroom_id: classroom_id.clone(),
                stake_address: recipient.clone(),
            }),
        };
        match event {
            Ok(event) => out.push(event),
            Err(error) => {
                log::debug!("[classroom] nothing sent to a member of {classroom_id}: {error}")
            }
        }
    }
    if out.len() >= EVENTS_PER_PLAN {
        return Ok(out);
    }

    // Member: ask for a newer copy, once per run and whenever the owner
    // announced one this device does not hold.
    let stale: Vec<(String, bool)> = {
        let mut stmt = conn
            .prepare(
                "SELECT c.id, c.wanted_revision > c.revision FROM classrooms c \
                 JOIN classroom_members m ON m.classroom_id = c.id AND m.stake_address = ?1 \
                 WHERE c.owner_address <> ?1 AND c.owner_key IS NOT NULL AND c.status = 'active'",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![keys.stake_address], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        rows
    };
    for (classroom_id, behind) in stale {
        if out.len() >= EVENTS_PER_PLAN {
            return Ok(out);
        }
        let first = !pacing.sent.contains_key(&(classroom_id.clone(), "sync"));
        if (first || behind) && pacing.due(&classroom_id, "sync", now, SYNC_REQUEST_SECS) {
            out.push(ClassroomMetaEvent::SyncRequest {
                classroom_id,
                did_document: keys.did_document.clone(),
            });
        }
    }

    // Requester: re-send pending join requests.
    let pending: Vec<(String, String, String, Option<String>)> = {
        let mut stmt = conn
            .prepare(
                "SELECT classroom_id, request_id, invite_code, message FROM classroom_joins \
                 WHERE status = 'pending' ORDER BY requested_at",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
            })
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        rows
    };
    for (classroom_id, request_id, invite_code, message) in pending {
        if out.len() >= EVENTS_PER_PLAN {
            break;
        }
        if pacing.due(&classroom_id, "join", now, JOIN_RESEND_SECS) {
            out.push(join_request(
                conn,
                keys,
                classroom_id,
                request_id,
                invite_code,
                message,
            ));
        }
    }
    Ok(out)
}

/// This device's join request, carrying its current name.
pub fn join_request(
    conn: &Connection,
    keys: &LocalKeys,
    classroom_id: String,
    request_id: String,
    invite_code: String,
    message: Option<String>,
) -> ClassroomMetaEvent {
    ClassroomMetaEvent::JoinRequest {
        classroom_id,
        request_id,
        name: crate::domain::people::own_snapshot(conn),
        message,
        invite_code,
        did_document: keys.did_document.clone(),
    }
}

/// Record a join request from an invite on this device and return it.
pub fn start_join(
    conn: &Connection,
    keys: &LocalKeys,
    invite: &Invite,
    message: Option<String>,
) -> Result<ClassroomMetaEvent, String> {
    let classroom_id = invite.classroom_id();
    if invite.owner_key == keys.signing_key {
        return Err("you own this classroom".into());
    }
    let member = conn
        .query_row(
            "SELECT 1 FROM classroom_members WHERE classroom_id = ?1 AND stake_address = ?2",
            params![classroom_id, keys.stake_address],
            |_| Ok(()),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    if member.is_some() {
        return Err("you are already in this classroom".into());
    }
    let message = message
        .map(|m| m.trim().chars().take(500).collect::<String>())
        .filter(|m| !m.is_empty());
    let request_id = entity_id(&[&classroom_id, &keys.stake_address, &now_secs().to_string()]);
    conn.execute(
        "INSERT INTO classroom_joins \
           (classroom_id, owner_key, nonce, invite_code, name, request_id, message, status) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'pending') \
         ON CONFLICT(classroom_id) DO UPDATE SET invite_code = excluded.invite_code, \
           name = excluded.name, message = excluded.message, status = 'pending', \
           request_id = CASE WHEN classroom_joins.status = 'denied' \
                             THEN excluded.request_id ELSE classroom_joins.request_id END, \
           requested_at = datetime('now')",
        params![
            classroom_id,
            invite.owner_key,
            invite.nonce,
            invite.code,
            invite.name,
            request_id,
            message,
        ],
    )
    .map_err(|e| e.to_string())?;
    let request_id: String = conn
        .query_row(
            "SELECT request_id FROM classroom_joins WHERE classroom_id = ?1",
            params![classroom_id],
            |row| row.get(0),
        )
        .map_err(|e| e.to_string())?;
    Ok(join_request(
        conn,
        keys,
        classroom_id,
        request_id,
        invite.code.clone(),
        message,
    ))
}

// ── The sync task ──────────────────────────────────────────────────

/// Seconds between sync task ticks.
const TICK_SECS: u64 = 3;

/// Keep this device's classrooms in step with their owners while the P2P
/// node runs: listen on every classroom it is in or asked to join, open
/// copies that arrived, and send what [`plan`] decides.
pub(crate) async fn run(
    db: crate::p2p::inbound::InboundDatabase,
    node: std::sync::Arc<tokio::sync::Mutex<Option<crate::p2p::network::P2pNode>>>,
    keystore: std::sync::Arc<tokio::sync::Mutex<Option<crate::crypto::keystore::Keystore>>>,
    classrooms: std::sync::Arc<super::ClassroomManager>,
    app: tauri::AppHandle,
) {
    use tauri::Emitter;

    let wallet = {
        let guard = keystore.lock().await;
        let Some(ks) = guard.as_ref() else { return };
        let Ok(mnemonic) = ks.retrieve_mnemonic() else {
            return;
        };
        match crate::crypto::wallet::wallet_from_mnemonic(&mnemonic) {
            Ok(wallet) => wallet,
            Err(error) => {
                log::warn!("[classroom] sync not started: {error}");
                return;
            }
        }
    };
    let keys = std::sync::Arc::new(LocalKeys::from_wallet(&wallet));
    let mut pacing = Pacing::default();
    let mut tick = tokio::time::interval(std::time::Duration::from_secs(TICK_SECS));
    loop {
        tick.tick().await;

        let Ok(wanted) = db
            .run("classroom.sync.topics", |db| wanted_topics(db.conn()))
            .await
        else {
            continue;
        };
        {
            let guard = node.lock().await;
            // A stopped node ends this task; the next start spawns a new one.
            let Some(node) = guard.as_ref() else { return };
            // Leave the topics of classrooms this device no longer belongs to.
            for classroom_id in classrooms.subscribed().await {
                if wanted.contains(&classroom_id) {
                    continue;
                }
                let _ = node
                    .unsubscribe_topic(&super::types::classroom_message_topic(&classroom_id))
                    .await;
                let _ = node
                    .unsubscribe_topic(&super::types::classroom_meta_topic(&classroom_id))
                    .await;
                classrooms.mark_unsubscribed(&classroom_id).await;
            }
            for classroom_id in &wanted {
                if classrooms.is_subscribed(classroom_id).await {
                    continue;
                }
                let message = node
                    .subscribe_topic(&super::types::classroom_message_topic(classroom_id))
                    .await;
                let meta = node
                    .subscribe_topic(&super::types::classroom_meta_topic(classroom_id))
                    .await;
                if message.is_ok() && meta.is_ok() {
                    classrooms.mark_subscribed(classroom_id).await;
                }
            }
        }

        let inbox_keys = keys.clone();
        if let Ok(changed) = db
            .run("classroom.sync.inbox", move |db| {
                process_inbox(db.conn(), &inbox_keys)
            })
            .await
        {
            for (classroom_id, applied) in changed {
                let event = super::types::ClassroomMetaTauriEvent {
                    classroom_id,
                    event_type: match applied {
                        Applied::Removed => "Removed",
                        _ => "Synced",
                    }
                    .into(),
                    data: serde_json::Value::Null,
                };
                let _ = app.emit(super::manager::META_EVENT, event);
            }
        }

        let plan_keys = keys.clone();
        let mut plan_pacing = std::mem::take(&mut pacing);
        let planned = db
            .run("classroom.sync.plan", move |db| {
                let events = plan(db.conn(), &plan_keys, &mut plan_pacing, now_secs());
                Ok((events, plan_pacing))
            })
            .await;
        let events = match planned {
            Ok((events, returned)) => {
                pacing = returned;
                events.unwrap_or_default()
            }
            Err(_) => continue,
        };
        if events.is_empty() {
            continue;
        }
        let guard = node.lock().await;
        let Some(node) = guard.as_ref() else { continue };
        for event in events {
            let classroom_id = event.classroom_id().to_owned();
            if let Err(error) = super::gossip::publish_meta(
                node,
                &classroom_id,
                &event,
                &wallet.signing_key,
                &wallet.stake_address,
            )
            .await
            {
                log::debug!("[classroom] {} not sent: {error}", event.event_type());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invites_round_trip_and_commit_to_the_owner_key() {
        let invite = Invite {
            v: 1,
            owner_key: "ab".repeat(32),
            nonce: "0123456789abcdef".into(),
            code: "ABCD1234".into(),
            name: "Algebra".into(),
        };
        let decoded = Invite::decode(&invite.encode()).unwrap();
        assert_eq!(decoded, invite);
        assert_eq!(
            decoded.classroom_id(),
            classroom_id_for(&"ab".repeat(32), "0123456789abcdef")
        );
        let other = classroom_id_for(&"cd".repeat(32), "0123456789abcdef");
        assert_ne!(decoded.classroom_id(), other);
        assert!(Invite::decode("ABCD1234").is_err());
        assert!(Invite::decode(&format!("{INVITE_PREFIX}not-base64!")).is_err());
    }
}
