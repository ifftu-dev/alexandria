//! Course-scoped staff grants, signature verification, solo-author fallback,
//! departure handoffs, and authorization checks.
//!
//! Lives below `crate::commands` so P2P handlers, submissions, reviews, plugins,
//! and Tauri commands all share the exact same enforcement boundary.

use std::collections::BTreeSet;

use alexandria_verify::course_staff::{
    decode_course_staff_list, evaluate_capabilities, sign_course_staff_list,
    verify_course_staff_list, CourseStaffError, COURSE_STAFF_LIST_FORMAT_VERSION,
};
use alexandria_verify::did::{parse_short_did, Did};
use alexandria_verify::vc::sign::HybridSigningKey;
use rusqlite::{params, Connection, OptionalExtension};
use thiserror::Error;

use crate::crypto::hash::entity_id;
use crate::domain::course_staff::{
    CourseStaffEntry, CourseStaffHandoff, CourseStaffList, CourseStaffListPayload,
    CourseStaffMembership, CourseStaffRole, StaffAction, StaffCapabilities, UnclaimedRouting,
};
use crate::domain::people::{self, TeachingRole, TeachingRosterMember};
use crate::settings::{registry::keys, SettingsStore};

#[derive(Debug, Error)]
pub enum StaffAuthError {
    #[error("course '{0}' not found")]
    CourseNotFound(String),
    #[error("course '{0}' has no known owner DID")]
    CourseOwnerUnknown(String),
    #[error("invalid DID '{0}'")]
    InvalidDid(String),
    #[error("unauthorized: {actor_did} may not perform {action:?} on course {course_id}")]
    Unauthorized {
        course_id: String,
        actor_did: String,
        action: StaffAction,
    },
    #[error("invalid staff change: {0}")]
    InvalidStaffChange(String),
    #[error(transparent)]
    Verification(#[from] CourseStaffError),
    #[error("database error: {0}")]
    Database(String),
    #[error(transparent)]
    Sql(#[from] rusqlite::Error),
}

fn role_to_db(role: CourseStaffRole) -> &'static str {
    match role {
        CourseStaffRole::Owner => "owner",
        CourseStaffRole::CoInstructor => "co_instructor",
        CourseStaffRole::TeachingAssistant => "teaching_assistant",
    }
}

/// Resolve the authoritative owner `did:key` for `course_id`.
///
/// Prefers `courses.creator_did`. For locally authored courses that have not
/// yet written `creator_did`, resolves to the active profile's cached DID when
/// `courses.author_address` matches `local_identity.stake_address`.
pub fn resolve_course_owner_did(conn: &Connection, course_id: &str) -> Result<Did, StaffAuthError> {
    let row: Option<Option<String>> = conn
        .query_row(
            "SELECT COALESCE(c.creator_did, CASE WHEN c.author_address = li.stake_address
             THEN (SELECT value FROM app_settings WHERE key = 'identity.local_did') END)
         FROM courses c LEFT JOIN local_identity li ON li.id = 1 WHERE c.id = ?1",
            [course_id],
            |r| r.get(0),
        )
        .optional()?;
    let did = row.ok_or_else(|| StaffAuthError::CourseNotFound(course_id.into()))?;
    if let Some(did) = did.filter(|did| !did.is_empty()) {
        return parse_short_did(&did).map_err(|_| StaffAuthError::InvalidDid(did));
    }
    Err(StaffAuthError::CourseOwnerUnknown(course_id.to_string()))
}

fn verify_owner_for_mutation(
    conn: &Connection,
    course_id: &str,
    owner_key: &HybridSigningKey,
    action: StaffAction,
) -> Result<Did, StaffAuthError> {
    let signer_did = owner_key.short_did().clone();
    if resolve_course_owner_did(conn, course_id)? == signer_did {
        return Ok(signer_did);
    }
    Err(StaffAuthError::Unauthorized {
        course_id: course_id.to_string(),
        actor_did: signer_did.as_str().to_string(),
        action,
    })
}

/// Load and cryptographically verify the stored [`CourseStaffList`] for `course_id`.
pub fn get_staff_list(
    conn: &Connection,
    course_id: &str,
) -> Result<Option<CourseStaffList>, StaffAuthError> {
    let owner_did = resolve_course_owner_did(conn, course_id)?;
    get_staff_list_for_owner(conn, course_id, &owner_did)
}

fn get_staff_list_for_owner(
    conn: &Connection,
    course_id: &str,
    owner_did: &Did,
) -> Result<Option<CourseStaffList>, StaffAuthError> {
    let list = read_staff_list(conn, course_id)?;
    if let Some(list) = &list {
        verify_course_staff_list(list, course_id, owner_did, None)?;
    }
    Ok(list)
}

