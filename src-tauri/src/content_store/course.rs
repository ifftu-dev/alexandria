//! Course document publishing and resolution via iroh.
//!
//! Handles the full lifecycle of content-addressed course documents:
//! 1. Build a CourseDocumentPayload from local SQLite data
//! 2. Sign it with the author's Ed25519 key
//! 3. Store the signed JSON as an iroh blob
//! 4. Resolve (fetch + verify) course documents by BLAKE3 hash

use alexandria_verify::did::IdentityPublicKeys;
use alexandria_verify::json::{decode_untrusted, JsonLimits, UntrustedJsonError};
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use thiserror::Error;

use crate::content_store::content;
use crate::content_store::node::ContentNode;
use crate::domain::course_credit::validate_sources;
use crate::domain::course_document::{
    CourseDocumentPayload, PublishCourseResult, SignedCourseDocument, COURSE_DOCUMENT_VERSION,
};
use crate::plugins::identity::{parse_version, PluginRef};

#[derive(Error, Debug)]
pub enum CourseDocError {
    #[error("serialization failed: {0}")]
    Serialization(String),
    #[error("signing failed: {0}")]
    Signing(String),
    #[error("content store error: {0}")]
    Store(String),
    #[error("document not found: {0}")]
    NotFound(String),
    #[error("invalid signature")]
    InvalidSignature,
    #[error("invalid public key: {0}")]
    InvalidPublicKey(String),
    #[error("deserialization failed: {0}")]
    Deserialization(String),
    #[error("unsupported course document version: {0}")]
    UnsupportedVersion(u32),
    #[error("invalid completion policy: {0}")]
    InvalidCompletionPolicy(String),
    #[error("course document JSON rejected: {0}")]
    UntrustedJson(UntrustedJsonError),
    #[error("invalid plugin reference: {0}")]
    InvalidPluginReference(String),
    #[error("invalid teaching roster: {0}")]
    InvalidTeachingRoster(String),
    #[error("invalid credit: {0}")]
    InvalidCredit(String),
    #[error("invalid captions: {0}")]
    InvalidCaptions(String),
}

/// Structural limits for an untrusted signed course document, checked before
/// typed decoding and signature verification. Publication applies the same
/// limits, so an author cannot publish a document peers would refuse. Element
/// content is referenced by hash, so strings carry titles and descriptions.
pub const COURSE_DOCUMENT_JSON_LIMITS: JsonLimits = JsonLimits {
    max_bytes: 1024 * 1024,
    max_depth: 16,
    max_array_len: 4096,
    max_object_entries: 64,
    max_string_bytes: 64 * 1024,
};

/// Decode an untrusted signed course document under
/// [`COURSE_DOCUMENT_JSON_LIMITS`]. The result is not yet verified.
pub fn decode_course_document(bytes: &[u8]) -> Result<SignedCourseDocument, CourseDocError> {
    decode_untrusted(bytes, &COURSE_DOCUMENT_JSON_LIMITS).map_err(|error| match error {
        UntrustedJsonError::Invalid(message) => CourseDocError::Deserialization(message),
        rejected => CourseDocError::UntrustedJson(rejected),
    })
}

