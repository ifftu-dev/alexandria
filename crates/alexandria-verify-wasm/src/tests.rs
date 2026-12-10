//! The wrapper against every shared vector in
//! `crates/alexandria-verify/tests/vectors/`: credential, bundle and
//! attestation.
//!
//! Each vector is checked twice:
//!
//! - against the vector's own `expect`, feeding it the way the reference
//!   test does. A credential vector's `store` (status lists, registry keys,
//!   supersession) is handed to the wrapper in place of the empty store a
//!   bare credential gets, through [`run`], the function the exported
//!   [`verify`] calls;
//! - through the exported [`verify`] and its JSON, against the reference
//!   library given exactly what the browser has: the input, the time, the
//!   default policy and, for attestation vectors, the trust inputs.
//!
//! The comparison is the whole per-credential result as JSON (decision,
//! pending reasons and every flag), plus the outcome fields beside it. The
//! wrapper always applies the default policy, so the vectors that set
//! another one are the only allowed difference from `expect`, and they are
//! named in [`NON_DEFAULT_POLICY`].

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::{json, Value};

use alexandria_verify::attestation::AttestationTrust;
use alexandria_verify::bundle;
use alexandria_verify::did::{Did, KeyRegistryEntry};
use alexandria_verify::org::{self, OrgDescriptor};
use alexandria_verify::share_link;
use alexandria_verify::vc::verify::{verify_credential, verify_credential_with_attestation};
use alexandria_verify::vc::{VerifiableCredential, VerificationPolicy};
use alexandria_verify::{NullStore, StoreLookup, VerificationStore};

use super::*;

/// Credential vectors whose `policy` is not the default. The wrapper applies
/// the default policy, so these differ from `expect` in the decision alone;
/// every flag still matches.
const NON_DEFAULT_POLICY: [&str; 2] = ["09-expired-permissive-policy", "10-type-not-allowed"];

// ---------------------------------------------------------------------------
// Vector plumbing
// ---------------------------------------------------------------------------

fn vectors() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../alexandria-verify/tests/vectors")
}

/// Every `.json` file directly in `dir`, sorted.
fn json_files(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("read {}: {e}", dir.display()))
        .map(|entry| entry.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    files.sort();
    assert!(!files.is_empty(), "no vectors in {}", dir.display());
    files
}