fn read_staff_list(
    conn: &Connection,
    course_id: &str,
) -> Result<Option<CourseStaffList>, StaffAuthError> {
    let raw: Option<String> = conn
        .query_row(
            "SELECT staff_list_json FROM course_staff_lists WHERE course_id = ?1",
            params![course_id],
            |row| row.get(0),
        )
        .optional()?;

    let Some(json) = raw else {
        return Ok(None);
    };
    let list = decode_course_staff_list(json.as_bytes())
        .map_err(|e| StaffAuthError::Database(format!("corrupted course staff list: {e}")))?;
    Ok(Some(list))
}

/// The public teaching roster a course owner publishes: the owner, then the
/// co-instructors of the stored staff list, but only when that list carries
/// `owner_did`'s verified signature. Teaching assistants are left out. Names
/// are whatever each person publishes about themselves (see
/// [`crate::domain::people::known_snapshot`]).
pub fn public_teaching_roster(
    conn: &Connection,
    course_id: &str,
    owner_did: &Did,
) -> Vec<TeachingRosterMember> {
    let list = get_staff_list_for_owner(conn, course_id, owner_did).unwrap_or_else(|error| {
        log::warn!("course {course_id}: staff list left off the public roster: {error}");
        None
    });
    teaching_roster(conn, owner_did, list.as_ref())
}

fn teaching_roster(
    conn: &Connection,
    owner_did: &Did,
    list: Option<&CourseStaffList>,
) -> Vec<TeachingRosterMember> {
    let owner = TeachingRosterMember::new(
        owner_did.as_str(),
        TeachingRole::Owner,
        people::known_snapshot(conn, owner_did.as_str()),
    );
    let co_instructors = list
        .filter(|list| &list.payload.owner_did == owner_did)
        .into_iter()
        .flat_map(|list| &list.payload.entries)
        .filter(|entry| entry.role == CourseStaffRole::CoInstructor)
        .map(|entry| {
            TeachingRosterMember::new(
                entry.staff_did.as_str(),
                TeachingRole::CoInstructor,
                people::known_snapshot(conn, entry.staff_did.as_str()),
            )
        });
    std::iter::once(owner).chain(co_instructors).collect()
}

/// Store a roster's co-instructors on the course row cards read from.
pub fn store_co_instructors(
    conn: &Connection,
    course_id: &str,
    roster: &[TeachingRosterMember],
) -> Result<(), StaffAuthError> {
    let co_instructors: Vec<people::PersonRef> = roster
        .iter()
        .filter(|member| member.role == TeachingRole::CoInstructor)
        .map(TeachingRosterMember::person)
        .collect();
    let json = serde_json::to_string(&co_instructors)
        .map_err(|error| StaffAuthError::Database(error.to_string()))?;
    conn.execute(
        "UPDATE courses SET co_instructors_json = ?2 WHERE id = ?1",
        params![course_id, json],
    )?;
    Ok(())
}

/// Verify and persist an owner-signed [`CourseStaffList`], enforcing strictly
/// rising versions, updating active grants, and returning open claims from any
/// removed staff back to the course owner with preserved handoff history.
pub fn apply_signed_staff_list(
    conn: &Connection,
    list: &CourseStaffList,
) -> Result<Vec<CourseStaffHandoff>, StaffAuthError> {
    let tx = rusqlite::Transaction::new_unchecked(conn, rusqlite::TransactionBehavior::Immediate)?;
    let course_id = list.payload.course_id.as_str();
    let expected_owner = resolve_course_owner_did(&tx, course_id)?;
    let previous_version: Option<u64> = tx
        .query_row(
            "SELECT version FROM course_staff_lists WHERE course_id = ?1",
            params![course_id],
            |row| row.get::<_, i64>(0),
        )
        .optional()?
        .map(u64::try_from)
        .transpose()
        .map_err(|_| StaffAuthError::Database("invalid stored staff list version".into()))?;

    verify_course_staff_list(list, course_id, &expected_owner, previous_version)?;

    let canonical_json = serde_json_canonicalizer::to_string(list)
        .map_err(|e| CourseStaffError::Canonicalization(e.to_string()))?;

    let previous_staff: Vec<String> = {
        let mut stmt = tx.prepare(
            "SELECT staff_did FROM course_staff_grants WHERE course_id = ?1 ORDER BY staff_did",
        )?;
        let rows = stmt
            .query_map(params![course_id], |row| row.get(0))?
            .collect::<Result<Vec<_>, _>>()?;
        rows
    };

    let next_staff: BTreeSet<&str> = list
        .payload
        .entries
        .iter()
        .map(|entry| entry.staff_did.as_str())
        .collect();
    let removed_staff: Vec<String> = previous_staff
        .into_iter()
        .filter(|did| !next_staff.contains(did.as_str()))
        .collect();

    let version_i64 = i64::try_from(list.payload.version).map_err(|_| {
        StaffAuthError::InvalidStaffChange("version overflows SQLite integer".into())
    })?;

    tx.execute(
        "INSERT OR REPLACE INTO course_staff_lists \
             (course_id, owner_did, version, updated_at, staff_list_json) \
             VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            course_id,
            expected_owner.as_str(),
            version_i64,
            list.payload.updated_at,
            canonical_json,
        ],
    )?;

    tx.execute(
        "DELETE FROM course_staff_grants WHERE course_id = ?1",
        params![course_id],
    )?;

    for entry in &list.payload.entries {
        let release_flag = i64::from(
            entry.role == CourseStaffRole::CoInstructor
                || entry.role == CourseStaffRole::Owner
                || entry.can_release_grades,
        );
        tx.execute(
            "INSERT INTO course_staff_grants \
                 (course_id, staff_did, role, can_release_grades, granted_at, list_version) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                course_id,
                entry.staff_did.as_str(),
                role_to_db(entry.role),
                release_flag,
                entry.granted_at,
                version_i64,
            ],
        )?;
    }

    let mut handoffs = Vec::new();
    for removed_did in &removed_staff {
        let mut stmt = tx.prepare(
            "UPDATE plugin_irl_submissions SET reviewer_did = ?1
             WHERE course_id = ?2 AND status = 'pending' AND reviewer_did = ?3 RETURNING id",
        )?;
        let mut claims = stmt
            .query_map(
                params![expected_owner.as_str(), course_id, removed_did],
                |row| row.get::<_, String>(0),
            )?
            .collect::<Result<Vec<_>, _>>()?;
        claims.extend(tx.prepare(
            "UPDATE irl_attempts SET reviewer_did=?1
             WHERE course_id=?2 AND reviewer_did=?3 AND review_state IN ('claimed','recommended') RETURNING id"
        )?.query_map(params![expected_owner.as_str(), course_id, removed_did], |row| row.get::<_,String>(0))?
            .collect::<Result<Vec<_>,_>>()?);
        for id in claims {
            handoffs.push(record_claim_handoff(
                &tx,
                &list.payload,
                version_i64,
                removed_did,
                &id,
            )?);
        }
    }
    // Cards show the new co-instructors at once; peers learn them from the
    // course's next published document.
    store_co_instructors(
        &tx,
        course_id,
        &teaching_roster(&tx, &expected_owner, Some(list)),
    )?;
    if !list
        .payload
        .entries
        .iter()
        .any(|entry| entry.role == CourseStaffRole::TeachingAssistant)
    {
        tx.execute(
            "UPDATE plugin_irl_submissions SET reviewer_did = ?1
             WHERE course_id = ?2 AND status = 'pending' AND reviewer_did IS NULL",
            params![expected_owner.as_str(), course_id],
        )?;
    }
    tx.commit()?;
    Ok(handoffs)
}