/// Sign a course document payload with the given Ed25519 signing key.
///
/// The signature covers the canonical JSON serialization of the payload.
pub fn sign_course_document(
    payload: &CourseDocumentPayload,
    key: &SigningKey,
) -> Result<SignedCourseDocument, CourseDocError> {
    validate_payload(payload)?;
    if payload.version == COURSE_DOCUMENT_VERSION {
        let Some(author_did) = payload.author_did.as_ref() else {
            return Err(CourseDocError::InvalidPublicKey(
                "version 2 requires an author DID".into(),
            ));
        };
        let identity = IdentityPublicKeys::resolve_from_did_or_doc(
            author_did,
            payload.author_did_document.as_deref(),
        )
        .map_err(|e| CourseDocError::InvalidPublicKey(format!("invalid v2 author DID: {e}")))?;
        if identity.ed25519 != key.verifying_key() {
            return Err(CourseDocError::InvalidPublicKey(
                "v2 author DID does not match the signing key".into(),
            ));
        }
    }
    let payload_json = signing_bytes(payload)?;

    let signature = key.sign(&payload_json);
    let public_key = key.verifying_key();

    Ok(SignedCourseDocument {
        version: payload.version,
        course_id: payload.course_id.clone(),
        author_address: payload.author_address.clone(),
        author_did: payload.author_did.clone(),
        author_did_document: payload.author_did_document.clone(),
        title: payload.title.clone(),
        description: payload.description.clone(),
        thumbnail_hash: payload.thumbnail_hash.clone(),
        tags: payload.tags.clone(),
        skill_ids: payload.skill_ids.clone(),
        chapters: payload.chapters.clone(),
        created_at: payload.created_at,
        updated_at: payload.updated_at,
        kind: payload.kind.clone(),
        completion_policy: payload.completion_policy.clone(),
        tutor_policy: payload.tutor_policy.clone(),
        teaching_roster: payload.teaching_roster.clone(),
        licence: payload.licence,
        fingerprint_hash: payload.fingerprint_hash.clone(),
        signature: hex::encode(signature.to_bytes()),
        public_key: hex::encode(public_key.to_bytes()),
    })
}

/// Verify a signed course document.
///
/// Checks that the Ed25519 signature over the payload is valid for
/// the included public key.
pub fn verify_course_document(signed: &SignedCourseDocument) -> Result<(), CourseDocError> {
    let payload = signed.payload();
    validate_payload(&payload)?;
    let payload_json = signing_bytes(&payload)?;

    let sig_bytes: [u8; 64] = hex::decode(&signed.signature)
        .map_err(|e| CourseDocError::InvalidPublicKey(format!("bad signature hex: {e}")))?
        .try_into()
        .map_err(|_| CourseDocError::InvalidSignature)?;

    let pub_bytes: [u8; 32] = hex::decode(&signed.public_key)
        .map_err(|e| CourseDocError::InvalidPublicKey(format!("bad public key hex: {e}")))?
        .try_into()
        .map_err(|_| CourseDocError::InvalidPublicKey("wrong length".into()))?;

    let verifying_key = VerifyingKey::from_bytes(&pub_bytes)
        .map_err(|e| CourseDocError::InvalidPublicKey(e.to_string()))?;
    if signed.version == COURSE_DOCUMENT_VERSION {
        let Some(author_did) = signed.author_did.as_ref() else {
            return Err(CourseDocError::InvalidPublicKey(
                "version 2 requires an author DID".into(),
            ));
        };
        let identity = IdentityPublicKeys::resolve_from_did_or_doc(
            author_did,
            signed.author_did_document.as_deref(),
        )
        .map_err(|e| CourseDocError::InvalidPublicKey(format!("invalid v2 author DID: {e}")))?;
        if identity.ed25519 != verifying_key {
            return Err(CourseDocError::InvalidPublicKey(
                "v2 author DID does not match the document key".into(),
            ));
        }
    }

    let signature = Signature::from_bytes(&sig_bytes);
    verifying_key
        .verify(&payload_json, &signature)
        .map_err(|_| CourseDocError::InvalidSignature)
}

fn validate_payload(payload: &CourseDocumentPayload) -> Result<(), CourseDocError> {
    match payload.version {
        COURSE_DOCUMENT_VERSION => {
            if payload.author_did.is_none() {
                return Err(CourseDocError::InvalidPublicKey(
                    "version 2 requires an author DID".into(),
                ));
            }
            if let Some(policy) = &payload.completion_policy {
                policy
                    .validate()
                    .map_err(|error| CourseDocError::InvalidCompletionPolicy(error.to_string()))?;
            }
        }
        version => return Err(CourseDocError::UnsupportedVersion(version)),
    }
    crate::domain::people::validate_teaching_roster(
        &payload.teaching_roster,
        payload.author_did.as_ref().map(|did| did.as_str()),
    )
    .map_err(CourseDocError::InvalidTeachingRoster)?;
    for element in payload.chapters.iter().flat_map(|c| &c.elements) {
        if let Some(plugin) = &element.plugin {
            validate_plugin_ref(plugin).map_err(|error| {
                CourseDocError::InvalidPluginReference(format!("element {}: {error}", element.id))
            })?;
        }
        validate_sources(&element.sources).map_err(CourseDocError::InvalidCredit)?;
        alexandria_studio::credit::validate(&element.made_with)
            .map_err(|error| CourseDocError::InvalidCredit(error.to_string()))?;
        alexandria_studio::captions::validate(&element.captions).map_err(|error| {
            CourseDocError::InvalidCaptions(format!("element {}: {error}", element.id))
        })?;
    }
    Ok(())
}

