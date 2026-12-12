//! The attestation trust inputs the app checks received credentials' device
//! evidence against, derived from the files the app takes them from. This is
//! the release archive's `trust.json` (the `trust-json` binary writes it), in
//! exactly the shape [`crate::verify`] reads as `trust`.
//!
//! The app builds them in `src-tauri/src/sentinel/attestation`
//! (`TrustConfig::from_profile().inputs()`, through `profile_trust_inputs`,
//! which offline bundle verification uses):
//!
//! - Apple: the App Attestation root this library ships, the App Attest app
//!   id `TEAMID.bundleid`, and the development environment refused, as in a
//!   release build;
//! - Play Integrity: the response keys in the network profile
//!   (`play_integrity_response_keys`), for the app's package, only when the
//!   profile carries them.
//!
//! The team and bundle ids are the app's `APPLE_TEAM_ID` and `APP_BUNDLE_ID`,
//! which mirror `tauri.conf.json` (`bundle.iOS.developmentTeam` and
//! `identifier`). They are read from there, and a test holds the app's
//! constants to the same values. Nothing here is typed in by hand.
//!
//! Takes parsed documents and performs no I/O.

use serde_json::Value;

use alexandria_verify::attestation::{
    AppleTrust, AttestationTrust, PlayIntegrityKeys, PlayIntegrityTrust, APPLE_APP_ATTEST_ROOT_PEM,
};

/// Why the trust inputs could not be derived. The release build stops on
/// any of these rather than ship inputs the app would not use.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TrustInputsError {
    /// `tauri.conf.json` lacks a string at this JSON pointer.
    #[error("tauri.conf.json has no {0}")]
    MissingInConf(&'static str),
    /// The profile document has no `network_id`.
    #[error("the network profile has no network_id")]
    NotAProfile,
    /// `play_integrity_response_keys` is neither `null` nor the keys.
    #[error("play_integrity_response_keys: {0}")]
    PlayIntegrityKeys(String),
}

