//! Course-scoped staff lists, signature verification, and role capabilities.
//!
//! Pure, I/O-free verification and authorization rules for owner-signed,
//! rising-version [`CourseStaffList`] documents.

use ed25519_dalek::{Signature, Signer, VerifyingKey};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::did::{parse_did, Did, IdentityPublicKeys};
use crate::json::{decode_untrusted, JsonLimits, UntrustedJsonError};
use crate::time::rfc3339_to_unix;
use crate::vc::sign::HybridSigningKey;

pub const COURSE_STAFF_LIST_FORMAT_VERSION: u32 = 1;
pub const MAX_COURSE_STAFF_ENTRIES: usize = 64;
pub const MAX_COURSE_STAFF_LIST_BYTES: usize = 64 * 1024;

const MAX_IDENTIFIER_BYTES: usize = 256;
const STAFF_LIST_DOMAIN: &[u8] = b"alexandria/course-staff-list/v1\x00";

/// Structural limits for an untrusted course staff list document.
pub const COURSE_STAFF_LIST_JSON_LIMITS: JsonLimits = JsonLimits {
    max_bytes: MAX_COURSE_STAFF_LIST_BYTES,
    max_depth: 6,
    max_array_len: MAX_COURSE_STAFF_ENTRIES,
    max_object_entries: 16,
    max_string_bytes: 16 * 1024,
};