/// A plugin reference a course document may carry: a manifest id of the
/// form `did:key:<publisher>#<slug>` and a semantic minimum version.
fn validate_plugin_ref(plugin: &PluginRef) -> Result<(), String> {
    let well_formed = plugin
        .plugin_id
        .split_once('#')
        .is_some_and(|(publisher, slug)| publisher.starts_with("did:") && !slug.is_empty());
    if !well_formed {
        return Err(format!("'{}' is not a plugin id", plugin.plugin_id));
    }
    parse_version(&plugin.min_version).map(|_| ())
}

/// A course body published by hash. Practice quizzes publish only their reviewed questions.
pub struct InlineLesson {
    pub practice: Option<alexandria_studio::drafts::PracticeRelease>,
    pub id: String,
    pub body: String,
    pub plugin: Option<PluginRef>,
}

impl InlineLesson {
    pub fn element_type(&self) -> &'static str {
        if self.practice.is_some() {
            "quiz"
        } else if self.plugin.is_some() {
            "plugin"
        } else {
            "text"
        }
    }
}

pub async fn materialize_public_lessons(
    node: &ContentNode,
    payload: &mut CourseDocumentPayload,
    lessons: &[InlineLesson],
) -> Result<(), CourseDocError> {
    for lesson in lessons {
        let element = payload
            .chapters
            .iter_mut()
            .flat_map(|chapter| &mut chapter.elements)
            .find(|element| {
                element.id == lesson.id
                    && element.element_type == lesson.element_type()
                    && element.plugin == lesson.plugin
            })
            .ok_or_else(|| {
                CourseDocError::Store("public lesson no longer exists in release".into())
            })?;
        let public = lesson
            .practice
            .as_ref()
            .map_or(lesson.body.as_str(), |quiz| quiz.as_str());
        let added = content::add_bytes_unencrypted(node, public.as_bytes())
            .await
            .map_err(|error| CourseDocError::Store(error.to_string()))?;
        element.content_hash = Some(added.hash);
    }
    Ok(())
}

fn signing_bytes(payload: &CourseDocumentPayload) -> Result<Vec<u8>, CourseDocError> {
    serde_json_canonicalizer::to_vec(payload)
        .map_err(|error| CourseDocError::Serialization(error.to_string()))
}

/// Publish a signed course document to the iroh blob store.
///
/// Serializes the signed document to JSON and stores it. Returns the
/// BLAKE3 hash for future retrieval.
pub async fn publish_course_document(
    node: &ContentNode,
    signed: &SignedCourseDocument,
) -> Result<PublishCourseResult, CourseDocError> {
    let doc_json =
        serde_json::to_vec(signed).map_err(|e| CourseDocError::Serialization(e.to_string()))?;
    decode_course_document(&doc_json)?;

    let result = content::add_bytes_unencrypted(node, &doc_json)
        .await
        .map_err(|e| CourseDocError::Store(e.to_string()))?;

    log::info!(
        "published course document '{}' ({} bytes, hash: {})",
        signed.title,
        result.size,
        result.hash
    );

    Ok(PublishCourseResult {
        content_hash: result.hash,
        size: result.size,
    })
}