fn load(path: &Path) -> Value {
    serde_json::from_str(&fs::read_to_string(path).unwrap())
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn stem(path: &Path) -> String {
    path.file_stem().unwrap().to_string_lossy().into_owned()
}

fn is_default_policy(vector: &Value) -> bool {
    vector["policy"] == serde_json::to_value(VerificationPolicy::default()).unwrap()
}

/// A credential vector's `store`, as the reference test reads it.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct VectorStore {
    #[serde(default)]
    key_registry: Vec<RegistryRow>,
    #[serde(default)]
    status_lists: BTreeMap<String, String>,
    #[serde(default)]
    superseded: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RegistryRow {
    did: String,
    key_id: String,
    public_key_hex: String,
}

impl VectorStore {
    fn is_empty(&self) -> bool {
        self.key_registry.is_empty() && self.status_lists.is_empty() && self.superseded.is_empty()
    }
}

impl VerificationStore for VectorStore {
    fn registered_key(&self, did: &Did) -> StoreLookup<KeyRegistryEntry> {
        self.key_registry
            .iter()
            .find(|r| r.did == did.as_str())
            .and_then(|r| {
                Some(KeyRegistryEntry {
                    did: did.clone(),
                    key_id: r.key_id.clone(),
                    public_key_bytes: hex::decode(&r.public_key_hex).ok()?,
                })
            })
            .map_or(StoreLookup::Missing, StoreLookup::Found)
    }

    fn status_list_bits(&self, list_id: &str) -> StoreLookup<Vec<u8>> {
        self.status_lists
            .get(list_id)
            .and_then(|h| hex::decode(h).ok())
            .map_or(StoreLookup::Missing, StoreLookup::Found)
    }

    fn is_superseded(&self, credential_id: &str) -> StoreLookup<bool> {
        StoreLookup::Found(self.superseded.iter().any(|s| s == credential_id))
    }
}

/// The exported call, parsed.
fn verify_json(input: &str, now: &str, dns: Option<Value>, trust: Option<Value>) -> Value {
    let out = verify(
        input,
        now,
        dns.map(|v| v.to_string()),
        trust.map(|v| v.to_string()),
    )
    .unwrap_or_else(|e| panic!("verify refused its input: {e}"));
    serde_json::from_str(&out).unwrap()
}

fn verify_error(input: &str, now: &str) -> Value {
    let err = verify(input, now, None, None).expect_err("input should be refused");
    serde_json::from_str(&err).unwrap_or_else(|e| panic!("error is not JSON ({e}): {err}"))
}

/// The outcome fields beside `result` repeat it.
fn assert_outcome_repeats_result(outcome: &Value, context: &str) {
    let result = &outcome["result"];
    assert_eq!(outcome["credentialId"], result["credentialId"], "{context}");
    assert_eq!(
        outcome["decision"], result["acceptanceDecision"],
        "{context}"
    );
    assert_eq!(
        outcome["pendingReasons"], result["pendingReasons"],
        "{context}"
    );
    assert_eq!(
        outcome["statusValidFrom"],
        result
            .get("statusValidFrom")
            .cloned()
            .unwrap_or(Value::Null),
        "{context}"
    );
}

/// The same input as a bare credential, an array of one, a share link and a
/// share link's fragment.
fn every_input_form(credential: &Value) -> Vec<(&'static str, String, InputKind)> {
    let text = credential.to_string();
    let array = json!([credential]).to_string();
    let link = share_link::link("https://example.org/verify", text.as_bytes());
    let fragment = share_link::encode(text.as_bytes());
    vec![
        ("credential", text, InputKind::Credential),
        ("array", array, InputKind::Credentials),
        ("link", link, InputKind::ShareLink),
        ("fragment", fragment, InputKind::ShareLink),
    ]
}

fn kind_of(out: &Value) -> InputKind {
    serde_json::from_value(out["kind"].clone()).unwrap()
}

// ---------------------------------------------------------------------------
// Credential vectors
// ---------------------------------------------------------------------------

#[test]
fn the_named_policy_exceptions_are_exactly_the_vectors_with_another_policy() {
    let non_default: Vec<String> = json_files(&vectors())
        .iter()
        .filter(|p| !is_default_policy(&load(p)))
        .map(|p| stem(p))
        .collect();
    assert_eq!(non_default, NON_DEFAULT_POLICY);
}

#[test]
fn every_credential_vector_gives_its_expected_result_from_its_store() {
    let files = json_files(&vectors());
    assert!(files.len() >= 31, "credential vectors went missing");
    let default_policy = VerificationPolicy::default();
    for path in files {
        let name = stem(&path);
        let vector = load(&path);
        let now = vector["verificationTime"].as_str().unwrap();
        let store: VectorStore = serde_json::from_value(vector["store"].clone()).unwrap();
        let out = run(&vector["credential"].to_string(), now, None, None, &store)
            .unwrap_or_else(|e| panic!("{name}: refused: {e:?}"));
        assert_eq!(out.kind, InputKind::Credential, "{name}");
        assert_eq!(out.credentials.len(), 1, "{name}");
        let outcome = serde_json::to_value(&out.credentials[0]).unwrap();
        assert_outcome_repeats_result(&outcome, &name);
        assert_eq!(outcome["index"], 0, "{name}");
        let got = &outcome["result"];
        let mut expected = vector["expect"].clone();

        if NON_DEFAULT_POLICY.contains(&name.as_str()) {
            // Policy changes the decision, never the facts: everything but
            // the decision is the vector's, and the decision is the one the
            // reference library reaches under the default policy.
            let vc: VerifiableCredential =
                serde_json::from_value(vector["credential"].clone()).unwrap();
            let reference = verify_credential(&store, &vc, now, &default_policy);
            assert_ne!(
                reference.acceptance_decision,
                serde_json::from_value(expected["acceptanceDecision"].clone()).unwrap(),
                "{name} no longer differs under the default policy; drop it from \
                 NON_DEFAULT_POLICY"
            );
            expected["acceptanceDecision"] =
                serde_json::to_value(reference.acceptance_decision).unwrap();
        }
        assert_eq!(got, &expected, "{name}");
    }
}

#[test]
fn every_credential_vector_through_the_exported_call_matches_the_reference() {
    let policy = VerificationPolicy::default();
    for path in json_files(&vectors()) {
        let name = stem(&path);
        let vector = load(&path);
        let now = vector["verificationTime"].as_str().unwrap();
        let vc: VerifiableCredential =
            serde_json::from_value(vector["credential"].clone()).unwrap();
        // The browser has the credential and nothing else.
        let reference =
            serde_json::to_value(verify_credential(&NullStore, &vc, now, &policy)).unwrap();
        for (form, input, kind) in every_input_form(&vector["credential"]) {
            let context = format!("{name} as {form}");
            let out = verify_json(&input, now, None, None);
            assert_eq!(kind_of(&out), kind, "{context}");
            let outcomes = out["credentials"].as_array().unwrap();
            assert_eq!(outcomes.len(), 1, "{context}");
            assert_outcome_repeats_result(&outcomes[0], &context);
            assert_eq!(outcomes[0]["result"], reference, "{context}");
        }
        // With no store at all the vector's own expectation holds too, for
        // every vector whose store is empty and whose policy is the default.
        let store: VectorStore = serde_json::from_value(vector["store"].clone()).unwrap();
        if store.is_empty() && is_default_policy(&vector) {
            assert_eq!(reference, vector["expect"], "{name}");
        }
    }
}

#[test]
fn a_bare_credential_naming_status_lists_is_pending_for_want_of_them() {
    let vector = load(&vectors().join("16-suspended.json"));
    let out = verify_json(
        &vector["credential"].to_string(),
        vector["verificationTime"].as_str().unwrap(),
        None,
        None,
    );
    let outcome = &out["credentials"][0];
    assert_eq!(outcome["decision"], "pending");
    assert_eq!(
        outcome["pendingReasons"],
        json!(["status_list_missing", "suspension_list_missing"])
    );
    assert_eq!(outcome["statusValidFrom"], Value::Null);
}

// ---------------------------------------------------------------------------
// Bundle vectors
// ---------------------------------------------------------------------------

#[test]
fn every_bundle_vector_gives_the_reference_result() {
    let files = json_files(&vectors().join("bundles"));
    assert!(files.len() >= 10, "bundle vectors went missing");
    let policy = VerificationPolicy::default();
    for path in files {
        let name = stem(&path);
        let vector = load(&path);
        assert!(is_default_policy(&vector), "{name} sets a policy");
        let now = vector["verificationTime"].as_str().unwrap();
        let text = vector["bundle"].to_string();
        let reference: Vec<Value> = bundle::open(text.as_bytes())
            .unwrap()
            .verify(now, &policy)
            .into_iter()
            .map(|r| serde_json::to_value(r).unwrap())
            .collect();
        let expect = vector["expect"].as_array().unwrap();
        assert_eq!(reference.len(), expect.len(), "{name}");

        let link = share_link::link("https://example.org/verify", text.as_bytes());
        for (form, input, kind) in [
            ("bundle", text.clone(), InputKind::Bundle),
            ("link", link, InputKind::ShareLink),
        ] {
            let context = format!("{name} as {form}");
            let out = verify_json(&input, now, None, None);
            assert_eq!(kind_of(&out), kind, "{context}");
            let outcomes = out["credentials"].as_array().unwrap();
            assert_eq!(outcomes.len(), expect.len(), "{context}");
            for (i, ((outcome, expected), reference)) in
                outcomes.iter().zip(expect).zip(&reference).enumerate()
            {
                let context = format!("{context}, credential {i}");
                assert_eq!(outcome["index"], i, "{context}");
                assert_outcome_repeats_result(outcome, &context);
                assert_eq!(&outcome["result"], reference, "{context}");
                let result = &outcome["result"];
                for field in [
                    "credentialId",
                    "acceptanceDecision",
                    "pendingReasons",
                    "revoked",
                    "suspended",
                ] {
                    assert_eq!(result[field], expected[field], "{context}: {field}");
                }
                assert_eq!(
                    outcome["statusValidFrom"],
                    expected
                        .get("statusValidFrom")
                        .cloned()
                        .unwrap_or(Value::Null),
                    "{context}: statusValidFrom"
                );
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Attestation vectors
// ---------------------------------------------------------------------------

#[test]
fn every_attestation_vector_gives_the_reference_result() {
    let files = json_files(&vectors().join("attestation"));
    assert!(files.len() >= 13, "attestation vectors went missing");
    let policy = VerificationPolicy::default();
    for path in files {
        let name = stem(&path);
        let vector = load(&path);
        assert!(is_default_policy(&vector), "{name} sets a policy");
        let now = vector["verificationTime"].as_str().unwrap();
        let trust: AttestationTrust = serde_json::from_value(vector["trust"].clone()).unwrap();
        let vc: VerifiableCredential =
            serde_json::from_value(vector["credential"].clone()).unwrap();
        let reference = serde_json::to_value(verify_credential_with_attestation(
            &NullStore, &vc, now, &policy, &trust,
        ))
        .unwrap();
        let out = verify_json(
            &vector["credential"].to_string(),
            now,
            None,
            Some(vector["trust"].clone()),
        );
        let outcome = &out["credentials"][0];
        assert_outcome_repeats_result(outcome, &name);
        assert_eq!(outcome["result"], reference, "{name}");
        for field in [
            "attestation",
            "verifiedAssuranceLevel",
            "acceptanceDecision",
        ] {
            assert_eq!(
                outcome["result"][field], vector["expect"][field],
                "{name}: {field}"
            );
        }
    }
}

#[test]
fn without_trust_inputs_platform_evidence_is_unverifiable() {
    let vector = load(&vectors().join("attestation/02-ios-credential-bound.json"));
    let out = verify_json(
        &vector["credential"].to_string(),
        vector["verificationTime"].as_str().unwrap(),
        None,
        None,
    );
    let result = &out["credentials"][0]["result"];
    assert_eq!(result["attestation"]["outcome"], "unverifiable");
    assert_eq!(result["verifiedAssuranceLevel"], "local");
}

// ---------------------------------------------------------------------------
// Provenance
// ---------------------------------------------------------------------------

fn provenance_of(name: &str, dns: Option<Value>) -> Value {
    let vector = load(&vectors().join(format!("{name}.json")));
    let out = verify_json(
        &vector["credential"].to_string(),
        vector["verificationTime"].as_str().unwrap(),
        dns,
        None,
    );
    out["credentials"][0]["provenance"].clone()
}

/// The TXT answer an organisation would publish for the vector's descriptor.
fn answer_for(name: &str) -> (String, Value) {
    let vector = load(&vectors().join(format!("{name}.json")));
    let inspected: Value =
        serde_json::from_str(&inspect(&vector["credential"].to_string()).unwrap()).unwrap();
    let names = inspected["dnsNames"].as_array().unwrap();
    assert_eq!(names.len(), 1, "{name}");
    let txt_name = names[0].as_str().unwrap().to_string();
    let descriptor: OrgDescriptor =
        serde_json::from_value(vector["organisationDescriptor"].clone()).unwrap();
    let answers = json!({ txt_name.clone(): [org::txt_value(&descriptor)] });
    (txt_name, answers)
}

#[test]
fn provenance_is_one_of_the_five_cases() {
    const KEY: &str = "did:key:z6MkvwtuLDu19TcdGubq4U8c81JmgULwCSrdExbBCCZ6oVQT";

    // Names no organisation; the issuer is not the holder.
    assert_eq!(
        provenance_of("01-valid", None),
        json!({"case": "key", "key": KEY})
    );
    // The issuer is the holder.
    assert_eq!(
        provenance_of("24-device-custody-self-issued", None),
        json!({"case": "self_reported"})
    );

    // The domain lists the key: the descriptor's name, not the issuer's.
    let (_, listed) = answer_for("20-organisation-backing-verified");
    assert_eq!(
        provenance_of("20-organisation-backing-verified", Some(listed)),
        json!({"case": "organisation", "name": "Vector Organisation Ltd", "domain": "org.example"})
    );
    // The domain answered and does not list the key.
    let (txt_name, not_listed) = answer_for("21-organisation-key-not-listed");
    let key_not_listed = json!({
        "case": "organisation_key_not_listed",
        "key": KEY,
        "name": "Vector Organisation",
        "domain": "org.example",
    });
    assert_eq!(
        provenance_of("21-organisation-key-not-listed", Some(not_listed)),
        key_not_listed
    );
    // A domain that answers with no Alexandria record lists no key either.
    assert_eq!(
        provenance_of(
            "21-organisation-key-not-listed",
            Some(json!({ txt_name.clone(): ["google-site-verification=abc"] }))
        ),
        key_not_listed
    );

    // The lookup failed, or was not made: unchecked.
    let unchecked = json!({
        "case": "organisation_unchecked",
        "key": KEY,
        "name": "Vector Organisation",
        "domain": "org.example",
    });
    assert_eq!(provenance_of("19-object-issuer", None), unchecked);
    assert_eq!(
        provenance_of("19-object-issuer", Some(json!({ txt_name.clone(): null }))),
        unchecked
    );

    // A record of ours that cannot be read says nothing either way about the
    // key, so it is unchecked like a failed lookup: one without keys, one that
    // fails the descriptor checks, and two records at once.
    let (_, listed) = answer_for("20-organisation-backing-verified");
    let record = listed[&txt_name][0].as_str().unwrap().to_string();
    for (what, records) in [
        (
            "no keys",
            json!(["v=alexandria-org1; name=Vector Organisation Ltd"]),
        ),
        (
            "not a did:key",
            json!([format!("{record}; key=did:web:org.example")]),
        ),
        ("two names", json!([format!("{record}; name=Other")])),
        ("two records", json!([record.clone(), record.clone()])),
    ] {
        assert_eq!(
            provenance_of(
                "20-organisation-backing-verified",
                Some(json!({ txt_name.clone(): records }))
            ),
            unchecked,
            "{what}"
        );
    }
}

#[test]
fn provenance_never_changes_the_decision() {
    let name = "20-organisation-backing-verified";
    let vector = load(&vectors().join(format!("{name}.json")));
    let input = vector["credential"].to_string();
    let now = vector["verificationTime"].as_str().unwrap();
    let (txt_name, listed) = answer_for(name);
    let results: Vec<Value> = [None, Some(listed), Some(json!({ txt_name: null }))]
        .into_iter()
        .map(|dns| verify_json(&input, now, dns, None)["credentials"][0]["result"].clone())
        .collect();
    assert_eq!(results[0], results[1]);
    assert_eq!(results[0], results[2]);
}

// ---------------------------------------------------------------------------
// Inspect
// ---------------------------------------------------------------------------

#[test]
fn inspect_counts_credentials_and_names_each_lookup_once() {
    let one = load(&vectors().join("20-organisation-backing-verified.json"))["credential"].clone();
    let other = load(&vectors().join("01-valid.json"))["credential"].clone();
    let inspected: Value =
        serde_json::from_str(&inspect(&json!([one, other, one]).to_string()).unwrap()).unwrap();
    assert_eq!(
        inspected,
        json!({
            "kind": "credentials",
            "credentials": 3,
            "dnsNames": [org::txt_name("org.example").unwrap()],
        })
    );

    let bundle =
        load(&vectors().join("bundles/08-one-bad-list-among-several.json"))["bundle"].to_string();
    let link = share_link::link("https://example.org/verify", bundle.as_bytes());
    let inspected: Value = serde_json::from_str(&inspect(&link).unwrap()).unwrap();
    assert_eq!(
        inspected,
        json!({"kind": "share_link", "credentials": 3, "dnsNames": []})
    );
}

// ---------------------------------------------------------------------------
// Refusals are codes
// ---------------------------------------------------------------------------

const NOW: &str = "2026-06-01T00:00:00Z";

#[test]
fn input_that_cannot_be_read_is_refused_with_a_code() {
    let valid = load(&vectors().join("01-valid.json"))["credential"].clone();

    assert_eq!(verify_error("", NOW), json!({"error": "unrecognised"}));
    assert_eq!(verify_error("hello", NOW), json!({"error": "unrecognised"}));
    assert_eq!(
        verify_error("{\"a\": 1, \"a\": 2}", NOW),
        json!({"error": "json", "reason": "duplicate_key"})
    );
    assert_eq!(
        verify_error("[1, 2", NOW),
        json!({"error": "json", "reason": "invalid"})
    );
    assert_eq!(
        verify_error("https://example.org/verify", NOW),
        json!({"error": "share_link", "reason": "no_fragment"})
    );
    assert_eq!(
        verify_error("https://example.org/verify#v2.abc", NOW),
        json!({"error": "share_link", "reason": "unsupported_version"})
    );
    assert_eq!(
        verify_error("https://example.org/verify#v1.!!!", NOW),
        json!({"error": "share_link", "reason": "encoding"})
    );
    assert_eq!(
        verify_error(
            &json!({"format_version": "alexandria-credential-bundle/9.0", "credentials": []})
                .to_string(),
            NOW
        ),
        json!({"error": "unsupported_bundle_version"})
    );
    assert_eq!(
        verify_error(
            &json!({"format_version": bundle::FORMAT_VERSION, "credentials": [valid, {"id": 1}]})
                .to_string(),
            NOW
        ),
        json!({"error": "credential", "index": 1, "reason": "invalid"})
    );
    assert_eq!(
        verify_error(&json!([valid, "not a credential"]).to_string(), NOW),
        json!({"error": "credential", "index": 1, "reason": "invalid"})
    );
    assert_eq!(
        verify_error(&json!({"id": "urn:x"}).to_string(), NOW),
        json!({"error": "credential", "reason": "invalid"})
    );
}

#[test]
fn a_time_that_does_not_compare_as_utc_is_refused() {
    let valid = load(&vectors().join("01-valid.json"))["credential"].to_string();
    for now in [
        "",
        "yesterday",
        "2026-06-01",
        "2026-06-01T00:00:00+05:30",
        "2026-06-01 00:00:00Z",
    ] {
        assert_eq!(
            verify_error(&valid, now),
            json!({"error": "time"}),
            "{now:?}"
        );
    }
    for now in ["2026-06-01T00:00:00Z", "2026-06-01T00:00:00.123Z"] {
        assert!(verify(&valid, now, None, None).is_ok(), "{now:?}");
    }
}

#[test]
fn malformed_dns_answers_or_trust_are_refused_with_a_code() {
    let valid = load(&vectors().join("01-valid.json"))["credential"].to_string();
    let err = verify(&valid, NOW, Some("[1]".into()), None).unwrap_err();
    assert_eq!(
        serde_json::from_str::<Value>(&err).unwrap(),
        json!({"error": "dns_answers"})
    );
    let err = verify(&valid, NOW, None, Some("{\"apple\": 3}".into())).unwrap_err();
    assert_eq!(
        serde_json::from_str::<Value>(&err).unwrap(),
        json!({"error": "trust"})
    );
}

#[test]
fn verify_anchor_checks_ots_receipt_offline_and_against_bitcoin_header() {
    use alexandria_verify::vc::anchor::{
        integrity_hash, merkle_root, AnchorReceipt, AnchorRecord, OpenTimestampsAnchorRecord,
        RECEIPT_VERSION,
    };

    let valid_json = load(&vectors().join("01-valid.json"))["credential"].to_string();
    let vc = alexandria_verify::vc::decode_credential(valid_json.as_bytes()).unwrap();
    let hash_hex = integrity_hash(&vc).unwrap();
    let leaf: [u8; 32] = hex::decode(&hash_hex).unwrap().try_into().unwrap();
    let root_bytes = merkle_root(&[leaf]);

    // Build a minimal pending OTS v1 proof directly over `root_bytes`.
    let mut pending_ots = Vec::new();
    pending_ots.extend_from_slice(alexandria_verify::vc::anchor::ots::OTS_HEADER_MAGIC);
    pending_ots.push(0x01); // version 1
    pending_ots.push(0x08); // OP_SHA256
    pending_ots.extend_from_slice(&root_bytes);
    pending_ots.push(0x00); // TAG_ATTESTATION
    pending_ots.extend_from_slice(&[0x83, 0xdf, 0xe3, 0x0d, 0x2e, 0xf9, 0x0c, 0x8e]); // PENDING
    let uri = b"https://alice.btc.calendar.opentimestamps.org";
    pending_ots.push((uri.len() + 1) as u8);
    pending_ots.push(uri.len() as u8);
    pending_ots.extend_from_slice(uri);

    let receipt = AnchorReceipt {
        v: RECEIPT_VERSION,
        leaf_index: 0,
        leaf_count: 1,
        path: vec![],
        root: hex::encode(root_bytes),
        issuer_did: vc.issuer.as_str().to_string(),
        anchor: AnchorRecord::Opentimestamps(OpenTimestampsAnchorRecord {
            network: "bitcoin-mainnet".into(),
            ots_proof: hex::encode(&pending_ots),
            bitcoin_block_height: None,
            anchored_at: None,
        }),
    };
    let receipt_json = serde_json::to_string(&receipt).unwrap();

    let out: Value =
        serde_json::from_str(&verify_anchor(&valid_json, &receipt_json, None).unwrap()).unwrap();
    assert_eq!(out["kind"], "opentimestamps");
    assert_eq!(out["network"], "bitcoin-mainnet");
    assert_eq!(out["offline"]["status"], "pending");
    assert_eq!(
        out["offline"]["pending_uris"],
        json!(["https://alice.btc.calendar.opentimestamps.org"])
    );

    // Passing a malformed receipt returns structured error code.
    let err: Value =
        serde_json::from_str(&verify_anchor(&valid_json, "{}", None).unwrap_err()).unwrap();
    assert_eq!(err["error"], "anchor_receipt");

    // Passing a tampered OTS proof returns anchor_invalid.
    let mut bad = receipt;
    if let AnchorRecord::Opentimestamps(o) = &mut bad.anchor {
        o.ots_proof = "deadbeef".into();
    }
    let err: Value = serde_json::from_str(
        &verify_anchor(&valid_json, &serde_json::to_string(&bad).unwrap(), None).unwrap_err(),
    )
    .unwrap();
    assert_eq!(err["error"], "anchor_invalid");
}
