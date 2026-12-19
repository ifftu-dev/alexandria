//! The classroom group key.
//!
//! The owner's device generates the first key when it creates a classroom
//! and keeps every version in `classroom_group_keys`. Members receive the
//! current key inside the copy of the classroom the owner seals to each of
//! them ([`super::sync::seal_snapshot`]), so only someone the owner admitted
//! can read the classroom's topics.
//!
//! - **Sending.** Messages and member-facing events are encrypted with the
//!   newest key this device holds ([`meta_wire`], [`message_wire`]).
//! - **Receiving.** A payload opens only with the stored key of its version
//!   ([`open`]). A version newer than any held means the owner has moved on:
//!   the device asks the owner for a fresh copy.
//! - **Rotation.** When a member leaves or is removed, the owner's device
//!   makes a new version and queues a fresh copy for every remaining member
//!   ([`rotate`]). Earlier versions open only what was sent under them.
//! - **Keeping keys.** A copy never replaces a held key: a version this
//!   device already holds must carry the same key, and a copy older than
//!   the newest held version is refused ([`store`]).

use base64::Engine as _;
use rusqlite::{params, Connection, OptionalExtension};

use crate::crypto::group_key;

use super::sync;
use super::types::{ClassroomMessagePayload, ClassroomMetaEvent, SealedPayload};

/// Domain separation for payloads encrypted with a classroom group key.
const PAYLOAD_DOMAIN: &str = "alexandria-classroom-payload-v1";

/// Which of a classroom's two topics a payload travels on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Topic {
    Message,
    Meta,
}

impl Topic {
    fn label(self) -> &'static str {
        match self {
            Self::Message => "message",
            Self::Meta => "meta",
        }
    }
}

fn aad(classroom_id: &str, topic: Topic, version: u32) -> Vec<u8> {
    format!(
        "{PAYLOAD_DOMAIN}\n{classroom_id}\n{}\n{version}",
        topic.label()
    )
    .into_bytes()
}

fn key_from_blob(blob: Vec<u8>) -> Option<[u8; 32]> {
    blob.try_into().ok()
}

/// The key of one version, when this device holds it.
pub fn get(
    conn: &Connection,
    classroom_id: &str,
    version: u32,
) -> Result<Option<[u8; 32]>, String> {
    conn.query_row(
        "SELECT group_key FROM classroom_group_keys WHERE classroom_id = ?1 AND key_version = ?2",
        params![classroom_id, version],
        |row| row.get::<_, Vec<u8>>(0),
    )
    .optional()
    .map(|blob| blob.and_then(key_from_blob))
    .map_err(|e| e.to_string())
}

/// The newest key this device holds for a classroom, with its version.
pub fn current(conn: &Connection, classroom_id: &str) -> Result<Option<(u32, [u8; 32])>, String> {
    conn.query_row(
        "SELECT key_version, group_key FROM classroom_group_keys \
         WHERE classroom_id = ?1 ORDER BY key_version DESC LIMIT 1",
        params![classroom_id],
        |row| Ok((row.get::<_, u32>(0)?, row.get::<_, Vec<u8>>(1)?)),
    )
    .optional()
    .map(|row| row.and_then(|(version, blob)| Some((version, key_from_blob(blob)?))))
    .map_err(|e| e.to_string())
}

/// Keep a key received in the owner's copy. Refuses a version older than
/// the newest held, and a different key for a version already held.
pub fn store(
    conn: &Connection,
    classroom_id: &str,
    version: u32,
    key: &[u8; 32],
) -> Result<(), String> {
    if version == 0 {
        return Err("group key version must be positive".into());
    }
    if current(conn, classroom_id)?.is_some_and(|(newest, _)| version < newest) {
        return Err("copy carries an older group key than this device holds".into());
    }
    if let Some(held) = get(conn, classroom_id, version)? {
        if held != *key {
            return Err("copy carries a different key for a version already held".into());
        }
        return Ok(());
    }
    conn.execute(
        "INSERT INTO classroom_group_keys (classroom_id, key_version, group_key) VALUES (?1, ?2, ?3)",
        params![classroom_id, version, key.as_slice()],
    )
    .map(drop)
    .map_err(|e| e.to_string())
}

/// Generate the first key of a classroom this device just created.
pub fn create_first(conn: &Connection, classroom_id: &str) -> Result<(), String> {
    store(conn, classroom_id, 1, &group_key::generate_group_key())
}

/// On the owner's device: replace the classroom's key with a new version
/// after someone left or was removed, raise the revision and queue a fresh
/// copy for every remaining member. A no-op on any other device.
pub fn rotate(conn: &Connection, classroom_id: &str) -> Result<bool, String> {
    if !sync::local_owns(conn, classroom_id) {
        return Ok(false);
    }
    let next = current(conn, classroom_id)?.map_or(1, |(version, _)| version + 1);
    store(conn, classroom_id, next, &group_key::generate_group_key())?;
    sync::bump_revision(conn, classroom_id)?;
    let remaining: Vec<(String, String)> = {
        let mut stmt = conn
            .prepare(
                "SELECT m.did, m.did_document FROM classroom_members m \
                 JOIN classrooms c ON c.id = m.classroom_id \
                 WHERE m.classroom_id = ?1 AND m.did <> c.owner_did \
                   AND m.did_document IS NOT NULL",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![classroom_id], |row| Ok((row.get(0)?, row.get(1)?)))
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        rows
    };
    for (did, document) in remaining {
        sync::queue(conn, classroom_id, &did, "snapshot", Some(&document))?;
    }
    Ok(true)
}