/// Resolve a course document from the iroh blob store by BLAKE3 hash.
///
/// Fetches the blob, deserializes the signed document, verifies the
/// signature, and returns the verified document.
pub async fn resolve_course_document(
    node: &ContentNode,
    hash_hex: &str,
) -> Result<SignedCourseDocument, CourseDocError> {
    let bytes = content::get_bytes(node, hash_hex)
        .await
        .map_err(|e| match e {
            content::ContentError::NotFound(_) => CourseDocError::NotFound(hash_hex.to_string()),
            other => CourseDocError::Store(other.to_string()),
        })?;

    let signed = decode_course_document(&bytes)?;

    verify_course_document(&signed)?;

    log::info!(
        "resolved and verified course document '{}' (hash: {})",
        signed.title,
        hash_hex
    );

    Ok(signed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::course_document::{DocumentChapter, DocumentElement};
    use alexandria_verify::course::{
        AuthorizedAttestor, CourseCompletionPolicy, EvidenceRequirement,
        COMPLETION_POLICY_FORMAT_VERSION,
    };
    use ed25519_dalek::SigningKey;
    use tempfile::TempDir;

    fn make_signing_key() -> SigningKey {
        use rand::RngCore;
        let mut bytes = [0u8; 32];
        rand::rngs::OsRng.fill_bytes(&mut bytes);
        SigningKey::from_bytes(&bytes)
    }

    fn make_payload(key: &SigningKey) -> CourseDocumentPayload {
        CourseDocumentPayload {
            version: COURSE_DOCUMENT_VERSION,
            course_id: "test_course_001".to_string(),
            author_address: "stake_test1uqfu74w3wh4gfzu8m6e7j987h4lq9r3t7ef5gaw497uu85qsqfy"
                .to_string(),
            author_did: Some(crate::crypto::did::test_did(key)),
            author_did_document: Some(crate::crypto::did::test_hybrid(key).long_did().0.clone()),
            title: "Algorithm Design and Analysis".to_string(),
            description: Some("A comprehensive course on algorithms".to_string()),
            thumbnail_hash: None,
            tags: vec!["algorithms".to_string(), "cs".to_string()],
            skill_ids: vec!["skill_001".to_string()],
            kind: "course".to_string(),
            completion_policy: None,
            chapters: vec![DocumentChapter {
                id: "ch_001".to_string(),
                position: 0,
                title: "Introduction to Graphs".to_string(),
                description: Some("Foundations of graph theory".to_string()),
                elements: vec![
                    DocumentElement {
                        id: "el_001".to_string(),
                        position: 0,
                        title: "What is a Graph?".to_string(),
                        element_type: "video".to_string(),
                        content_hash: Some("a".repeat(64)),
                        duration_seconds: Some(1200),
                        plugin: None,
                        plugin_config_cid: None,
                        video_chapters: vec![],
                        sources: vec![],
                        made_with: vec![],
                        practice: false,
                        captions: vec![],
                    },
                    DocumentElement {
                        id: "el_002".to_string(),
                        position: 1,
                        title: "Graph Terminology Quiz".to_string(),
                        element_type: "quiz".to_string(),
                        content_hash: None,
                        duration_seconds: None,
                        plugin: None,
                        plugin_config_cid: None,
                        video_chapters: vec![],
                        sources: vec![],
                        made_with: vec![],
                        practice: false,
                        captions: vec![],
                    },
                ],
            }],
            created_at: 1700000000,
            updated_at: 1700100000,
            tutor_policy: alexandria_studio::model::TutorPolicy::default(),
            teaching_roster: vec![],
            licence: None,
            fingerprint_hash: None,
        }
    }

    fn completion_policy(key: &SigningKey) -> CourseCompletionPolicy {
        CourseCompletionPolicy {
            format_version: COMPLETION_POLICY_FORMAT_VERSION,
            required_attestors: 1,
            authorized_attestors: vec![AuthorizedAttestor {
                did: crate::crypto::did::test_did(key),
                did_document: Some(crate::crypto::did::test_hybrid(key).long_did().0.clone()),
                public_key_hex: hex::encode(key.verifying_key().as_bytes()),
            }],
            evidence_requirements: vec![EvidenceRequirement {
                kind: "graded-submissions".into(),
                format_version: 1,
            }],
        }
    }

    #[test]
    fn a_licence_and_credits_are_signed_and_absent_ones_leave_no_trace() {
        use crate::domain::course_credit::{LessonSource, Licence, SourceKind, SourceUse};
        let key = make_signing_key();
        let plain = String::from_utf8(signing_bytes(&make_payload(&key)).unwrap()).unwrap();
        assert!(!plain.contains("licence") && !plain.contains("sources"));

        let mut payload = make_payload(&key);
        payload.licence = Some(Licence::CcBySa);
        payload.chapters[0].elements[0].sources = vec![LessonSource {
            kind: SourceKind::Web,
            title: "Graph theory notes".into(),
            authors: None,
            year: None,
            url: Some("https://example.org/graphs".into()),
            licence: None,
            used: SourceUse::Quoted,
            reference: None,
        }];
        let signed = sign_course_document(&payload, &key).unwrap();
        let read = decode_course_document(&serde_json::to_vec(&signed).unwrap()).unwrap();
        verify_course_document(&read).unwrap();

        let mut relicensed = read.clone();
        relicensed.licence = Some(Licence::Cc0);
        assert!(verify_course_document(&relicensed).is_err());
        let mut uncredited = read;
        uncredited.chapters[0].elements[0].sources.clear();
        assert!(verify_course_document(&uncredited).is_err());

        payload.chapters[0].elements[0].sources[0].url = Some("javascript:alert(1)".into());
        assert!(matches!(
            sign_course_document(&payload, &key),
            Err(CourseDocError::InvalidCredit(_))
        ));
    }

    #[test]
    fn sign_and_verify_roundtrip() {
        let key = make_signing_key();
        let payload = make_payload(&key);

        let signed = sign_course_document(&payload, &key).unwrap();
        assert_eq!(signed.title, payload.title);
        assert_eq!(signed.signature.len(), 128); // 64 bytes hex
        assert_eq!(signed.public_key.len(), 64); // 32 bytes hex

        verify_course_document(&signed).unwrap();
    }

    #[test]
    fn a_package_element_signs_and_verifies_without_a_new_document_version() {
        let key = make_signing_key();
        let mut payload = make_payload(&key);
        payload.chapters[0].elements.push(DocumentElement {
            id: "el_003".to_string(),
            position: 2,
            title: "Warehouse induction".to_string(),
            element_type: crate::domain::course_document::PACKAGE_ELEMENT_TYPE.to_string(),
            content_hash: Some("b".repeat(64)),
            duration_seconds: None,
            plugin: None,
            plugin_config_cid: None,
            video_chapters: vec![],
            sources: vec![],
            made_with: vec![],
            practice: false,
            captions: vec![],
        });

        let signed = sign_course_document(&payload, &key).unwrap();
        verify_course_document(&signed).unwrap();

        let read_back = signed.payload();
        assert_eq!(read_back.version, 2);
        let element = &read_back.chapters[0].elements[2];
        assert_eq!(element.element_type, "package");
        assert_eq!(
            element.content_hash.as_deref(),
            Some("b".repeat(64).as_str())
        );
    }

    fn editor_element(min_version: &str) -> DocumentElement {
        DocumentElement {
            id: "el_editor".to_string(),
            position: 2,
            title: "Write a function".to_string(),
            element_type: "plugin".to_string(),
            content_hash: None,
            duration_seconds: None,
            plugin: Some(PluginRef::new(
                "did:key:z6MkAuthor#editor-javascript",
                min_version,
            )),
            plugin_config_cid: None,
            video_chapters: vec![],
            sources: vec![],
            made_with: vec![],
            practice: false,
            captions: vec![],
        }
    }

    /// A plugin lesson names its plugin by manifest id and minimum version,
    /// whether or not the plugin has a visual editor, and the reference is
    /// covered by the signature.
    #[test]
    fn a_plugin_reference_round_trips_under_the_signature() {
        let key = make_signing_key();
        let mut payload = make_payload(&key);
        payload.chapters[0].elements.push(editor_element("0.1.1"));

        let signed = sign_course_document(&payload, &key).unwrap();
        let bytes = serde_json::to_vec(&signed).unwrap();
        let decoded = decode_course_document(&bytes).unwrap();
        verify_course_document(&decoded).unwrap();
        assert_eq!(
            decoded.chapters[0].elements[2].plugin,
            Some(PluginRef::new(
                "did:key:z6MkAuthor#editor-javascript",
                "0.1.1"
            ))
        );

        let mut tampered = decoded;
        tampered.chapters[0].elements[2].plugin = Some(PluginRef::new(
            "did:key:z6MkAuthor#editor-javascript",
            "0.1.0",
        ));
        assert!(matches!(
            verify_course_document(&tampered),
            Err(CourseDocError::InvalidSignature)
        ));
    }

    #[test]
    fn a_plugin_reference_without_a_semantic_minimum_version_is_refused() {
        let key = make_signing_key();
        let mut payload = make_payload(&key);
        payload.chapters[0].elements.push(editor_element("latest"));
        assert!(matches!(
            sign_course_document(&payload, &key),
            Err(CourseDocError::InvalidPluginReference(_))
        ));
    }

    #[test]
    fn version_two_signs_immutable_completion_policy() {
        let author_key = make_signing_key();
        let attestor_key = make_signing_key();
        let mut payload = make_payload(&author_key);
        payload.completion_policy = Some(completion_policy(&attestor_key));

        let mut signed = sign_course_document(&payload, &author_key).unwrap();
        verify_course_document(&signed).unwrap();

        signed
            .completion_policy
            .as_mut()
            .unwrap()
            .required_attestors = 2;
        assert!(matches!(
            verify_course_document(&signed),
            Err(CourseDocError::InvalidCompletionPolicy(_))
        ));
    }

    #[test]
    fn version_one_documents_are_refused() {
        let key = make_signing_key();
        let mut payload = make_payload(&key);
        payload.version = 1;

        assert!(matches!(
            sign_course_document(&payload, &key),
            Err(CourseDocError::UnsupportedVersion(1))
        ));

        // A document that claims version 1 on the wire is refused on the way
        // in too, so an old signed document cannot be imported.
        let mut signed = sign_course_document(&make_payload(&key), &key).unwrap();
        signed.version = 1;
        assert!(matches!(
            verify_course_document(&signed),
            Err(CourseDocError::UnsupportedVersion(1))
        ));
    }

    #[test]
    fn version_one_with_a_completion_policy_is_refused_as_unsupported() {
        let author_key = make_signing_key();
        let attestor_key = make_signing_key();
        let mut payload = make_payload(&author_key);
        payload.version = 1;
        payload.completion_policy = Some(completion_policy(&attestor_key));

        // The version is refused before the policy is even looked at, so a
        // version 1 document cannot be signed whatever it carries.
        assert!(matches!(
            sign_course_document(&payload, &author_key),
            Err(CourseDocError::UnsupportedVersion(1))
        ));
    }

    #[test]
    fn the_teaching_roster_is_signed_and_must_start_with_the_author() {
        use crate::domain::people::{NameSnapshot, TeachingRole, TeachingRosterMember};
        let key = make_signing_key();
        let co = crate::crypto::did::test_did(&SigningKey::from_bytes(&[9; 32]));
        let mut payload = make_payload(&key);
        let author = payload.author_did.clone().unwrap();
        payload.teaching_roster = vec![
            TeachingRosterMember::new(
                author.as_str(),
                TeachingRole::Owner,
                NameSnapshot::sanitized(Some("Asha Rao"), Some("asha")),
            ),
            TeachingRosterMember::new(
                co.as_str(),
                TeachingRole::CoInstructor,
                NameSnapshot::default(),
            ),
        ];
        let signed = sign_course_document(&payload, &key).unwrap();
        verify_course_document(&signed).unwrap();
        let json = serde_json::to_string(&signed).unwrap();
        let decoded = decode_course_document(json.as_bytes()).unwrap();
        assert_eq!(decoded.teaching_roster, payload.teaching_roster);

        let mut renamed = signed.clone();
        renamed.teaching_roster[1].display_name = Some("Impostor".into());
        assert!(matches!(
            verify_course_document(&renamed),
            Err(CourseDocError::InvalidSignature)
        ));

        let mut hijacked = payload.clone();
        hijacked.teaching_roster.swap(0, 1);
        hijacked.teaching_roster[0].role = TeachingRole::Owner;
        hijacked.teaching_roster[1].role = TeachingRole::CoInstructor;
        assert!(matches!(
            sign_course_document(&hijacked, &key),
            Err(CourseDocError::InvalidTeachingRoster(_))
        ));
    }

    #[test]
    fn verify_rejects_tampered_title() {
        let key = make_signing_key();
        let payload = make_payload(&key);

        let mut signed = sign_course_document(&payload, &key).unwrap();
        signed.title = "Tampered Title".to_string();

        assert!(matches!(
            verify_course_document(&signed),
            Err(CourseDocError::InvalidSignature)
        ));
    }

    #[test]
    fn verify_rejects_tampered_chapter() {
        let key = make_signing_key();
        let payload = make_payload(&key);

        let mut signed = sign_course_document(&payload, &key).unwrap();
        signed.chapters[0].title = "Tampered Chapter".to_string();

        assert!(matches!(
            verify_course_document(&signed),
            Err(CourseDocError::InvalidSignature)
        ));
    }

    #[test]
    fn enabled_tutor_policy_is_signed_and_tamper_evident() {
        let key = make_signing_key();
        let mut payload = make_payload(&key);
        payload.tutor_policy = alexandria_studio::model::TutorPolicy {
            enabled: true,
            guidance: "balanced".into(),
            initial_prompt: "Use course vocabulary.".into(),
        };
        let mut signed = sign_course_document(&payload, &key).unwrap();
        verify_course_document(&signed).unwrap();
        let json = serde_json::to_string(&signed).unwrap();
        assert!(json.contains("tutor_policy"));
        signed.tutor_policy.guidance = "direct".into();
        assert!(matches!(
            verify_course_document(&signed),
            Err(CourseDocError::InvalidSignature)
        ));
    }

    #[test]
    fn verify_rejects_wrong_key() {
        let key1 = make_signing_key();
        let key2 = make_signing_key();
        let payload = make_payload(&key1);

        let mut signed = sign_course_document(&payload, &key1).unwrap();
        // Replace public key with key2's. A v2 document binds its author DID
        // to the signing key, so the swap is caught before the signature is
        // even checked.
        signed.public_key = hex::encode(key2.verifying_key().to_bytes());

        assert!(matches!(
            verify_course_document(&signed),
            Err(CourseDocError::InvalidPublicKey(_))
        ));
    }

    #[test]
    fn payload_extraction_matches_original() {
        let key = make_signing_key();
        let payload = make_payload(&key);

        let signed = sign_course_document(&payload, &key).unwrap();
        let extracted = signed.payload();

        assert_eq!(extracted.course_id, payload.course_id);
        assert_eq!(extracted.title, payload.title);
        assert_eq!(extracted.chapters.len(), payload.chapters.len());
        assert_eq!(
            extracted.chapters[0].elements.len(),
            payload.chapters[0].elements.len()
        );
    }

    #[test]
    fn signed_document_serializes_to_json() {
        let key = make_signing_key();
        let payload = make_payload(&key);

        let signed = sign_course_document(&payload, &key).unwrap();
        let json = serde_json::to_string_pretty(&signed).unwrap();

        // Verify it round-trips through JSON
        let deserialized: SignedCourseDocument = serde_json::from_str(&json).unwrap();
        assert_eq!(deserialized.title, signed.title);
        assert_eq!(deserialized.signature, signed.signature);
        verify_course_document(&deserialized).unwrap();
    }

    #[test]
    fn course_documents_are_bounded_before_verification() {
        let key = make_signing_key();
        let signed = sign_course_document(&make_payload(&key), &key).unwrap();
        let bytes = serde_json::to_vec(&signed).unwrap();
        let max = COURSE_DOCUMENT_JSON_LIMITS.max_bytes;

        let mut exact = bytes.clone();
        exact.resize(max, b' ');
        verify_course_document(&decode_course_document(&exact).unwrap()).unwrap();
        exact.push(b' ');
        assert!(matches!(
            decode_course_document(&exact),
            Err(CourseDocError::UntrustedJson(UntrustedJsonError::TooLarge { max: limit }))
                if limit == max
        ));

        let rest = std::str::from_utf8(&bytes)
            .unwrap()
            .strip_prefix('{')
            .unwrap();
        let duplicated = format!("{{\"title\":\"Forged\",{rest}");
        assert!(matches!(
            decode_course_document(duplicated.as_bytes()),
            Err(CourseDocError::UntrustedJson(UntrustedJsonError::DuplicateKey(field)))
                if field == "title"
        ));
    }

    #[tokio::test]
    async fn a_document_over_the_limits_is_not_published() {
        let tmp = TempDir::new().unwrap();
        let node = ContentNode::new(tmp.path());
        node.start(None).await.unwrap();

        let key = make_signing_key();
        let mut payload = make_payload(&key);
        payload.description = Some("a".repeat(COURSE_DOCUMENT_JSON_LIMITS.max_string_bytes + 1));
        let signed = sign_course_document(&payload, &key).unwrap();
        assert!(matches!(
            publish_course_document(&node, &signed).await,
            Err(CourseDocError::UntrustedJson(
                UntrustedJsonError::StringTooLong { .. }
            ))
        ));

        node.shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn published_text_release_is_readable_without_author_profile_key() {
        let tmp = TempDir::new().unwrap();
        let node = ContentNode::new(tmp.path());
        node.start(None).await.unwrap();
        node.set_content_key([17; 32]).await;
        let key = make_signing_key();
        let mut payload = make_payload(&key);
        payload.chapters[0].elements[0].element_type = "text".into();
        materialize_public_lessons(
            &node,
            &mut payload,
            &[InlineLesson {
                practice: None,
                id: "el_001".into(),
                body: "Approved lesson text".into(),
                plugin: None,
            }],
        )
        .await
        .unwrap();
        let text_hash = payload.chapters[0].elements[0]
            .content_hash
            .clone()
            .unwrap();
        let signed = sign_course_document(&payload, &key).unwrap();
        let published = publish_course_document(&node, &signed).await.unwrap();
        node.clear_content_key().await;
        let release = resolve_course_document(&node, &published.content_hash)
            .await
            .unwrap();
        assert_eq!(
            release.chapters[0].elements[0].content_hash.as_deref(),
            Some(text_hash.as_str())
        );
        assert_eq!(
            content::get_bytes(&node, &text_hash).await.unwrap(),
            b"Approved lesson text"
        );
        assert!(materialize_public_lessons(
            &node,
            &mut payload,
            &[InlineLesson {
                practice: None,
                id: "el_002".into(),
                body: "Assessment answers".into(),
                plugin: None
            }]
        )
        .await
        .is_err());
        node.shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn publish_and_resolve_roundtrip() {
        let tmp = TempDir::new().unwrap();
        let node = ContentNode::new(tmp.path());
        node.start(None).await.unwrap();

        let key = make_signing_key();
        let payload = make_payload(&key);
        let signed = sign_course_document(&payload, &key).unwrap();

        // Publish
        let result = publish_course_document(&node, &signed).await.unwrap();
        assert_eq!(result.content_hash.len(), 64);
        assert!(result.size > 0);

        // Resolve
        let resolved = resolve_course_document(&node, &result.content_hash)
            .await
            .unwrap();
        assert_eq!(resolved.title, signed.title);
        assert_eq!(resolved.course_id, signed.course_id);
        assert_eq!(resolved.chapters.len(), 1);
        assert_eq!(resolved.chapters[0].elements.len(), 2);

        node.shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn publish_same_document_twice_gives_same_hash() {
        let tmp = TempDir::new().unwrap();
        let node = ContentNode::new(tmp.path());
        node.start(None).await.unwrap();

        let key = make_signing_key();
        let payload = make_payload(&key);
        let signed = sign_course_document(&payload, &key).unwrap();

        let r1 = publish_course_document(&node, &signed).await.unwrap();
        let r2 = publish_course_document(&node, &signed).await.unwrap();
        assert_eq!(r1.content_hash, r2.content_hash);

        node.shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn resolve_nonexistent_returns_not_found() {
        let tmp = TempDir::new().unwrap();
        let node = ContentNode::new(tmp.path());
        node.start(None).await.unwrap();

        let fake_hash = "0".repeat(64);
        let result = resolve_course_document(&node, &fake_hash).await;
        assert!(matches!(result, Err(CourseDocError::NotFound(_))));

        node.shutdown().await.unwrap();
    }
}