/// Appoint or update a course staff member (including toggling grade-release
/// delegation for a named TA). Signed by the course owner with a strictly rising
/// version number.
pub fn set_staff_member(
    conn: &Connection,
    owner_key: &HybridSigningKey,
    course_id: &str,
    staff_did: &str,
    role: CourseStaffRole,
    can_release_grades: bool,
) -> Result<CourseStaffList, StaffAuthError> {
    let required_action = match role {
        CourseStaffRole::CoInstructor => StaffAction::ManageCoInstructors,
        CourseStaffRole::TeachingAssistant => StaffAction::ManageTeachingAssistants,
        CourseStaffRole::Owner => {
            return Err(StaffAuthError::InvalidStaffChange(
                "cannot appoint another course owner".into(),
            ));
        }
    };

    let owner_did = verify_owner_for_mutation(conn, course_id, owner_key, required_action)?;
    let target_did = parse_short_did(staff_did)
        .map_err(|_| StaffAuthError::InvalidDid(staff_did.to_string()))?;
    if target_did == owner_did {
        return Err(StaffAuthError::InvalidStaffChange(
            "course owner cannot be modified through staff grants".into(),
        ));
    }

    let existing = get_staff_list_for_owner(conn, course_id, &owner_did)?;
    let next_version = existing
        .as_ref()
        .map_or(1, |list| list.payload.version.saturating_add(1));
    let now = chrono::Utc::now().to_rfc3339();

    let mut entries = existing
        .map(|list| list.payload.entries)
        .unwrap_or_default();
    let effective_release = match role {
        CourseStaffRole::CoInstructor | CourseStaffRole::Owner => true,
        CourseStaffRole::TeachingAssistant => can_release_grades,
    };

    if let Some(entry) = entries.iter_mut().find(|e| e.staff_did == target_did) {
        entry.role = role;
        entry.can_release_grades = effective_release;
        entry.granted_at = now.clone();
    } else {
        entries.push(CourseStaffEntry {
            staff_did: target_did,
            role,
            can_release_grades: effective_release,
            granted_at: now.clone(),
        });
    }
    entries.sort_by(|a, b| a.staff_did.as_str().cmp(b.staff_did.as_str()));

    let payload = CourseStaffListPayload {
        format_version: COURSE_STAFF_LIST_FORMAT_VERSION,
        course_id: course_id.to_string(),
        owner_did: owner_did.clone(),
        version: next_version,
        updated_at: now,
        entries,
    };
    let signed = sign_course_staff_list(payload, owner_key)?;
    apply_signed_staff_list(conn, &signed)?;
    Ok(signed)
}

