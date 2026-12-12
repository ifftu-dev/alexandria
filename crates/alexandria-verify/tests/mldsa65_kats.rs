//! Known-Answer Tests for `mldsa65-jcs-2024` and FIPS 204 ML-DSA-65.
//!
//! Covers:
//! 1. Official W3C Quantum-Resistant Cryptosuites Editor's Draft
//!    `mldsa65-jcs-2024` signed credential and SHA-384 hashing vector
//!    (`testVectors/mldsa65-jcs-2024/signed-mldsa65-jcs-2024.json`).
//! 2. Official NIST ACVP `ML-DSA-sigVer-FIPS204` ML-DSA-65 external pure
//!    vectors (valid and invalid) and C2SP Wycheproof `mldsa_65_verify_test`
//!    edge-case vectors (valid, bad key/signature lengths, invalid hint
//!    encoding, and boundary norm/hint conditions).

use alexandria_verify::did::{
    decode_mldsa65_multibase, MLDSA65_PUBLIC_KEY_LEN, MLDSA65_SIGNATURE_LEN,
};
use alexandria_verify::vc::suite::{
    Cryptosuite, MlDsa65Jcs2024Suite, SuitePublicKey, SuiteRegistry, MLDSA65_JCS_2024,
};
use fips204::ml_dsa_65::PublicKey as MlDsa65PublicKey;
use fips204::traits::{SerDes as _, Verifier as _};
use serde::Deserialize;
use serde_json::Value;

#[test]
fn official_w3c_mldsa65_jcs_2024_vector_verifies_bit_for_bit() {
    let raw = include_str!("vectors/mldsa65/w3c-signed-mldsa65-jcs-2024.json");
    let expected_hash = include_str!("vectors/mldsa65/w3c-hashing-mldsa65-jcs-2024.txt").trim();

    let mut doc: Value = serde_json::from_str(raw).expect("valid W3C vector JSON");
    let proof = doc
        .as_object_mut()
        .expect("object")
        .remove("proof")
        .expect("proof present");

    let suite = SuiteRegistry::default();
    let mldsa = suite
        .get(MLDSA65_JCS_2024)
        .expect("mldsa65-jcs-2024 registered");

    // 1. Exact SHA-384 96-byte hashData matches the published W3C test vector.
    let hash_data = mldsa.hash_data(&doc, &proof).expect("hash_data");
    assert_eq!(hash_data.len(), 96);
    assert_eq!(hex::encode(&hash_data), expected_hash);

    // 2. Public key decodes from the W3C vector's Multikey multibase (`ukSR...`, multicodec 0x1211).
    let vm = proof["verificationMethod"]
        .as_str()
        .expect("verificationMethod");
    let multibase = vm
        .strip_prefix("did:key:")
        .expect("W3C test vector verificationMethod")
        .split('#')
        .next()
        .unwrap();
    let pk = decode_mldsa65_multibase(multibase).expect("decode ML-DSA-65 multibase key");
    let key = SuitePublicKey::MlDsa65(Box::new(pk));

    // 3. Valid signature verifies.
    assert!(
        mldsa.verify_proof(&doc, &proof, &key).expect("verify"),
        "official W3C mldsa65-jcs-2024 vector must verify"
    );

    // 4. Tampered payload fails.
    let mut tampered_doc = doc.clone();
    tampered_doc["name"] = Value::String("Tampered Document".into());
    assert!(
        !mldsa
            .verify_proof(&tampered_doc, &proof, &key)
            .expect("verify"),
        "tampered document must be rejected"
    );

    // 5. Tampered proofValue fails.
    let mut tampered_proof = proof.clone();
    let pv = proof["proofValue"].as_str().unwrap();
    let mut sig =
        alexandria_verify::vc::sign::multibase_base64url_decode(pv).expect("decode proofValue");
    assert_eq!(sig.len(), MLDSA65_SIGNATURE_LEN);
    *sig.last_mut().unwrap() ^= 0x01;
    tampered_proof["proofValue"] =
        Value::String(alexandria_verify::vc::sign::multibase_base64url(&sig));
    assert!(
        !mldsa
            .verify_proof(&doc, &tampered_proof, &key)
            .expect("verify"),
        "tampered signature must be rejected"
    );

    // 6. Hoisted @context mismatch fails.
    let mut bad_ctx_proof = proof.clone();
    bad_ctx_proof["@context"] = serde_json::json!([
        "https://www.w3.org/ns/credentials/v2",
        "https://example.invalid/other"
    ]);
    assert!(
        !MlDsa65Jcs2024Suite
            .verify_proof(&doc, &bad_ctx_proof, &key)
            .expect("verify"),
        "mismatched proof @context must be rejected"
    );
}

#[derive(Deserialize)]
struct KatBundle {
    cases: Vec<KatCase>,
}

#[derive(Deserialize)]
struct KatCase {
    id: String,
    pk: String,
    msg: String,
    ctx: String,
    sig: String,
    valid: bool,
}

fn verify_raw_mldsa65(pk: &[u8], msg: &[u8], ctx: &[u8], sig: &[u8]) -> bool {
    let Ok(pk_arr): Result<[u8; MLDSA65_PUBLIC_KEY_LEN], _> = pk.try_into() else {
        return false;
    };
    let Ok(sig_arr): Result<[u8; MLDSA65_SIGNATURE_LEN], _> = sig.try_into() else {
        return false;
    };
    let Ok(vk) = MlDsa65PublicKey::try_from_bytes(pk_arr) else {
        return false;
    };
    vk.verify(msg, &sig_arr, ctx)
}

#[test]
fn fips204_acvp_and_wycheproof_mldsa65_kats() {
    let bundle: KatBundle =
        serde_json::from_str(include_str!("vectors/mldsa65/fips204-mldsa65-kats.json"))
            .expect("valid KAT bundle");
    assert!(bundle.cases.len() >= 9);
    for case in &bundle.cases {
        let pk = hex::decode(&case.pk).expect("pk hex");
        let msg = hex::decode(&case.msg).expect("msg hex");
        let ctx = hex::decode(&case.ctx).expect("ctx hex");
        let sig = hex::decode(&case.sig).expect("sig hex");
        let got = verify_raw_mldsa65(&pk, &msg, &ctx, &sig);
        assert_eq!(
            got, case.valid,
            "KAT {} failed: got={got}, expected={}",
            case.id, case.valid
        );
    }
}