/// Decode untrusted JSON bytes into a [`CourseStaffList`] under explicit limits.
/// The result is not yet cryptographically verified.
pub fn decode_course_staff_list(bytes: &[u8]) -> Result<CourseStaffList, UntrustedJsonError> {
    decode_untrusted(bytes, &COURSE_STAFF_LIST_JSON_LIMITS)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CourseStaffRole {
    Owner,
    CoInstructor,
    TeachingAssistant,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CourseStaffEntry {
    pub staff_did: Did,
    pub role: CourseStaffRole,
    /// Optional per-course grade-release delegation (meaningful for
    /// TeachingAssistant; Owner and CoInstructor always hold release authority).
    #[serde(default)]
    pub can_release_grades: bool,
    pub granted_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CourseStaffListPayload {
    pub format_version: u32,
    pub course_id: String,
    pub owner_did: Did,
    pub version: u64,
    pub updated_at: String,
    pub entries: Vec<CourseStaffEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CourseStaffList {
    pub payload: CourseStaffListPayload,
    pub owner_public_key_hex: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner_did_document: Option<String>,
    pub signature_hex: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct StaffCapabilities {
    pub role: Option<CourseStaffRole>,
    pub can_review: bool,
    pub can_manage_staff: bool,
    pub can_manage_co_instructors: bool,
    pub can_release_grades: bool,
    pub can_edit_course: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StaffAction {
    ListQueue,
    ReadEvidence,
    ClaimAttempt,
    ReviewDecision,
    ReleaseGrade,
    ManageTeachingAssistants,
    ManageCoInstructors,
    EditCourse,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum CourseStaffError {
    #[error("unsupported course staff list format version: {0}")]
    UnsupportedFormatVersion(u32),
    #[error("invalid course staff list: {0}")]
    InvalidList(String),
    #[error("course staff list is for course '{actual}', expected '{expected}'")]
    CourseMismatch { expected: String, actual: String },
    #[error("signer is not the course owner")]
    NotCourseOwner,
    #[error("owner DID does not match Ed25519 public key")]
    OwnerIdentityMismatch,
    #[error("stale course staff list version {version} (must be greater than {previous})")]
    StaleVersion { version: u64, previous: u64 },
    #[error("invalid Ed25519 public key")]
    InvalidPublicKey,
    #[error("invalid Ed25519 signature")]
    InvalidSignature,
    #[error("course staff list exceeds {MAX_COURSE_STAFF_LIST_BYTES} bytes")]
    TooLarge,
    #[error("failed to canonicalize course staff list: {0}")]
    Canonicalization(String),
    #[error("actor is not authorized for action {0:?}")]
    Unauthorized(StaffAction),
}

impl CourseStaffListPayload {
    pub fn validate(&self) -> Result<(), CourseStaffError> {
        if self.format_version != COURSE_STAFF_LIST_FORMAT_VERSION {
            return Err(CourseStaffError::UnsupportedFormatVersion(
                self.format_version,
            ));
        }
        validate_identifier(&self.course_id)?;
        parse_did(self.owner_did.as_str())
            .map_err(|_| CourseStaffError::InvalidList("invalid owner DID".into()))?;
        if !(1..=crate::governance::MAX_JCS_SAFE_INTEGER).contains(&self.version) {
            return Err(CourseStaffError::InvalidList(
                "version must be a positive JSON-safe integer".into(),
            ));
        }
        if rfc3339_to_unix(&self.updated_at).is_none() {
            return Err(CourseStaffError::InvalidList(
                "updated_at must be a valid RFC-3339 timestamp".into(),
            ));
        }
        if self.entries.len() > MAX_COURSE_STAFF_ENTRIES {
            return Err(CourseStaffError::InvalidList(format!(
                "entries must contain at most {MAX_COURSE_STAFF_ENTRIES} items"
            )));
        }

        let mut previous_did: Option<&str> = None;
        for entry in &self.entries {
            parse_did(entry.staff_did.as_str())
                .map_err(|_| CourseStaffError::InvalidList("invalid staff DID".into()))?;
            if previous_did.is_some_and(|prev| prev >= entry.staff_did.as_str()) {
                return Err(CourseStaffError::InvalidList(
                    "entries must be uniquely sorted by staff_did".into(),
                ));
            }
            previous_did = Some(entry.staff_did.as_str());

            if entry.role == CourseStaffRole::Owner && entry.staff_did != self.owner_did {
                return Err(CourseStaffError::InvalidList(
                    "only the course owner may hold the owner role".into(),
                ));
            }
            if entry.staff_did == self.owner_did && entry.role != CourseStaffRole::Owner {
                return Err(CourseStaffError::InvalidList(
                    "course owner cannot be assigned a non-owner role".into(),
                ));
            }
            if rfc3339_to_unix(&entry.granted_at).is_none() {
                return Err(CourseStaffError::InvalidList(
                    "entry granted_at must be a valid RFC-3339 timestamp".into(),
                ));
            }
        }
        Ok(())
    }
}

pub fn sign_course_staff_list(
    payload: CourseStaffListPayload,
    owner_key: &HybridSigningKey,
) -> Result<CourseStaffList, CourseStaffError> {
    payload.validate()?;
    if owner_key.short_did() != &payload.owner_did {
        return Err(CourseStaffError::NotCourseOwner);
    }
    let signing_bytes = staff_list_signing_bytes(&payload)?;
    let signature = owner_key.ed25519().sign(&signing_bytes);
    let list = CourseStaffList {
        payload,
        owner_public_key_hex: hex::encode(owner_key.ed25519().verifying_key().as_bytes()),
        owner_did_document: Some(owner_key.long_did().0.clone()),
        signature_hex: hex::encode(signature.to_bytes()),
    };
    let encoded = serde_json_canonicalizer::to_vec(&list)
        .map_err(|error| CourseStaffError::Canonicalization(error.to_string()))?;
    if encoded.len() > MAX_COURSE_STAFF_LIST_BYTES {
        return Err(CourseStaffError::TooLarge);
    }
    Ok(list)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VerifiedCourseStaffList<'a>(&'a CourseStaffList);

pub fn verify_course_staff_list<'a>(
    list: &'a CourseStaffList,
    expected_course_id: &str,
    expected_owner_did: &Did,
    previous_version: Option<u64>,
) -> Result<VerifiedCourseStaffList<'a>, CourseStaffError> {
    list.payload.validate()?;
    if list.payload.course_id != expected_course_id {
        return Err(CourseStaffError::CourseMismatch {
            expected: expected_course_id.to_string(),
            actual: list.payload.course_id.clone(),
        });
    }
    if list.payload.owner_did != *expected_owner_did {
        return Err(CourseStaffError::NotCourseOwner);
    }
    if let Some(prev) = previous_version {
        if list.payload.version <= prev {
            return Err(CourseStaffError::StaleVersion {
                version: list.payload.version,
                previous: prev,
            });
        }
    }

    let encoded = serde_json_canonicalizer::to_vec(list)
        .map_err(|error| CourseStaffError::Canonicalization(error.to_string()))?;
    if encoded.len() > MAX_COURSE_STAFF_LIST_BYTES {
        return Err(CourseStaffError::TooLarge);
    }

    let vk = decode_verifying_key(&list.owner_public_key_hex)?;
    let identity = IdentityPublicKeys::resolve_from_did_or_doc(
        &list.payload.owner_did,
        list.owner_did_document.as_deref(),
    )
    .map_err(|_| CourseStaffError::OwnerIdentityMismatch)?;
    if identity.ed25519 != vk {
        return Err(CourseStaffError::OwnerIdentityMismatch);
    }

    let signature = decode_signature(&list.signature_hex)?;
    let signing_bytes = staff_list_signing_bytes(&list.payload)?;
    vk.verify_strict(&signing_bytes, &signature)
        .map_err(|_| CourseStaffError::InvalidSignature)?;
    Ok(VerifiedCourseStaffList(list))
}

impl StaffCapabilities {
    pub const fn none() -> Self {
        Self {
            role: None,
            can_review: false,
            can_manage_staff: false,
            can_manage_co_instructors: false,
            can_release_grades: false,
            can_edit_course: false,
        }
    }

    pub const fn for_role(role: CourseStaffRole, can_release_grades: bool) -> Self {
        match role {
            CourseStaffRole::Owner => Self {
                role: Some(CourseStaffRole::Owner),
                can_review: true,
                can_manage_staff: true,
                can_manage_co_instructors: true,
                can_release_grades: true,
                can_edit_course: true,
            },
            CourseStaffRole::CoInstructor => Self {
                role: Some(CourseStaffRole::CoInstructor),
                can_review: true,
                can_manage_staff: true,
                can_manage_co_instructors: false,
                can_release_grades: true,
                can_edit_course: true,
            },
            CourseStaffRole::TeachingAssistant => Self {
                role: Some(CourseStaffRole::TeachingAssistant),
                can_review: true,
                can_manage_staff: false,
                can_manage_co_instructors: false,
                can_release_grades,
                can_edit_course: false,
            },
        }
    }

    pub const fn allows(&self, action: StaffAction) -> bool {
        match action {
            StaffAction::ListQueue
            | StaffAction::ReadEvidence
            | StaffAction::ClaimAttempt
            | StaffAction::ReviewDecision => self.can_review,
            StaffAction::ReleaseGrade => self.can_release_grades,
            StaffAction::ManageTeachingAssistants => self.can_manage_staff,
            StaffAction::ManageCoInstructors => self.can_manage_co_instructors,
            StaffAction::EditCourse => self.can_edit_course,
        }
    }
}

pub fn evaluate_capabilities(
    owner_did: &Did,
    staff_list: Option<VerifiedCourseStaffList<'_>>,
    actor_did: &Did,
) -> StaffCapabilities {
    if actor_did == owner_did {
        return StaffCapabilities::for_role(CourseStaffRole::Owner, true);
    }
    let Some(VerifiedCourseStaffList(list)) = staff_list else {
        return StaffCapabilities::none();
    };
    if &list.payload.owner_did != owner_did {
        return StaffCapabilities::none();
    }
    match list
        .payload
        .entries
        .iter()
        .find(|entry| &entry.staff_did == actor_did)
    {
        Some(entry) if entry.role != CourseStaffRole::Owner => {
            StaffCapabilities::for_role(entry.role, entry.can_release_grades)
        }
        _ => StaffCapabilities::none(),
    }
}

pub fn authorize_staff_action(
    owner_did: &Did,
    staff_list: Option<VerifiedCourseStaffList<'_>>,
    actor_did: &Did,
    action: StaffAction,
) -> Result<StaffCapabilities, CourseStaffError> {
    let caps = evaluate_capabilities(owner_did, staff_list, actor_did);
    if caps.allows(action) {
        Ok(caps)
    } else {
        Err(CourseStaffError::Unauthorized(action))
    }
}

fn staff_list_signing_bytes(payload: &CourseStaffListPayload) -> Result<Vec<u8>, CourseStaffError> {
    let canonical = serde_json_canonicalizer::to_vec(payload)
        .map_err(|error| CourseStaffError::Canonicalization(error.to_string()))?;
    if canonical.len() > MAX_COURSE_STAFF_LIST_BYTES {
        return Err(CourseStaffError::TooLarge);
    }
    let mut bytes = Vec::with_capacity(STAFF_LIST_DOMAIN.len() + canonical.len());
    bytes.extend_from_slice(STAFF_LIST_DOMAIN);
    bytes.extend_from_slice(&canonical);
    Ok(bytes)
}

fn decode_verifying_key(encoded: &str) -> Result<VerifyingKey, CourseStaffError> {
    let bytes = decode_canonical_hex(encoded, 32).ok_or(CourseStaffError::InvalidPublicKey)?;
    let array: [u8; 32] = bytes
        .try_into()
        .map_err(|_| CourseStaffError::InvalidPublicKey)?;
    VerifyingKey::from_bytes(&array).map_err(|_| CourseStaffError::InvalidPublicKey)
}

fn decode_signature(encoded: &str) -> Result<Signature, CourseStaffError> {
    let bytes = decode_canonical_hex(encoded, 64).ok_or(CourseStaffError::InvalidSignature)?;
    let array: [u8; 64] = bytes
        .try_into()
        .map_err(|_| CourseStaffError::InvalidSignature)?;
    Ok(Signature::from_bytes(&array))
}

fn decode_canonical_hex(encoded: &str, bytes: usize) -> Option<Vec<u8>> {
    if encoded.len() != bytes * 2
        || !encoded
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return None;
    }
    hex::decode(encoded).ok()
}

fn validate_identifier(value: &str) -> Result<(), CourseStaffError> {
    if value.is_empty()
        || value.len() > MAX_IDENTIFIER_BYTES
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_graphic() && !byte.is_ascii_whitespace())
    {
        return Err(CourseStaffError::InvalidList(
            "course_id must be 1-256 printable ASCII bytes without whitespace".into(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::SigningKey;

    fn key(seed: u8) -> HybridSigningKey {
        HybridSigningKey::from_ed25519_derived(SigningKey::from_bytes(&[seed; 32]))
    }

    #[test]
    fn owner_can_sign_and_verify_staff_list_round_trip() {
        let owner_key = key(1);
        let ta_key = key(2);
        let co_key = key(3);
        let owner_did = owner_key.short_did().clone();
        let ta_did = ta_key.short_did().clone();
        let co_did = co_key.short_did().clone();

        let mut entries = vec![
            CourseStaffEntry {
                staff_did: ta_did,
                role: CourseStaffRole::TeachingAssistant,
                can_release_grades: false,
                granted_at: "2026-12-06T12:00:00Z".into(),
            },
            CourseStaffEntry {
                staff_did: co_did,
                role: CourseStaffRole::CoInstructor,
                can_release_grades: true,
                granted_at: "2026-12-06T12:01:00Z".into(),
            },
        ];
        entries.sort_by(|a, b| a.staff_did.as_str().cmp(b.staff_did.as_str()));

        let payload = CourseStaffListPayload {
            format_version: COURSE_STAFF_LIST_FORMAT_VERSION,
            course_id: "course-rust-101".into(),
            owner_did: owner_did.clone(),
            version: 1,
            updated_at: "2026-12-06T12:05:00Z".into(),
            entries,
        };

        let signed = sign_course_staff_list(payload, &owner_key).expect("sign staff list");
        let bytes = serde_json::to_vec(&signed).expect("serialize");
        let decoded = decode_course_staff_list(&bytes).expect("decode untrusted");
        assert_eq!(decoded, signed);
        verify_course_staff_list(&decoded, "course-rust-101", &owner_did, None)
            .expect("verify signed staff list");
    }

    fn signed_list(
        owner_key: &HybridSigningKey,
        course_id: &str,
        version: u64,
        mut entries: Vec<CourseStaffEntry>,
    ) -> CourseStaffList {
        entries.sort_by(|a, b| a.staff_did.as_str().cmp(b.staff_did.as_str()));
        let payload = CourseStaffListPayload {
            format_version: COURSE_STAFF_LIST_FORMAT_VERSION,
            course_id: course_id.into(),
            owner_did: owner_key.short_did().clone(),
            version,
            updated_at: "2026-12-06T12:05:00Z".into(),
            entries,
        };
        sign_course_staff_list(payload, owner_key).expect("sign")
    }

    #[test]
    fn rejects_tampered_signature_stale_version_wrong_course_and_non_owner_signer() {
        let owner_key = key(1);
        let impostor_key = key(9);
        let ta_key = key(2);
        let owner_did = owner_key.short_did().clone();
        let ta_did = ta_key.short_did().clone();

        let list = signed_list(
            &owner_key,
            "course-a",
            2,
            vec![CourseStaffEntry {
                staff_did: ta_did.clone(),
                role: CourseStaffRole::TeachingAssistant,
                can_release_grades: false,
                granted_at: "2026-12-06T12:00:00Z".into(),
            }],
        );

        // Tampered payload fails signature verification.
        let mut tampered = list.clone();
        tampered.payload.entries[0].can_release_grades = true;
        assert_eq!(
            verify_course_staff_list(&tampered, "course-a", &owner_did, Some(1)),
            Err(CourseStaffError::InvalidSignature)
        );

        // Stale or equal version is rejected.
        assert_eq!(
            verify_course_staff_list(&list, "course-a", &owner_did, Some(2)),
            Err(CourseStaffError::StaleVersion {
                version: 2,
                previous: 2
            })
        );
        assert_eq!(
            verify_course_staff_list(&list, "course-a", &owner_did, Some(3)),
            Err(CourseStaffError::StaleVersion {
                version: 2,
                previous: 3
            })
        );

        // Wrong course_id is rejected.
        assert_eq!(
            verify_course_staff_list(&list, "course-b", &owner_did, None),
            Err(CourseStaffError::CourseMismatch {
                expected: "course-b".into(),
                actual: "course-a".into()
            })
        );

        // Non-owner signing on behalf of owner_did is rejected at sign time.
        let bad_payload = CourseStaffListPayload {
            format_version: COURSE_STAFF_LIST_FORMAT_VERSION,
            course_id: "course-a".into(),
            owner_did: owner_did.clone(),
            version: 1,
            updated_at: "2026-12-06T12:00:00Z".into(),
            entries: vec![],
        };
        assert_eq!(
            sign_course_staff_list(bad_payload, &impostor_key),
            Err(CourseStaffError::NotCourseOwner)
        );

        // Impostor signing their own list cannot verify against owner_did.
        let impostor_list = signed_list(&impostor_key, "course-a", 3, vec![]);
        assert_eq!(
            verify_course_staff_list(&impostor_list, "course-a", &owner_did, Some(2)),
            Err(CourseStaffError::NotCourseOwner)
        );

        let mut oversized_version = list.payload.clone();
        oversized_version.version = crate::governance::MAX_JCS_SAFE_INTEGER + 1;
        assert!(matches!(
            sign_course_staff_list(oversized_version, &owner_key),
            Err(CourseStaffError::InvalidList(_))
        ));

        // Unknown JSON fields are rejected by deny_unknown_fields.
        let mut value = serde_json::to_value(&list).unwrap();
        value["extra_field"] = serde_json::json!(true);
        let raw = serde_json::to_vec(&value).unwrap();
        assert!(decode_course_staff_list(&raw).is_err());
    }

    #[test]
    fn evaluates_role_capabilities_and_solo_author_fallback() {
        let owner_key = key(1);
        let co_key = key(2);
        let ta_plain_key = key(3);
        let ta_release_key = key(4);
        let outsider_key = key(5);

        let owner_did = owner_key.short_did().clone();
        let co_did = co_key.short_did().clone();
        let ta_plain_did = ta_plain_key.short_did().clone();
        let ta_release_did = ta_release_key.short_did().clone();
        let outsider_did = outsider_key.short_did().clone();

        // Solo author fallback (no staff list): owner has all capabilities, outsider has none.
        let solo_owner = evaluate_capabilities(&owner_did, None, &owner_did);
        assert_eq!(solo_owner.role, Some(CourseStaffRole::Owner));
        assert!(solo_owner.can_review);
        assert!(solo_owner.can_manage_staff);
        assert!(solo_owner.can_manage_co_instructors);
        assert!(solo_owner.can_release_grades);
        assert!(solo_owner.can_edit_course);

        let solo_outsider = evaluate_capabilities(&owner_did, None, &outsider_did);
        assert_eq!(solo_outsider.role, None);
        assert!(!solo_outsider.can_review);
        assert!(!solo_outsider.can_manage_staff);
        assert!(!solo_outsider.can_release_grades);

        // Staff list with Co-instructor, plain TA, and release-delegated TA.
        let list = signed_list(
            &owner_key,
            "course-a",
            1,
            vec![
                CourseStaffEntry {
                    staff_did: co_did.clone(),
                    role: CourseStaffRole::CoInstructor,
                    can_release_grades: false, // Co-instructor always holds release authority
                    granted_at: "2026-12-06T12:00:00Z".into(),
                },
                CourseStaffEntry {
                    staff_did: ta_plain_did.clone(),
                    role: CourseStaffRole::TeachingAssistant,
                    can_release_grades: false,
                    granted_at: "2026-12-06T12:00:00Z".into(),
                },
                CourseStaffEntry {
                    staff_did: ta_release_did.clone(),
                    role: CourseStaffRole::TeachingAssistant,
                    can_release_grades: true,
                    granted_at: "2026-12-06T12:00:00Z".into(),
                },
            ],
        );

        let list = verify_course_staff_list(&list, "course-a", &owner_did, None).unwrap();
        let co_caps = evaluate_capabilities(&owner_did, Some(list), &co_did);
        assert_eq!(co_caps.role, Some(CourseStaffRole::CoInstructor));
        assert!(co_caps.can_review);
        assert!(co_caps.can_manage_staff);
        assert!(!co_caps.can_manage_co_instructors);
        assert!(co_caps.can_release_grades);
        assert!(co_caps.can_edit_course);

        let ta_plain_caps = evaluate_capabilities(&owner_did, Some(list), &ta_plain_did);
        assert_eq!(ta_plain_caps.role, Some(CourseStaffRole::TeachingAssistant));
        assert!(ta_plain_caps.can_review);
        assert!(!ta_plain_caps.can_manage_staff);
        assert!(!ta_plain_caps.can_manage_co_instructors);
        assert!(!ta_plain_caps.can_release_grades);
        assert!(!ta_plain_caps.can_edit_course);

        let ta_release_caps = evaluate_capabilities(&owner_did, Some(list), &ta_release_did);
        assert_eq!(
            ta_release_caps.role,
            Some(CourseStaffRole::TeachingAssistant)
        );
        assert!(ta_release_caps.can_review);
        assert!(!ta_release_caps.can_manage_staff);
        assert!(ta_release_caps.can_release_grades);

        // Action authorization seam.
        assert!(authorize_staff_action(
            &owner_did,
            Some(list),
            &ta_plain_did,
            StaffAction::ReviewDecision
        )
        .is_ok());
        assert_eq!(
            authorize_staff_action(
                &owner_did,
                Some(list),
                &ta_plain_did,
                StaffAction::ReleaseGrade
            ),
            Err(CourseStaffError::Unauthorized(StaffAction::ReleaseGrade))
        );
        assert!(authorize_staff_action(
            &owner_did,
            Some(list),
            &ta_release_did,
            StaffAction::ReleaseGrade
        )
        .is_ok());
        assert_eq!(
            authorize_staff_action(
                &owner_did,
                Some(list),
                &outsider_did,
                StaffAction::ListQueue
            ),
            Err(CourseStaffError::Unauthorized(StaffAction::ListQueue))
        );
        assert_eq!(
            authorize_staff_action(
                &owner_did,
                Some(list),
                &co_did,
                StaffAction::ManageCoInstructors
            ),
            Err(CourseStaffError::Unauthorized(
                StaffAction::ManageCoInstructors
            ))
        );
        assert!(authorize_staff_action(
            &owner_did,
            Some(list),
            &owner_did,
            StaffAction::ManageCoInstructors
        )
        .is_ok());
    }
}