/// Remove a staff member from `course_id`, bumping the signed list version and
/// handing any open claims back to the course owner with preserved history.
pub fn remove_staff_member(
    conn: &Connection,
    owner_key: &HybridSigningKey,
    course_id: &str,
    staff_did: &str,
) -> Result<(CourseStaffList, Vec<CourseStaffHandoff>), StaffAuthError> {
    let owner_did = verify_owner_for_mutation(
        conn,
        course_id,
        owner_key,
        StaffAction::ManageTeachingAssistants,
    )?;
    let target_did = parse_short_did(staff_did)
        .map_err(|_| StaffAuthError::InvalidDid(staff_did.to_string()))?;
    if target_did == owner_did {
        return Err(StaffAuthError::InvalidStaffChange(
            "course owner cannot be removed from their own course".into(),
        ));
    }

    let existing = get_staff_list_for_owner(conn, course_id, &owner_did)?.ok_or_else(|| {
        StaffAuthError::InvalidStaffChange("staff member is not appointed on this course".into())
    })?;

    let mut entries = existing.payload.entries;
    let before = entries.len();
    entries.retain(|entry| entry.staff_did != target_did);
    if entries.len() == before {
        return Err(StaffAuthError::InvalidStaffChange(
            "staff member is not appointed on this course".into(),
        ));
    }

    let now = chrono::Utc::now().to_rfc3339();
    let payload = CourseStaffListPayload {
        format_version: COURSE_STAFF_LIST_FORMAT_VERSION,
        course_id: course_id.to_string(),
        owner_did: owner_did.clone(),
        version: existing.payload.version.saturating_add(1),
        updated_at: now,
        entries,
    };
    let signed = sign_course_staff_list(payload, owner_key)?;
    let handoffs = apply_signed_staff_list(conn, &signed)?;
    Ok((signed, handoffs))
}

/// Evaluate `actor_did`'s verified capabilities on `course_id`.
///
/// Honors solo-author fallback: if no staff list exists, the course owner holds
/// full [`CourseStaffRole::Owner`] capabilities and everyone else holds none.
pub fn capabilities_for_actor(
    conn: &Connection,
    course_id: &str,
    actor_did: &str,
) -> Result<StaffCapabilities, StaffAuthError> {
    let actor = parse_short_did(actor_did)
        .map_err(|_| StaffAuthError::InvalidDid(actor_did.to_string()))?;
    let owner_did = match resolve_course_owner_did(conn, course_id) {
        Ok(did) => did,
        Err(StaffAuthError::CourseOwnerUnknown(_)) => return Ok(StaffCapabilities::none()),
        Err(err) => return Err(err),
    };
    let list = read_staff_list(conn, course_id)?;
    let verified = list
        .as_ref()
        .map(|doc| verify_course_staff_list(doc, course_id, &owner_did, None))
        .transpose()?;
    Ok(evaluate_capabilities(&owner_did, verified, &actor))
}

/// Enforce that `actor_did` currently holds authority to perform
/// `required_action` on `course_id`.
pub fn verify_staff_action(
    conn: &Connection,
    course_id: &str,
    actor_did: &str,
    required_action: StaffAction,
) -> Result<StaffCapabilities, StaffAuthError> {
    let caps = capabilities_for_actor(conn, course_id, actor_did)?;
    if caps.allows(required_action) {
        Ok(caps)
    } else {
        Err(StaffAuthError::Unauthorized {
            course_id: course_id.to_string(),
            actor_did: actor_did.to_string(),
            action: required_action,
        })
    }
}

/// Re-check current persisted grants whenever a queued offline staff decision
/// arrives. Rejects decisions from a removed TA and un-delegated grade releases.
pub fn recheck_queued_staff_decision(
    conn: &Connection,
    course_id: &str,
    reviewer_did: &str,
    is_grade_release: bool,
) -> Result<StaffCapabilities, StaffAuthError> {
    let action = if is_grade_release {
        StaffAction::ReleaseGrade
    } else {
        StaffAction::ReviewDecision
    };
    verify_staff_action(conn, course_id, reviewer_did, action)
}