/// The trust inputs for the network `profile` (the app's
/// `resources/networks/*.json`) and the app's `tauri.conf.json`.
pub fn from_sources(
    profile: &Value,
    tauri_conf: &Value,
) -> Result<AttestationTrust, TrustInputsError> {
    let text = |path: &'static str| -> Result<String, TrustInputsError> {
        tauri_conf
            .pointer(path)
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .ok_or(TrustInputsError::MissingInConf(path))
    };
    let bundle_id = text("/identifier")?;
    let team_id = text("/bundle/iOS/developmentTeam")?;
    if profile.get("network_id").and_then(Value::as_str).is_none() {
        return Err(TrustInputsError::NotAProfile);
    }
    let play_integrity = match profile.get("play_integrity_response_keys") {
        None | Some(Value::Null) => None,
        Some(keys) => Some(PlayIntegrityTrust {
            package_name: bundle_id.clone(),
            keys: serde_json::from_value::<PlayIntegrityKeys>(keys.clone())
                .map_err(|e| TrustInputsError::PlayIntegrityKeys(e.to_string()))?,
        }),
    };
    Ok(AttestationTrust {
        apple: Some(AppleTrust {
            root_pem: APPLE_APP_ATTEST_ROOT_PEM.to_string(),
            app_id: format!("{team_id}.{bundle_id}"),
            allow_development: false,
        }),
        play_integrity,
    })
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use ed25519_dalek::SigningKey;
    use serde_json::{json, Value};

    use alexandria_verify::attestation::test_support::{
        b64, build_assertion, build_world_seeded, mint_play_token, p256_key, play_keys_b64,
        play_verdict, AAGUID_PROD,
    };
    use alexandria_verify::attestation::{
        binding_digest_of, session_nonce, AttestationEvidence, AttestationPayload,
        AttestationTrust, DeviceAttestation, Platform, APPLE_APP_ATTEST_ROOT_PEM,
    };
    use alexandria_verify::did::Did;
    use alexandria_verify::vc::sign::{sign_credential, HybridSigningKey, UnsignedCredential};
    use alexandria_verify::vc::{
        CredentialSubject, IntegrityAssertion, Proof, VerifiableCredential,
    };

    use super::{from_sources, TrustInputsError};

    const NOW: &str = "2026-06-01T00:00:00Z";
    const SESSION: &str = "isess_trust";
    const STARTED: &str = "2026-05-31T11:00:00Z";
    const GENERATED: &str = "2026-05-31T12:00:00Z";
    const ROOT: &str = "c0ffeec0ffeec0ffeec0ffeec0ffeec0ffeec0ffeec0ffeec0ffeec0ffeec0ff";

    fn repo() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    fn read(path: &str) -> String {
        std::fs::read_to_string(repo().join(path)).unwrap_or_else(|e| panic!("{path}: {e}"))
    }

    fn profile() -> Value {
        serde_json::from_str(&read("src-tauri/resources/networks/preprod.json")).unwrap()
    }

    fn tauri_conf() -> Value {
        serde_json::from_str(&read("src-tauri/tauri.conf.json")).unwrap()
    }

    fn generated() -> AttestationTrust {
        from_sources(&profile(), &tauri_conf()).unwrap()
    }

    #[test]
    fn the_repository_files_give_the_apps_release_trust_inputs() {
        let trust = generated();
        let apple = trust.apple.as_ref().unwrap();
        assert_eq!(apple.root_pem, APPLE_APP_ATTEST_ROOT_PEM);
        assert!(!apple.allow_development);
        let conf = tauri_conf();
        assert_eq!(
            apple.app_id,
            format!(
                "{}.{}",
                conf["bundle"]["iOS"]["developmentTeam"].as_str().unwrap(),
                conf["identifier"].as_str().unwrap()
            )
        );
        // The profile carries no Play Integrity keys yet, so Android evidence
        // is unverifiable in the app and in the browser alike.
        assert_eq!(
            trust.play_integrity.is_some(),
            !profile()["play_integrity_response_keys"].is_null()
        );
    }

    /// The app types the two ids as constants that mirror `tauri.conf.json`.
    /// If either drifts, the archive's trust inputs would no longer be the
    /// app's.
    #[test]
    fn the_apps_constants_are_the_ids_read_here() {
        let source = read("src-tauri/src/sentinel/attestation/mod.rs");
        let conf = tauri_conf();
        for (constant, value) in [
            ("APPLE_TEAM_ID", &conf["bundle"]["iOS"]["developmentTeam"]),
            ("APP_BUNDLE_ID", &conf["identifier"]),
        ] {
            let line = format!("pub const {constant}: &str = {value};");
            assert!(source.contains(&line), "the app no longer says `{line}`");
        }
    }

    #[test]
    fn a_profile_without_keys_or_a_conf_without_ids_is_an_error() {
        let conf = tauri_conf();
        let mut no_team = conf.clone();
        no_team["bundle"]["iOS"]
            .as_object_mut()
            .unwrap()
            .remove("developmentTeam");
        assert_eq!(
            from_sources(&profile(), &no_team),
            Err(TrustInputsError::MissingInConf(
                "/bundle/iOS/developmentTeam"
            ))
        );
        let mut no_identifier = conf.clone();
        no_identifier["identifier"] = json!("");
        assert_eq!(
            from_sources(&profile(), &no_identifier),
            Err(TrustInputsError::MissingInConf("/identifier"))
        );
        assert_eq!(
            from_sources(&json!({}), &conf),
            Err(TrustInputsError::NotAProfile)
        );
        let mut bad_keys = profile();
        bad_keys["play_integrity_response_keys"] = json!({"decryption_key_b64": "x"});
        assert!(matches!(
            from_sources(&bad_keys, &conf),
            Err(TrustInputsError::PlayIntegrityKeys(_))
        ));
    }

    fn integrity() -> IntegrityAssertion {
        IntegrityAssertion {
            session_id: SESSION.into(),
            status: "completed".into(),
            integrity_score: Some(0.97),
            critical_count: 0,
            warning_count: 0,
            assurance_level: "device_attested".into(),
            commitment_root: Some(ROOT.into()),
            anchor_ref: None,
            generated_at: GENERATED.into(),
            trust_profile: Some("attested".into()),
            verification_rung: Some("process".into()),
            coverage_statement_digest: None,
            signals_run: vec!["core".into(), "device_attestation".into()],
            signals_degraded: vec![],
            signals_not_run: vec![],
            camera_coverage: None,
            probe: None,
            answer_custody: None,
        }
    }

    fn subject(did: &Did) -> CredentialSubject {
        CredentialSubject {
            id: did.clone(),
            properties: serde_json::from_value(json!({
                "skillId": "skill_trust",
                "level": 3,
                "score": 0.9,
                "evidenceRefs": []
            }))
            .unwrap(),
        }
    }

    /// A learner's self-issued credential carrying `evidence`, signed, as
    /// JSON input for the wrapper.
    fn credential(key: &SigningKey, evidence: AttestationEvidence) -> String {
        let hybrid = HybridSigningKey::from_ed25519_derived(key.clone());
        let learner = hybrid.short_did().clone();
        let vc = VerifiableCredential {
            context: vec!["https://www.w3.org/ns/credentials/v2".into()],
            id: Some("urn:uuid:trust-inputs".into()),
            type_: vec!["VerifiableCredential".into(), "AssessmentCredential".into()],
            issuer: learner.clone().into(),
            issuer_did_document: Some(hybrid.long_did().0.clone()),
            valid_from: GENERATED.into(),
            valid_until: None,
            credential_subject: subject(&learner),
            credential_status: None,
            terms_of_use: None,
            witness: None,
            integrity: Some(integrity()),
            evidence: vec![evidence.into_entry()],
            related_resource: Vec::new(),
            proof: Proof::unsigned_set(GENERATED),
        };
        let signed =
            sign_credential(UnsignedCredential { credential: vc }, &hybrid, &learner).unwrap();
        serde_json::to_string(&signed).unwrap()
    }

    fn attestation_of(input: &str, trust: Option<&AttestationTrust>) -> (Value, Value) {
        let out = crate::verify(
            input,
            NOW,
            None,
            trust.map(|t| serde_json::to_string(t).unwrap()),
        )
        .unwrap();
        let out: Value = serde_json::from_str(&out).unwrap();
        let result = &out["credentials"][0]["result"];
        (
            result["attestation"].clone(),
            result["acceptanceDecision"].clone(),
        )
    }

    /// Nobody but Apple can sign under Apple's root, so the evidence below
    /// chains to a synthetic root. Every other input is the generated one:
    /// evidence made the way this app makes it verifies with them once only
    /// the root is swapped, and is refused under Apple's real root.
    #[test]
    fn generated_trust_verifies_ios_evidence_this_app_makes() {
        let trust = generated();
        let app_id = trust.apple.as_ref().unwrap().app_id.clone();
        let key = SigningKey::from_bytes(&[7; 32]);
        let learner = HybridSigningKey::from_ed25519_derived(key.clone())
            .short_did()
            .clone();
        let session = session_nonce(SESSION, STARTED);
        let world = build_world_seeded(b"trust-inputs", &app_id, session, AAGUID_PROD, 0);
        let record = DeviceAttestation {
            platform: Platform::Ios,
            nonce_hex: hex::encode(session),
            app_id: app_id.clone(),
            payload: AttestationPayload::AppAttest {
                key_id_b64: world.key_id_b64(),
                attestation_b64: world.attestation_b64(),
                assertion_b64: Some(b64(&build_assertion(&world, ROOT.as_bytes(), 1))),
                asserted_root: Some(ROOT.into()),
            },
            captured_at: STARTED.into(),
            companion: None,
        };
        let digest = binding_digest_of(&subject(&learner), &integrity()).unwrap();
        let input = credential(
            &key,
            AttestationEvidence::credential_bound(
                &record,
                STARTED,
                b64(&build_assertion(&world, &digest, 2)),
            ),
        );

        let mut swapped = trust.clone();
        swapped.apple.as_mut().unwrap().root_pem = world.root_pem.clone();
        assert_eq!(
            attestation_of(&input, Some(&swapped)),
            (
                json!({"outcome": "verified_credential_bound", "platform": "ios"}),
                json!("accept")
            )
        );
        assert_eq!(
            attestation_of(&input, Some(&trust)),
            (
                json!({"outcome": "invalid", "reason": "untrusted_chain"}),
                json!("reject")
            )
        );
        assert_eq!(
            attestation_of(&input, None).0,
            json!({"outcome": "unverifiable", "platform": "ios"})
        );
    }

    /// Play Integrity keys in the profile become the Play trust input for the
    /// app's package, and verify a token minted under them for that package.
    #[test]
    fn profile_play_keys_verify_android_evidence_for_the_apps_package() {
        let kek = [9u8; 32];
        let signer = p256_key(b"trust-inputs-play");
        let (decryption_key_b64, verification_key_b64) = play_keys_b64(&kek, &signer);
        let mut with_keys = profile();
        with_keys["play_integrity_response_keys"] = json!({
            "decryption_key_b64": decryption_key_b64,
            "verification_key_b64": verification_key_b64,
        });
        let trust = from_sources(&with_keys, &tauri_conf()).unwrap();
        let package = trust.play_integrity.as_ref().unwrap().package_name.clone();
        assert_eq!(package, tauri_conf()["identifier"].as_str().unwrap());

        let key = SigningKey::from_bytes(&[8; 32]);
        let learner = HybridSigningKey::from_ed25519_derived(key.clone())
            .short_did()
            .clone();
        let session = session_nonce(SESSION, STARTED);
        let token = |nonce: &[u8; 32], iv| {
            mint_play_token(&play_verdict(nonce, &package), &kek, &signer, [iv; 12])
        };
        let record = DeviceAttestation {
            platform: Platform::Android,
            nonce_hex: hex::encode(session),
            app_id: package.clone(),
            payload: AttestationPayload::PlayIntegrity {
                token: token(&session, 1),
            },
            captured_at: STARTED.into(),
            companion: None,
        };
        let digest = binding_digest_of(&subject(&learner), &integrity()).unwrap();
        let input = credential(
            &key,
            AttestationEvidence::credential_bound(&record, STARTED, token(&digest, 2)),
        );
        assert_eq!(
            attestation_of(&input, Some(&trust)),
            (
                json!({"outcome": "verified_credential_bound", "platform": "android"}),
                json!("accept")
            )
        );
        assert_eq!(
            attestation_of(&input, Some(&generated())).0,
            json!({"outcome": "unverifiable", "platform": "android"})
        );
    }
}