/// Encrypt `plaintext` for a classroom topic with the newest key held.
pub fn seal(
    conn: &Connection,
    classroom_id: &str,
    topic: Topic,
    plaintext: &[u8],
) -> Result<SealedPayload, String> {
    let (version, key) =
        current(conn, classroom_id)?.ok_or("this device holds no key for the classroom")?;
    let sealed = group_key::encrypt_with_aad(&key, &aad(classroom_id, topic, version), plaintext)
        .map_err(|e| e.to_string())?;
    Ok(SealedPayload {
        classroom_id: classroom_id.to_owned(),
        key_version: version,
        sealed: base64::engine::general_purpose::STANDARD.encode(sealed),
    })
}

/// What opening a received payload gave.
#[derive(Debug, PartialEq, Eq)]
pub enum Opened {
    Plain(Vec<u8>),
    /// Sent under a version newer than any this device holds.
    Newer,
    /// Not readable here: an unknown older version, or not this key's.
    Unreadable,
}

/// Open a payload received on a classroom topic.
pub fn open(conn: &Connection, payload: &SealedPayload, topic: Topic) -> Result<Opened, String> {
    let Some(key) = get(conn, &payload.classroom_id, payload.key_version)? else {
        let newest = current(conn, &payload.classroom_id)?.map(|(version, _)| version);
        return Ok(match newest {
            Some(newest) if payload.key_version > newest => Opened::Newer,
            _ => Opened::Unreadable,
        });
    };
    let Ok(sealed) = base64::engine::general_purpose::STANDARD.decode(&payload.sealed) else {
        return Ok(Opened::Unreadable);
    };
    Ok(
        match group_key::decrypt_with_aad(
            &key,
            &aad(&payload.classroom_id, topic, payload.key_version),
            &sealed,
        ) {
            Ok(plain) => Opened::Plain(plain),
            Err(_) => Opened::Unreadable,
        },
    )
}

/// The bytes to publish for a meta event: encrypted with the group key,
/// unless the event is one that travels open.
pub fn meta_wire(conn: &Connection, event: &ClassroomMetaEvent) -> Result<Vec<u8>, String> {
    let plain = serde_json::to_vec(event).map_err(|e| e.to_string())?;
    if event.travels_open() {
        return Ok(plain);
    }
    let sealed = seal(conn, event.classroom_id(), Topic::Meta, &plain)?;
    serde_json::to_vec(&sealed).map_err(|e| e.to_string())
}

/// The bytes to publish for a text message, encrypted with the group key.
pub fn message_wire(
    conn: &Connection,
    payload: &ClassroomMessagePayload,
) -> Result<Vec<u8>, String> {
    let plain = serde_json::to_vec(payload).map_err(|e| e.to_string())?;
    let sealed = seal(conn, &payload.classroom_id, Topic::Message, &plain)?;
    serde_json::to_vec(&sealed).map_err(|e| e.to_string())
}

/// The current key as a copy of the classroom carries it.
pub fn for_snapshot(conn: &Connection, classroom_id: &str) -> Result<sync::SnapshotKey, String> {
    let (version, key) =
        current(conn, classroom_id)?.ok_or("this device holds no key for the classroom")?;
    Ok(sync::SnapshotKey {
        version,
        key: base64::engine::general_purpose::STANDARD.encode(key),
    })
}

/// The key a copy of the classroom carries, decoded.
pub fn from_snapshot(key: &sync::SnapshotKey) -> Result<(u32, [u8; 32]), String> {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(&key.key)
        .map_err(|_| "invalid group key in copy")?;
    let key_bytes: [u8; 32] = bytes.try_into().map_err(|_| "invalid group key in copy")?;
    if key.version == 0 {
        return Err("invalid group key version in copy".into());
    }
    Ok((key.version, key_bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> crate::db::Database {
        let db = crate::db::Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        db.conn()
            .execute(
                "INSERT INTO classrooms (id, name, owner_did) VALUES ('c1', 'Class', 'owner')",
                [],
            )
            .unwrap();
        db
    }

    #[test]
    fn payloads_open_only_with_their_version_classroom_and_topic() {
        let db = db();
        let conn = db.conn();
        create_first(conn, "c1").unwrap();
        let sealed = seal(conn, "c1", Topic::Meta, b"hello").unwrap();
        assert_eq!(sealed.key_version, 1);
        assert_eq!(
            open(conn, &sealed, Topic::Meta).unwrap(),
            Opened::Plain(b"hello".to_vec())
        );
        assert_eq!(
            open(conn, &sealed, Topic::Message).unwrap(),
            Opened::Unreadable
        );

        let mut newer = sealed.clone();
        newer.key_version = 2;
        assert_eq!(open(conn, &newer, Topic::Meta).unwrap(), Opened::Newer);

        let mut elsewhere = sealed.clone();
        elsewhere.classroom_id = "c2".into();
        assert_eq!(
            open(conn, &elsewhere, Topic::Meta).unwrap(),
            Opened::Unreadable
        );
    }

    #[test]
    fn held_keys_are_never_replaced_or_downgraded() {
        let db = db();
        let conn = db.conn();
        let v2 = group_key::generate_group_key();
        store(conn, "c1", 2, &v2).unwrap();
        // The same key again is fine; a different one for v2 is not.
        store(conn, "c1", 2, &v2).unwrap();
        assert!(store(conn, "c1", 2, &group_key::generate_group_key()).is_err());
        // An older version is refused once a newer one is held.
        assert!(store(conn, "c1", 1, &group_key::generate_group_key()).is_err());
        assert!(store(conn, "c1", 0, &group_key::generate_group_key()).is_err());
        assert_eq!(current(conn, "c1").unwrap(), Some((2, v2)));
    }
}
