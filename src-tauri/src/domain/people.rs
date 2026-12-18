//! The people shown beside content: who teaches a course, who wrote a
//! discussion post, who runs a classroom, who hosted a call.
//!
//! Names travel with the content as a [`NameSnapshot`] so a card can name
//! someone without a network round trip. A snapshot only ever holds what its
//! subject published: a profile marked private contributes its display name
//! but never its `@username`, because a published username would tie the
//! handle to the account and give others a new way to look the person up.
//!
//! Mirrors `PersonRef` / `TeachingRosterMember` in `src/types/index.ts`.

use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::settings::{registry::keys, SettingsStore};

/// Longest display name a snapshot carries, in characters.
pub const MAX_DISPLAY_NAME_CHARS: usize = 64;

/// A person as a card shows them. Every field is optional: a classroom
/// member has no known DID, a private co-instructor may have no name.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PersonRef {
    #[serde(default)]
    pub did: Option<String>,
    #[serde(default)]
    pub display_name: Option<String>,
    #[serde(default)]
    pub username: Option<String>,
}

/// The name a person published alongside a piece of content.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NameSnapshot {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
}

impl NameSnapshot {
    /// Build a snapshot from untrusted local strings, dropping any part that
    /// would not pass [`NameSnapshot::validate`].
    pub fn sanitized(display_name: Option<&str>, username: Option<&str>) -> Self {
        Self {
            display_name: display_name.and_then(clean_display_name),
            username: username.and_then(clean_username),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.display_name.is_none() && self.username.is_none()
    }

    /// A received snapshot must already be in clean form.
    pub fn validate(&self) -> Result<(), String> {
        if let Some(name) = &self.display_name {
            if clean_display_name(name).as_deref() != Some(name.as_str()) {
                return Err("invalid display name in name snapshot".into());
            }
        }
        if let Some(username) = &self.username {
            if clean_username(username).as_deref() != Some(username.as_str()) {
                return Err("invalid username in name snapshot".into());
            }
        }
        Ok(())
    }

    pub fn person(&self, did: Option<&str>) -> PersonRef {
        PersonRef {
            did: did.map(str::to_owned),
            display_name: self.display_name.clone(),
            username: self.username.clone(),
        }
    }
}

/// A display name with surrounding space removed, or `None` when it is
/// empty, carries control characters or is longer than
/// [`MAX_DISPLAY_NAME_CHARS`].
pub fn clean_display_name(raw: &str) -> Option<String> {
    let name = raw.trim();
    let fits = !name.is_empty() && name.chars().count() <= MAX_DISPLAY_NAME_CHARS;
    (fits && !name.chars().any(char::is_control)).then(|| name.to_owned())
}

/// A username in its canonical form (`[a-z0-9_]{3,32}`), or `None`.
pub fn clean_username(raw: &str) -> Option<String> {
    let username = raw.trim().trim_start_matches('@');
    crate::domain::identity::validate_username(username)
        .ok()
        .filter(|canonical| canonical == username)
}

/// The active profile's own snapshot, as it publishes itself: the display
/// name always, the username only while the profile is public.
pub fn own_snapshot(conn: &Connection) -> NameSnapshot {
    let row = conn
        .query_row(
            "SELECT display_name, username, visibility FROM local_identity WHERE id = 1",
            [],
            |row| {
                Ok((
                    row.get::<_, Option<String>>(0)?,
                    row.get::<_, Option<String>>(1)?,
                    row.get::<_, Option<String>>(2)?,
                ))
            },
        )
        .optional()
        .ok()
        .flatten();
    let Some((display_name, username, visibility)) = row else {
        return NameSnapshot::default();
    };
    let public = visibility.as_deref() != Some("private");
    NameSnapshot::sanitized(
        display_name.as_deref(),
        username.as_deref().filter(|_| public),
    )
}

/// The active profile's own DID, when it has one cached.
pub fn own_did(conn: &Connection) -> Option<String> {
    Some(SettingsStore::get(conn, keys::IDENTITY_LOCAL_DID)).filter(|did| !did.is_empty())
}

/// What this device may say about someone else: their own snapshot when
/// `did` is this profile, otherwise the names their public profile carries.
/// A profile fetch never caches a private profile, so nothing private is
/// repeated here.
pub fn known_snapshot(conn: &Connection, did: &str) -> NameSnapshot {
    if own_did(conn).as_deref() == Some(did) {
        return own_snapshot(conn);
    }
    conn.query_row(
        "SELECT display_name, username FROM peer_profiles WHERE did = ?1 AND visibility = 'public'",
        [did],
        |row| {
            Ok(NameSnapshot::sanitized(
                row.get::<_, Option<String>>(0)?.as_deref(),
                row.get::<_, Option<String>>(1)?.as_deref(),
            ))
        },
    )
    .optional()
    .ok()
    .flatten()
    .unwrap_or_default()
}

/// The person behind a stake address, for older content that carries only
/// the address. Only the local user can be named this way: profiles are
/// keyed by DID, so anyone else stays unnamed. The address itself is never
/// returned as a name.
pub fn known_person_by_stake(conn: &Connection, stake_address: &str) -> PersonRef {
    let own = conn
        .query_row(
            "SELECT 1 FROM local_identity WHERE id = 1 AND stake_address = ?1",
            [stake_address],
            |_| Ok(()),
        )
        .optional()
        .ok()
        .flatten();
    if own.is_none() {
        return PersonRef::default();
    }
    own_snapshot(conn).person(own_did(conn).as_deref())
}

/// The role a person holds on a course's public teaching roster. Teaching
/// assistants are never on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TeachingRole {
    Owner,
    CoInstructor,
}