/// List every course on which `actor_did` holds verified owner or staff
/// authority.
pub fn list_courses_for_staff(
    conn: &Connection,
    actor_did: &str,
) -> Result<Vec<CourseStaffMembership>, StaffAuthError> {
    parse_short_did(actor_did).map_err(|_| StaffAuthError::InvalidDid(actor_did.to_string()))?;
    let local_did = SettingsStore::get(conn, keys::IDENTITY_LOCAL_DID);
    let is_local_actor = i64::from(!local_did.is_empty() && local_did == actor_did);

    let candidates: Vec<(String, String)> = {
        let mut stmt = conn.prepare(
            "SELECT DISTINCT c.id, c.title \
                 FROM courses c \
                 LEFT JOIN local_identity li ON li.id = 1 \
                 LEFT JOIN course_staff_grants g \
                   ON g.course_id = c.id AND g.staff_did = ?1 \
                 WHERE c.creator_did = ?1 \
                    OR (c.creator_did IS NULL AND ?2 = 1 AND c.author_address = li.stake_address) \
                    OR g.staff_did IS NOT NULL \
                 ORDER BY c.title ASC, c.id ASC",
        )?;
        let rows = stmt
            .query_map(params![actor_did, is_local_actor], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        rows
    };

    let mut memberships = Vec::new();
    for (course_id, course_title) in candidates {
        let owner_did = match resolve_course_owner_did(conn, &course_id) {
            Ok(did) => did,
            Err(StaffAuthError::CourseOwnerUnknown(_)) => continue,
            Err(err) => return Err(err),
        };
        let caps = capabilities_for_actor(conn, &course_id, actor_did)?;
        if caps.role.is_some() {
            memberships.push(CourseStaffMembership {
                course_id,
                course_title,
                owner_did: owner_did.as_str().to_string(),
                capabilities: caps,
            });
        }
    }
    Ok(memberships)
}

/// All `course_id`s on which `actor_did` currently holds `can_review` authority.
pub fn authorized_review_course_ids(
    conn: &Connection,
    actor_did: &str,
) -> Result<Vec<String>, StaffAuthError> {
    let memberships = list_courses_for_staff(conn, actor_did)?;
    Ok(memberships
        .into_iter()
        .filter(|m| m.capabilities.can_review)
        .map(|m| m.course_id)
        .collect())
}

/// Determine where unclaimed review work for `course_id` routes.
///
/// Solo-author fallback: when no teaching assistants exist on the course, unclaimed
/// work routes directly to the course owner automatically.
pub fn resolve_unclaimed_owner(
    conn: &Connection,
    course_id: &str,
) -> Result<UnclaimedRouting, StaffAuthError> {
    let owner_did = resolve_course_owner_did(conn, course_id)?;
    let staff_list = get_staff_list_for_owner(conn, course_id, &owner_did)?;
    let has_tas = staff_list.as_ref().is_some_and(|list| {
        list.payload
            .entries
            .iter()
            .any(|entry| entry.role == CourseStaffRole::TeachingAssistant)
    });
    let active_staff_dids: Vec<String> = staff_list
        .map(|list| {
            list.payload
                .entries
                .into_iter()
                .filter(|entry| entry.staff_did != owner_did)
                .map(|entry| entry.staff_did.as_str().to_string())
                .collect()
        })
        .unwrap_or_default();

    if !has_tas {
        Ok(UnclaimedRouting::CourseOwner {
            owner_did: owner_did.as_str().to_string(),
        })
    } else {
        Ok(UnclaimedRouting::StaffPool {
            owner_did: owner_did.as_str().to_string(),
            active_staff_dids,
        })
    }
}

/// Persist a single staff departure / claim handoff record.
fn record_claim_handoff(
    conn: &Connection,
    list: &CourseStaffListPayload,
    version_i64: i64,
    removed_did: &str,
    attempt_id: &str,
) -> Result<CourseStaffHandoff, StaffAuthError> {
    let id = entity_id(&[
        "course-staff-handoff",
        &list.course_id,
        attempt_id,
        &list.version.to_string(),
    ]);
    conn.execute(
        "INSERT INTO course_staff_handoffs
         (id, course_id, from_staff_did, to_owner_did, attempt_id, reason, list_version, handed_off_at)
         VALUES (?1, ?2, ?3, ?4, ?5, 'staff_removed', ?6, ?7)",
        params![
            id, list.course_id, removed_did, list.owner_did.as_str(),
            attempt_id, version_i64, list.updated_at,
        ],
    )?;
    Ok(CourseStaffHandoff {
        id,
        course_id: list.course_id.clone(),
        from_staff_did: removed_did.to_string(),
        to_owner_did: list.owner_did.as_str().to_string(),
        attempt_id: Some(attempt_id.to_string()),
        reason: "staff_removed".into(),
        list_version: list.version,
        handed_off_at: list.updated_at.clone(),
    })
}

/// Read preserved staff handoff history for `course_id`, oldest first.
pub fn list_handoffs(
    conn: &Connection,
    course_id: &str,
    actor_did: &str,
) -> Result<Vec<CourseStaffHandoff>, StaffAuthError> {
    verify_staff_action(conn, course_id, actor_did, StaffAction::ListQueue)?;
    let mut stmt = conn.prepare(
        "SELECT id, course_id, from_staff_did, to_owner_did, attempt_id, \
                    reason, list_version, handed_off_at \
             FROM course_staff_handoffs \
             WHERE course_id = ?1 \
             ORDER BY handed_off_at ASC, id ASC",
    )?;
    let rows = stmt
        .query_map(params![course_id], |row| {
            let version: i64 = row.get(6)?;
            Ok(CourseStaffHandoff {
                id: row.get(0)?,
                course_id: row.get(1)?,
                from_staff_did: row.get(2)?,
                to_owner_did: row.get(3)?,
                attempt_id: row.get(4)?,
                reason: row.get(5)?,
                list_version: u64::try_from(version)
                    .map_err(|_| rusqlite::Error::IntegralValueOutOfRange(6, version))?,
                handed_off_at: row.get(7)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::did::test_did as derive_did_key;
    use ed25519_dalek::SigningKey;
    use rusqlite::params;

    use crate::db::Database;
    use crate::settings::{registry::keys, SettingsStore};

    fn test_db() -> Database {
        let db = Database::open_in_memory().expect("in-memory db");
        db.run_migrations().expect("run migrations");
        db
    }

    fn key(seed: u8) -> SigningKey {
        SigningKey::from_bytes(&[seed; 32])
    }

    fn seed_local_identity(db: &Database, stake: &str, did: &str) {
        db.conn()
            .execute(
                "INSERT OR REPLACE INTO local_identity (id, stake_address, payment_address) \
                 VALUES (1, ?1, 'addr_test1q')",
                params![stake],
            )
            .unwrap();
        SettingsStore::set(db.conn(), keys::IDENTITY_LOCAL_DID, did.to_string()).unwrap();
    }

    fn seed_course(
        db: &Database,
        id: &str,
        title: &str,
        author_addr: &str,
        creator_did: Option<&str>,
    ) {
        db.conn()
            .execute(
                "INSERT INTO courses (id, title, author_address, creator_did, status) \
                 VALUES (?1, ?2, ?3, ?4, 'published')",
                params![id, title, author_addr, creator_did],
            )
            .unwrap();
    }

    /// The public roster is the owner plus co-instructors of the list the
    /// owner signed; teaching assistants stay staff-only, and nobody else can
    /// change who is on it.
    #[test]
    fn public_roster_lists_owner_and_co_instructors_but_never_assistants() {
        let db = test_db();
        let (owner_key, co_key, ta_key, outsider_key) = (key(30), key(31), key(32), key(33));
        let owner_did = derive_did_key(&owner_key);
        let co_did = derive_did_key(&co_key);
        let ta_did = derive_did_key(&ta_key);
        seed_local_identity(&db, "stake_owner", owner_did.as_str());
        db.conn()
            .execute(
                "UPDATE local_identity SET display_name = 'Asha Rao', username = 'asha'",
                [],
            )
            .unwrap();
        db.conn()
            .execute(
                "INSERT INTO peer_profiles (did, username, display_name, visibility) VALUES
                 (?1, 'tom', 'Tom Lee', 'public'), (?2, 'tara', 'Tara', 'public')",
                params![co_did.as_str(), ta_did.as_str()],
            )
            .unwrap();
        seed_course(
            &db,
            "course-team",
            "Team",
            "stake_owner",
            Some(owner_did.as_str()),
        );

        let solo = public_teaching_roster(db.conn(), "course-team", &owner_did);
        assert_eq!(solo.len(), 1);
        assert_eq!(solo[0].role, TeachingRole::Owner);
        assert_eq!(solo[0].display_name.as_deref(), Some("Asha Rao"));

        let owner = crate::crypto::did::test_hybrid(&owner_key);
        for (did, role) in [
            (&co_did, CourseStaffRole::CoInstructor),
            (&ta_did, CourseStaffRole::TeachingAssistant),
        ] {
            set_staff_member(db.conn(), &owner, "course-team", did.as_str(), role, false).unwrap();
        }
        let roster = public_teaching_roster(db.conn(), "course-team", &owner_did);
        let people: Vec<(&str, TeachingRole, Option<&str>)> = roster
            .iter()
            .map(|m| (m.did.as_str(), m.role, m.display_name.as_deref()))
            .collect();
        assert_eq!(
            people,
            vec![
                (owner_did.as_str(), TeachingRole::Owner, Some("Asha Rao")),
                (co_did.as_str(), TeachingRole::CoInstructor, Some("Tom Lee")),
            ]
        );
        crate::domain::people::validate_teaching_roster(&roster, Some(owner_did.as_str())).unwrap();

        // The course row cards read from follows the staff list.
        let stored: String = db
            .conn()
            .query_row(
                "SELECT co_instructors_json FROM courses WHERE id = 'course-team'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        let stored: Vec<people::PersonRef> = serde_json::from_str(&stored).unwrap();
        assert_eq!(stored.len(), 1);
        assert_eq!(stored[0].did.as_deref(), Some(co_did.as_str()));
        assert_eq!(stored[0].username.as_deref(), Some("tom"));

        // Someone other than the owner cannot add themselves to the roster.
        let outsider = crate::crypto::did::test_hybrid(&outsider_key);
        let outsider_did = derive_did_key(&outsider_key);
        assert!(set_staff_member(
            db.conn(),
            &outsider,
            "course-team",
            outsider_did.as_str(),
            CourseStaffRole::CoInstructor,
            false,
        )
        .is_err());
        // A roster built for anyone but the signing owner leaves the list out.
        let forged = public_teaching_roster(db.conn(), "course-team", &outsider_did);
        assert_eq!(forged.len(), 1);
        assert!(public_teaching_roster(db.conn(), "course-team", &owner_did)
            .iter()
            .all(|m| m.did != outsider_did.as_str() && m.did != ta_did.as_str()));
    }

    #[test]
    fn solo_author_has_full_authority_and_receives_unclaimed_work_without_staff_list() {
        let db = test_db();
        let owner_key = key(1);
        let outsider_key = key(2);
        let owner_did = derive_did_key(&owner_key);
        let outsider_did = derive_did_key(&outsider_key);

        seed_local_identity(&db, "stake_owner", owner_did.as_str());
        // Locally authored course with creator_did = None (not yet published to catalog)
        seed_course(&db, "course-solo", "Solo Course", "stake_owner", None);

        assert!(get_staff_list(db.conn(), "course-solo").unwrap().is_none());

        let owner_caps =
            capabilities_for_actor(db.conn(), "course-solo", owner_did.as_str()).unwrap();
        assert_eq!(owner_caps.role, Some(CourseStaffRole::Owner));
        assert!(owner_caps.can_review);
        assert!(owner_caps.can_manage_staff);
        assert!(owner_caps.can_manage_co_instructors);
        assert!(owner_caps.can_release_grades);

        assert!(set_staff_member(
            db.conn(),
            &crate::crypto::did::test_hybrid(&outsider_key),
            "course-solo",
            outsider_did.as_str(),
            CourseStaffRole::TeachingAssistant,
            true
        )
        .is_err());

        // Solo author passes every staff action check.
        assert!(verify_staff_action(
            db.conn(),
            "course-solo",
            owner_did.as_str(),
            StaffAction::ReleaseGrade
        )
        .is_ok());

        // Unrelated learner is denied even on a published (public) course.
        assert!(matches!(
            verify_staff_action(
                db.conn(),
                "course-solo",
                outsider_did.as_str(),
                StaffAction::ListQueue
            ),
            Err(StaffAuthError::Unauthorized { .. })
        ));
        assert!(matches!(
            verify_staff_action(
                db.conn(),
                "course-solo",
                outsider_did.as_str(),
                StaffAction::ReadEvidence
            ),
            Err(StaffAuthError::Unauthorized { .. })
        ));

        // Unclaimed work routes automatically to the course owner.
        assert_eq!(
            resolve_unclaimed_owner(db.conn(), "course-solo").unwrap(),
            UnclaimedRouting::CourseOwner {
                owner_did: owner_did.as_str().to_string(),
            }
        );

        let my_courses = list_courses_for_staff(db.conn(), owner_did.as_str()).unwrap();
        assert_eq!(my_courses.len(), 1);
        assert_eq!(my_courses[0].course_id, "course-solo");
    }

    #[test]
    fn author_appoints_delegates_and_removes_ta_with_handoff_history_and_recheck() {
        let db = test_db();
        let owner_key = key(10);
        let ta_key = key(11);
        let other_course_ta_key = key(12);
        let owner_did = derive_did_key(&owner_key);
        let ta_did = derive_did_key(&ta_key);
        let other_course_ta_did = derive_did_key(&other_course_ta_key);

        seed_local_identity(&db, "stake_owner", owner_did.as_str());
        seed_course(
            &db,
            "course-1",
            "Course One",
            "stake_owner",
            Some(owner_did.as_str()),
        );
        seed_course(
            &db,
            "course-2",
            "Course Two",
            "stake_owner",
            Some(owner_did.as_str()),
        );

        // Appoint TA on course-1 without grade release delegation.
        let list_v1 = set_staff_member(
            db.conn(),
            &crate::crypto::did::test_hybrid(&owner_key),
            "course-1",
            ta_did.as_str(),
            CourseStaffRole::TeachingAssistant,
            false,
        )
        .expect("appoint TA");
        assert_eq!(list_v1.payload.version, 1);

        // Appoint different TA on course-2.
        set_staff_member(
            db.conn(),
            &crate::crypto::did::test_hybrid(&owner_key),
            "course-2",
            other_course_ta_did.as_str(),
            CourseStaffRole::TeachingAssistant,
            true,
        )
        .expect("appoint TA on course-2");

        // TA on course-1 can review/read/claim on course-1, cannot release grades yet.
        assert!(verify_staff_action(
            db.conn(),
            "course-1",
            ta_did.as_str(),
            StaffAction::ReadEvidence
        )
        .is_ok());
        assert!(verify_staff_action(
            db.conn(),
            "course-1",
            ta_did.as_str(),
            StaffAction::ClaimAttempt
        )
        .is_ok());
        assert!(
            recheck_queued_staff_decision(db.conn(), "course-1", ta_did.as_str(), false).is_ok()
        );
        assert!(matches!(
            recheck_queued_staff_decision(db.conn(), "course-1", ta_did.as_str(), true),
            Err(StaffAuthError::Unauthorized { .. })
        ));

        // TA from course-2 is denied on course-1 (strict course scoping).
        assert!(matches!(
            verify_staff_action(
                db.conn(),
                "course-1",
                other_course_ta_did.as_str(),
                StaffAction::ListQueue
            ),
            Err(StaffAuthError::Unauthorized { .. })
        ));
        assert!(matches!(
            verify_staff_action(
                db.conn(),
                "course-1",
                other_course_ta_did.as_str(),
                StaffAction::ReadEvidence
            ),
            Err(StaffAuthError::Unauthorized { .. })
        ));

        // Non-owner TA cannot modify staff list.
        assert!(set_staff_member(
            db.conn(),
            &crate::crypto::did::test_hybrid(&ta_key),
            "course-1",
            other_course_ta_did.as_str(),
            CourseStaffRole::TeachingAssistant,
            false,
        )
        .is_err());

        // Delegate grade-release authority to TA on course-1 -> version rises to 2.
        let list_v2 = set_staff_member(
            db.conn(),
            &crate::crypto::did::test_hybrid(&owner_key),
            "course-1",
            ta_did.as_str(),
            CourseStaffRole::TeachingAssistant,
            true,
        )
        .expect("delegate grade release");
        assert_eq!(list_v2.payload.version, 2);
        assert!(
            recheck_queued_staff_decision(db.conn(), "course-1", ta_did.as_str(), true).is_ok()
        );

        // Routing with active TA uses StaffPool.
        assert_eq!(
            resolve_unclaimed_owner(db.conn(), "course-1").unwrap(),
            UnclaimedRouting::StaffPool {
                owner_did: owner_did.as_str().to_string(),
                active_staff_dids: vec![ta_did.as_str().to_string()],
            }
        );

        let attempt = crate::plugins::irl_review::submit(
            &db,
            "irl",
            None,
            None,
            Some("course-1"),
            "learner",
            "{}",
            "[]",
            None,
        )
        .unwrap();
        crate::plugins::irl_review::read_submission(&db, ta_did.as_str(), &attempt, true)
            .unwrap()
            .unwrap();

        let waiting = crate::plugins::irl_review::submit(
            &db,
            "irl",
            None,
            None,
            Some("course-1"),
            "second learner",
            "{}",
            "[]",
            None,
        )
        .unwrap();

        // Remove the TA -> version rises to 3, open claim returns to owner, handoff recorded!
        let (list_v3, handoffs) = remove_staff_member(
            db.conn(),
            &crate::crypto::did::test_hybrid(&owner_key),
            "course-1",
            ta_did.as_str(),
        )
        .expect("remove TA");
        assert_eq!(list_v3.payload.version, 3);
        assert!(list_v3.payload.entries.is_empty());
        assert_eq!(handoffs.len(), 1);
        assert_eq!(handoffs[0].attempt_id.as_deref(), Some(attempt.as_str()));
        assert_eq!(handoffs[0].from_staff_did, ta_did.as_str());
        assert_eq!(handoffs[0].to_owner_did, owner_did.as_str());
        assert_eq!(handoffs[0].list_version, 3);

        // Open submission is now routed to owner's queue.
        let handed_back =
            crate::plugins::irl_review::read_submission(&db, owner_did.as_str(), &attempt, false)
                .unwrap()
                .unwrap();
        assert_eq!(
            handed_back.reviewer_did.as_deref(),
            Some(owner_did.as_str())
        );

        let previously_unclaimed =
            crate::plugins::irl_review::read_submission(&db, owner_did.as_str(), &waiting, false)
                .unwrap()
                .unwrap();
        assert_eq!(
            previously_unclaimed.reviewer_did.as_deref(),
            Some(owner_did.as_str())
        );

        // Handoff history is persisted.
        let saved_handoffs = list_handoffs(db.conn(), "course-1", owner_did.as_str()).unwrap();
        assert_eq!(saved_handoffs.len(), 1);
        assert_eq!(
            saved_handoffs[0].attempt_id.as_deref(),
            Some(attempt.as_str())
        );

        // Removed TA is denied immediately on reads, claims, and queued offline decisions!
        assert!(matches!(
            verify_staff_action(
                db.conn(),
                "course-1",
                ta_did.as_str(),
                StaffAction::ReadEvidence
            ),
            Err(StaffAuthError::Unauthorized { .. })
        ));
        assert!(matches!(
            recheck_queued_staff_decision(db.conn(), "course-1", ta_did.as_str(), false),
            Err(StaffAuthError::Unauthorized { .. })
        ));
        assert!(matches!(
            recheck_queued_staff_decision(db.conn(), "course-1", ta_did.as_str(), true),
            Err(StaffAuthError::Unauthorized { .. })
        ));

        // Routing falls back to CourseOwner now that no TAs remain.
        assert_eq!(
            resolve_unclaimed_owner(db.conn(), "course-1").unwrap(),
            UnclaimedRouting::CourseOwner {
                owner_did: owner_did.as_str().to_string(),
            }
        );

        // Replaying stale version v2 via apply_signed_staff_list is refused!
        assert!(matches!(
            apply_signed_staff_list(db.conn(), &list_v2),
            Err(StaffAuthError::Verification(
                CourseStaffError::StaleVersion {
                    version: 2,
                    previous: 3
                }
            ))
        ));
    }
}