/// One person on a course's public teaching roster, signed into the course
/// document by its owner.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TeachingRosterMember {
    pub did: String,
    pub role: TeachingRole,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
}

impl TeachingRosterMember {
    pub fn new(did: &str, role: TeachingRole, name: NameSnapshot) -> Self {
        Self {
            did: did.to_owned(),
            role,
            display_name: name.display_name,
            username: name.username,
        }
    }

    pub fn snapshot(&self) -> NameSnapshot {
        NameSnapshot {
            display_name: self.display_name.clone(),
            username: self.username.clone(),
        }
    }

    pub fn person(&self) -> PersonRef {
        self.snapshot().person(Some(&self.did))
    }
}

/// Check a roster received inside a signed course document: the owner comes
/// first and is the document's author, everyone after is a co-instructor,
/// no one appears twice, and every name is in clean form.
pub fn validate_teaching_roster(
    roster: &[TeachingRosterMember],
    author_did: Option<&str>,
) -> Result<(), String> {
    if roster.is_empty() {
        return Ok(());
    }
    let limit = 1 + alexandria_verify::course_staff::MAX_COURSE_STAFF_ENTRIES;
    if roster.len() > limit {
        return Err(format!("teaching roster holds more than {limit} people"));
    }
    let owner = &roster[0];
    if owner.role != TeachingRole::Owner || Some(owner.did.as_str()) != author_did {
        return Err("teaching roster must start with the course author as owner".into());
    }
    let mut seen = std::collections::BTreeSet::new();
    for member in roster {
        alexandria_verify::did::parse_short_did(&member.did)
            .map_err(|_| "teaching roster holds an invalid DID".to_string())?;
        if !seen.insert(member.did.as_str()) {
            return Err("teaching roster names someone twice".into());
        }
        if member.role == TeachingRole::Owner && !std::ptr::eq(member, owner) {
            return Err("teaching roster holds a second owner".into());
        }
        member.snapshot().validate()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn did(seed: u8) -> String {
        crate::crypto::did::test_did(&ed25519_dalek::SigningKey::from_bytes(&[seed; 32]))
            .as_str()
            .to_owned()
    }

    #[test]
    fn snapshots_keep_only_clean_names() {
        let snapshot = NameSnapshot::sanitized(Some("  Asha Rao "), Some("@asha_rao"));
        assert_eq!(snapshot.display_name.as_deref(), Some("Asha Rao"));
        assert_eq!(snapshot.username.as_deref(), Some("asha_rao"));
        assert!(snapshot.validate().is_ok());

        let bad = NameSnapshot::sanitized(Some("\u{7}bell"), Some("Not Valid"));
        assert!(bad.is_empty());
        let long = "x".repeat(MAX_DISPLAY_NAME_CHARS + 1);
        assert!(NameSnapshot::sanitized(Some(&long), None).is_empty());

        let raw = NameSnapshot {
            display_name: Some(" padded".into()),
            username: None,
        };
        assert!(raw.validate().is_err(), "received names must be clean");
        let raw = NameSnapshot {
            display_name: None,
            username: Some("UPPER".into()),
        };
        assert!(raw.validate().is_err());
    }

    fn identity_db(visibility: &str) -> crate::db::Database {
        let db = crate::db::Database::open_in_memory().unwrap();
        db.run_migrations().unwrap();
        db.conn()
            .execute(
                "INSERT INTO local_identity (id, stake_address, payment_address, display_name, username, visibility)
                 VALUES (1, 'stake_me', 'addr_me', 'Asha Rao', 'asha', ?1)",
                [visibility],
            )
            .unwrap();
        SettingsStore::set(db.conn(), keys::IDENTITY_LOCAL_DID, did(1)).unwrap();
        db
    }

    #[test]
    fn a_private_profile_publishes_its_name_but_not_its_username() {
        let public = identity_db("public");
        assert_eq!(
            own_snapshot(public.conn()),
            NameSnapshot::sanitized(Some("Asha Rao"), Some("asha"))
        );
        let private = identity_db("private");
        assert_eq!(
            own_snapshot(private.conn()),
            NameSnapshot::sanitized(Some("Asha Rao"), None)
        );
        assert_eq!(
            known_snapshot(private.conn(), &did(1)),
            own_snapshot(private.conn())
        );
    }

    #[test]
    fn a_stake_address_names_only_the_local_user_never_itself() {
        let db = identity_db("public");
        let me = known_person_by_stake(db.conn(), "stake_me");
        assert_eq!(me.display_name.as_deref(), Some("Asha Rao"));
        assert_eq!(me.did.as_deref(), Some(did(1).as_str()));
        assert_eq!(
            known_person_by_stake(db.conn(), "stake_someone_else"),
            PersonRef::default()
        );
    }

    #[test]
    fn other_people_are_named_only_from_public_profiles() {
        let db = identity_db("public");
        db.conn()
            .execute_batch(&format!(
                "INSERT INTO peer_profiles (did, username, display_name, visibility) VALUES
                 ('{}', 'tom', 'Tom Lee', 'public'), ('{}', 'kim', 'Kim', 'private');",
                did(2),
                did(3)
            ))
            .unwrap();
        assert_eq!(
            known_snapshot(db.conn(), &did(2)),
            NameSnapshot::sanitized(Some("Tom Lee"), Some("tom"))
        );
        assert!(known_snapshot(db.conn(), &did(3)).is_empty());
        assert!(known_snapshot(db.conn(), &did(4)).is_empty());
    }

    #[test]
    fn a_roster_starts_with_its_author_and_names_each_person_once() {
        let owner = TeachingRosterMember::new(
            &did(1),
            TeachingRole::Owner,
            NameSnapshot::sanitized(Some("Asha"), None),
        );
        let co =
            TeachingRosterMember::new(&did(2), TeachingRole::CoInstructor, NameSnapshot::default());
        let author = did(1);
        assert!(validate_teaching_roster(&[owner.clone(), co.clone()], Some(&author)).is_ok());
        assert!(validate_teaching_roster(&[], Some(&author)).is_ok());

        assert!(validate_teaching_roster(&[co.clone(), owner.clone()], Some(&author)).is_err());
        assert!(validate_teaching_roster(std::slice::from_ref(&owner), Some(&did(2))).is_err());
        assert!(
            validate_teaching_roster(&[owner.clone(), co.clone(), co.clone()], Some(&author))
                .is_err()
        );
        let mut second_owner = co.clone();
        second_owner.role = TeachingRole::Owner;
        assert!(validate_teaching_roster(&[owner.clone(), second_owner], Some(&author)).is_err());
        let mut bad_name = co;
        bad_name.display_name = Some(String::new());
        assert!(validate_teaching_roster(&[owner, bad_name], Some(&author)).is_err());
    }
}
