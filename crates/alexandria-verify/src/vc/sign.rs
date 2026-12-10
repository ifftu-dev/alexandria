//! Sign a credential with a W3C Data Integrity proof set carrying both
//! `eddsa-jcs-2022` (classical Ed25519) and `mldsa65-jcs-2024` (post-quantum
//! FIPS 204 ML-DSA-65).
//!
//! Both suites canonicalize with JCS (RFC 8785), so verifying needs no JSON-LD
//! processor and no network context fetching:
//!
//! - `eddsa-jcs-2022` (VC-DI-EdDSA 1.0 §3.3):
//!   ```text
//!   proofConfig = proof options without proofValue, plus the document's @context
//!   hashData    = SHA-256(JCS(proofConfig)) || SHA-256(JCS(document without proof))
//!   proofValue  = multibase-base58btc( Ed25519-sign(hashData) )          // prefix 'z'
//!   ```
//! - `mldsa65-jcs-2024` (W3C Quantum-Resistant Cryptosuites Editor's Draft):
//!   ```text
//!   proofConfig = proof options without proofValue, with @context injected
//!   hashData    = SHA-384(JCS(proofConfig)) || SHA-384(JCS(document without proof))
//!   proofValue  = multibase-base64url-nopad( ML-DSA-65-sign(hashData) )  // prefix 'u'
//!   ```

use ed25519_dalek::{Signer, SigningKey};
use fips204::ml_dsa_65::{self, PrivateKey as MlDsa65PrivateKey};
use fips204::traits::{KeyGen as _, SerDes as _, Signer as _};
use sha2::{Digest, Sha256};

use super::suite::{EddsaJcs2022Suite, MlDsa65Jcs2024Suite, EDDSA_JCS_2022, MLDSA65_JCS_2024};
use super::{
    canonicalize::canonicalize, Proof, VcError, VerifiableCredential, DATA_INTEGRITY_PROOF,
};
use crate::did::{
    encode_mldsa65_multibase, hkdf_sha256_expand, Did, IdentityPublicKeys, VerificationMethodRef,
    KEY_ID_ED25519, KEY_ID_MLDSA65, MLDSA65_PUBLIC_KEY_LEN, MLDSA65_SIGNATURE_LEN,
    SLHDSA192S_PUBLIC_KEY_LEN, XWING_PUBLIC_KEY_LEN,
};

/// ML-DSA-65 (FIPS 204) credential signing keypair, derived from a 32-byte
/// seed. Wipes secret material on drop (`ZeroizeOnDrop` on the inner
/// `fips204::ml_dsa_65::PrivateKey`).
#[derive(Clone)]
pub struct MlDsa65SigningKey {
    public_key: Box<[u8; MLDSA65_PUBLIC_KEY_LEN]>,
    private_key: Box<MlDsa65PrivateKey>,
}

impl std::fmt::Debug for MlDsa65SigningKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MlDsa65SigningKey")
            .field("public_key", &"<1952 bytes>")
            .field("private_key", &"<redacted>")
            .finish()
    }
}

impl MlDsa65SigningKey {
    /// Deterministically expand a 32-byte seed into an ML-DSA-65 keypair per
    /// FIPS 204 Algorithm 6 (`ML-DSA.KeyGen_internal`).
    pub fn from_seed(seed: &[u8; 32]) -> Self {
        let (pk, sk) = ml_dsa_65::KG::keygen_from_seed(seed);
        Self {
            public_key: Box::new(pk.into_bytes()),
            private_key: Box::new(sk),
        }
    }

    /// Raw 1,952-byte FIPS 204 ML-DSA-65 public key.
    pub fn public_key_bytes(&self) -> &[u8; MLDSA65_PUBLIC_KEY_LEN] {
        &self.public_key
    }

    /// W3C Multikey `publicKeyMultibase`: `'u'` + unpadded base64url of
    /// `[0x91, 0x24] || raw_public_key`.
    pub fn public_key_multibase(&self) -> String {
        encode_mldsa65_multibase(&self.public_key)
    }

    /// Verification method reference under `issuer`: `<issuer>#key-mldsa65`.
    pub fn verification_method(&self, issuer: &Did) -> VerificationMethodRef {
        mldsa65_verification_method(issuer)
    }

    /// Pure FIPS 204 ML-DSA-65 deterministic signature (`rnd = [0; 32]`, empty
    /// context `ctx = b""`), producing reproducible 3,309-byte signatures for
    /// test vectors and snapshot tests.
    pub fn sign_deterministic(&self, msg: &[u8]) -> Result<[u8; MLDSA65_SIGNATURE_LEN], VcError> {
        self.sign_hedged(msg, &[0u8; 32])
    }

    /// Pure FIPS 204 ML-DSA-65 hedged signature using caller-supplied 32-byte
    /// randomness `rnd` and empty context `ctx = b""`.
    pub fn sign_hedged(
        &self,
        msg: &[u8],
        rnd: &[u8; 32],
    ) -> Result<[u8; MLDSA65_SIGNATURE_LEN], VcError> {
        self.private_key
            .try_sign_with_seed(rnd, msg, &[])
            .map_err(|e| VcError::Signature(format!("ml-dsa-65 sign: {e}")))
    }
}

/// Classical Ed25519 + post-quantum ML-DSA-65 signing keys paired with the
/// full 4-key `did:peer:4` identity document for an Alexandria credential issuer.
#[derive(Clone)]
pub struct HybridSigningKey {
    ed25519: SigningKey,
    mldsa65: MlDsa65SigningKey,
    identity: Box<IdentityPublicKeys>,
    short_did: Did,
    long_did: Did,
}

impl std::fmt::Debug for HybridSigningKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HybridSigningKey")
            .field("ed25519", &"<redacted>")
            .field("mldsa65", &"<redacted>")
            .field("short_did", &self.short_did)
            .finish()
    }
}

impl HybridSigningKey {
    /// Pair Ed25519 and ML-DSA-65 signing keys with the identity's SLH-DSA-SHA2-192s
    /// reserve public key and X-Wing sealing public key, computing the committed
    /// `did:peer:4` short and long identifiers.
    pub fn new_with_identity(
        ed25519: SigningKey,
        mldsa65: MlDsa65SigningKey,
        slhdsa192s_pk: [u8; SLHDSA192S_PUBLIC_KEY_LEN],
        xwing_pk: [u8; XWING_PUBLIC_KEY_LEN],
    ) -> Self {
        let identity = Box::new(IdentityPublicKeys::new(
            ed25519.verifying_key(),
            *mldsa65.public_key_bytes(),
            slhdsa192s_pk,
            xwing_pk,
        ));
        let (short_did, long_did) = identity.to_did_pair();
        Self {
            ed25519,
            mldsa65,
            identity,
            short_did,
            long_did,
        }
    }

    /// Deterministically derive ML-DSA-65 and synthetic SLH-DSA/X-Wing public
    /// key slots from `ed25519` via domain-separated HKDF-SHA256 when no full
    /// BIP-39 wallet is available (unit tests and offline fixtures inside
    /// `alexandria-verify`, which does not link `slh-dsa` or `x-wing`).
    /// Production wallets always call [`Self::new_with_identity`] with real
    /// keys derived independently from the recovery phrase.
    pub fn from_ed25519_derived(ed25519: SigningKey) -> Self {
        const SALT: &[u8] = b"alexandria-pqc-kdf-v1";
        let ikm = ed25519.to_bytes();
        let mut mldsa_seed = [0u8; 32];
        hkdf_sha256_expand(
            &ikm,
            SALT,
            b"alexandria:credential-signing:ml-dsa-65-from-ed25519:v1",
            &mut mldsa_seed,
        );
        let mldsa65 = MlDsa65SigningKey::from_seed(&mldsa_seed);
        mldsa_seed.fill(0);

        let mut slhdsa192s_pk = [0u8; SLHDSA192S_PUBLIC_KEY_LEN];
        hkdf_sha256_expand(
            &ikm,
            SALT,
            b"alexandria:synthetic-reserve:slh-dsa-sha2-192s-pk:v1",
            &mut slhdsa192s_pk,
        );
        let mut xwing_pk = [0u8; XWING_PUBLIC_KEY_LEN];
        hkdf_sha256_expand(
            &ikm,
            SALT,
            b"alexandria:synthetic-sealing:x-wing-pk:v1",
            &mut xwing_pk,
        );

        Self::new_with_identity(ed25519, mldsa65, slhdsa192s_pk, xwing_pk)
    }

    pub fn ed25519(&self) -> &SigningKey {
        &self.ed25519
    }

    pub fn mldsa65(&self) -> &MlDsa65SigningKey {
        &self.mldsa65
    }

    pub fn identity_keys(&self) -> &IdentityPublicKeys {
        &self.identity
    }

    /// Short-form `did:peer:4zQm...` identifier committing to all four keys.
    pub fn short_did(&self) -> &Did {
        &self.short_did
    }

    /// Long-form `did:peer:4zQm...:z...` identifier carrying the encoded key document.
    pub fn long_did(&self) -> &Did {
        &self.long_did
    }
}

/// The unsigned portion of a VC — everything except completed `proof` entries.
///
/// The caller constructs this explicitly; `sign_credential` fills the proof
/// options it owns (type, cryptosuite, verification method when blank) and
/// the proof values, and returns the full signed `VerifiableCredential`.
#[derive(Debug, Clone)]
pub struct UnsignedCredential {
    pub credential: VerifiableCredential,
}

/// The 64 bytes an `eddsa-jcs-2022` signature covers for a single-proof JSON
/// document (such as a `VerifiablePresentation`) carrying `@context` and a
/// single `proof` object.
pub fn hash_data_for(secured: &serde_json::Value) -> Result<[u8; 64], VcError> {
    let object = secured
        .as_object()
        .ok_or_else(|| VcError::InvalidCredential("document is not an object".into()))?;
    let mut config = object
        .get("proof")
        .cloned()
        .ok_or_else(|| VcError::InvalidCredential("document has no proof".into()))?;
    let options = config
        .as_object_mut()
        .ok_or_else(|| VcError::InvalidCredential("proof is not an object".into()))?;
    options.remove("proofValue");
    options.insert(
        "@context".into(),
        object
            .get("@context")
            .cloned()
            .unwrap_or(serde_json::Value::Null),
    );
    let canonical_config = canonicalize(&config)?;

    let mut document = secured.clone();
    document
        .as_object_mut()
        .expect("checked above")
        .remove("proof");
    let canonical_document = canonicalize(&document)?;

    let mut out = [0u8; 64];
    out[..32].copy_from_slice(&Sha256::digest(&canonical_config));
    out[32..].copy_from_slice(&Sha256::digest(&canonical_document));
    Ok(out)
}

/// Sign any single-proof JSON document (such as a `VerifiablePresentation`)
/// whose `proof` holds complete options. Sets `proof.proofValue`.
pub fn sign_document(
    secured: &mut serde_json::Value,
    signing_key: &SigningKey,
) -> Result<(), VcError> {
    if let Some(proof) = secured.get_mut("proof").and_then(|p| p.as_object_mut()) {
        proof.remove("proofValue");
    }
    let signature = signing_key.sign(&hash_data_for(secured)?);
    secured["proof"]["proofValue"] = multibase_base58btc(&signature.to_bytes()).into();
    Ok(())
}

/// Verify the `proofValue` of any single-proof `eddsa-jcs-2022` JSON document
/// against `key`. `Ok(false)` for a malformed or wrong signature.
pub fn verify_document(
    secured: &serde_json::Value,
    key: &ed25519_dalek::VerifyingKey,
) -> Result<bool, VcError> {
    let Some(value) = secured
        .get("proof")
        .and_then(|p| p.get("proofValue"))
        .and_then(|v| v.as_str())
    else {
        return Ok(false);
    };
    let Some(bytes) = multibase_base58btc_decode(value) else {
        return Ok(false);
    };
    let Ok(signature) = ed25519_dalek::Signature::from_slice(&bytes) else {
        return Ok(false);
    };
    Ok(key
        .verify_strict(&hash_data_for(secured)?, &signature)
        .is_ok())
}

/// The Ed25519 verification method reference under `issuer`: `<issuer>#key-ed25519`.
pub fn ed25519_verification_method(issuer: &Did) -> VerificationMethodRef {
    VerificationMethodRef(format!("{}{KEY_ID_ED25519}", issuer.as_str()))
}

/// The ML-DSA-65 verification method reference under `issuer`: `<issuer>#key-mldsa65`.
pub fn mldsa65_verification_method(issuer: &Did) -> VerificationMethodRef {
    VerificationMethodRef(format!("{}{KEY_ID_MLDSA65}", issuer.as_str()))
}

fn document_without_proof(vc: &VerifiableCredential) -> Result<serde_json::Value, VcError> {
    let mut doc = serde_json::to_value(vc)?;
    doc.as_object_mut()
        .ok_or_else(|| VcError::InvalidCredential("credential is not an object".into()))?
        .remove("proof");
    Ok(doc)
}

fn is_controlled_method(vm: &VerificationMethodRef, issuer_did: &Did) -> bool {
    vm.0.strip_prefix(issuer_did.as_str())
        .is_some_and(|rest| rest.len() > 1 && rest.starts_with('#'))
}

fn build_eddsa_proof(
    doc_without_proof: &serde_json::Value,
    signing_key: &SigningKey,
    issuer_did: &Did,
    created: &str,
    preset: Option<&Proof>,
) -> Result<Proof, VcError> {
    let mut proof = match preset {
        Some(existing) => existing.clone(),
        None => Proof::unsigned_for_suite(created, EDDSA_JCS_2022),
    };
    proof.context = None;
    proof.type_ = DATA_INTEGRITY_PROOF.into();
    proof.cryptosuite = EDDSA_JCS_2022.into();
    if proof.created.is_empty() {
        proof.created = created.to_string();
    }
    if proof.proof_purpose.is_empty() {
        proof.proof_purpose = "assertionMethod".into();
    }
    if !is_controlled_method(&proof.verification_method, issuer_did) {
        proof.verification_method = ed25519_verification_method(issuer_did);
    }
    proof.proof_value.clear();

    let proof_value_json = serde_json::to_value(&proof)?;
    let hash = EddsaJcs2022Suite::hash_data_64(doc_without_proof, &proof_value_json)?
        .ok_or_else(|| VcError::InvalidCredential("eddsa proof @context mismatch".into()))?;
    let signature = signing_key.sign(&hash);
    proof.proof_value = multibase_base58btc(&signature.to_bytes());
    Ok(proof)
}

fn build_mldsa65_proof(
    vc: &VerifiableCredential,
    doc_without_proof: &serde_json::Value,
    signing_key: &MlDsa65SigningKey,
    issuer_did: &Did,
    created: &str,
    preset: Option<&Proof>,
    rnd: &[u8; 32],
) -> Result<Proof, VcError> {
    let mut proof = match preset {
        Some(existing) => existing.clone(),
        None => Proof::unsigned_for_suite(created, MLDSA65_JCS_2024),
    };
    // W3C Quantum-Resistant Cryptosuites sets `injectContext = true` for JCS
    // suites: embed the document's `@context` inside the proof object.
    proof.context = Some(vc.context.clone());
    proof.type_ = DATA_INTEGRITY_PROOF.into();
    proof.cryptosuite = MLDSA65_JCS_2024.into();
    if proof.created.is_empty() {
        proof.created = created.to_string();
    }
    if proof.proof_purpose.is_empty() {
        proof.proof_purpose = "assertionMethod".into();
    }
    if !is_controlled_method(&proof.verification_method, issuer_did) {
        proof.verification_method = signing_key.verification_method(issuer_did);
    }
    proof.proof_value.clear();

    let proof_value_json = serde_json::to_value(&proof)?;
    let hash = MlDsa65Jcs2024Suite::hash_data_96(doc_without_proof, &proof_value_json)?
        .ok_or_else(|| VcError::InvalidCredential("mldsa65 proof @context mismatch".into()))?;
    let signature = signing_key.sign_hedged(&hash, rnd)?;
    proof.proof_value = multibase_base64url(&signature);
    Ok(proof)
}

/// Sign the unsigned credential with a hybrid proof set (`eddsa-jcs-2022` +
/// `mldsa65-jcs-2024`) using deterministic ML-DSA-65 signing (`rnd = [0; 32]`).
///
/// `issuer_did` is embedded as-is: callers are expected to pass the DID that
/// `signing_key` controls. An issuer object the caller already set whose `id`
/// is `issuer_did` is kept, name and domain included; any other issuer is
/// replaced by the string form.
pub fn sign_credential(
    unsigned: UnsignedCredential,
    signing_key: &HybridSigningKey,
    issuer_did: &Did,
) -> Result<VerifiableCredential, VcError> {
    sign_credential_hedged(unsigned, signing_key, issuer_did, &[0u8; 32])
}

/// Like [`sign_credential`], using caller-supplied 32-byte hedging randomness
/// `mldsa_rnd` for FIPS 204 ML-DSA-65 signing.
pub fn sign_credential_hedged(
    mut unsigned: UnsignedCredential,
    signing_key: &HybridSigningKey,
    issuer_did: &Did,
    mldsa_rnd: &[u8; 32],
) -> Result<VerifiableCredential, VcError> {
    let vc = &mut unsigned.credential;
    if vc.issuer.id() != issuer_did {
        vc.issuer = issuer_did.clone().into();
    }
    if vc.issuer_did_document.is_none() && !crate::did::is_long_peer_did_4(issuer_did.as_str()) {
        vc.issuer_did_document = Some(signing_key.long_did().0.clone());
    }
    let created = vc
        .proof
        .first()
        .map(|p| p.created.clone())
        .filter(|c| !c.is_empty())
        .unwrap_or_else(|| vc.valid_from.clone());

    let preset_eddsa = vc
        .proof
        .iter()
        .find(|p| p.cryptosuite.is_empty() || p.cryptosuite == EDDSA_JCS_2022)
        .cloned();
    let preset_mldsa = vc
        .proof
        .iter()
        .find(|p| p.cryptosuite == MLDSA65_JCS_2024)
        .cloned();

    let doc = document_without_proof(vc)?;
    let eddsa_proof = build_eddsa_proof(
        &doc,
        signing_key.ed25519(),
        issuer_did,
        &created,
        preset_eddsa.as_ref(),
    )?;
    let mldsa_proof = build_mldsa65_proof(
        vc,
        &doc,
        signing_key.mldsa65(),
        issuer_did,
        &created,
        preset_mldsa.as_ref(),
        mldsa_rnd,
    )?;
    vc.proof = vec![eddsa_proof, mldsa_proof];
    Ok(unsigned.credential)
}

/// Sign the unsigned credential with a single `eddsa-jcs-2022` proof (for
/// external single-suite issuers and negative-case tests).
pub fn sign_credential_eddsa_only(
    mut unsigned: UnsignedCredential,
    signing_key: &SigningKey,
    issuer_did: &Did,
) -> Result<VerifiableCredential, VcError> {
    let vc = &mut unsigned.credential;
    if vc.issuer.id() != issuer_did {
        vc.issuer = issuer_did.clone().into();
    }
    let created = vc
        .proof
        .first()
        .map(|p| p.created.clone())
        .filter(|c| !c.is_empty())
        .unwrap_or_else(|| vc.valid_from.clone());
    let preset = vc.proof.first().cloned();
    let doc = document_without_proof(vc)?;
    let proof = build_eddsa_proof(&doc, signing_key, issuer_did, &created, preset.as_ref())?;
    vc.proof = vec![proof];
    Ok(unsigned.credential)
}

/// Sign the unsigned credential with a single `mldsa65-jcs-2024` proof (for
/// external ML-DSA-65-only issuers and tests).
pub fn sign_credential_mldsa65_only(
    mut unsigned: UnsignedCredential,
    signing_key: &MlDsa65SigningKey,
    issuer_did: &Did,
) -> Result<VerifiableCredential, VcError> {
    let vc = &mut unsigned.credential;
    if vc.issuer.id() != issuer_did {
        vc.issuer = issuer_did.clone().into();
    }
    let created = vc
        .proof
        .first()
        .map(|p| p.created.clone())
        .filter(|c| !c.is_empty())
        .unwrap_or_else(|| vc.valid_from.clone());
    let preset = vc.proof.first().cloned();
    let doc = document_without_proof(vc)?;
    let proof = build_mldsa65_proof(
        vc,
        &doc,
        signing_key,
        issuer_did,
        &created,
        preset.as_ref(),
        &[0u8; 32],
    )?;
    vc.proof = vec![proof];
    Ok(unsigned.credential)
}

/// Multibase, base58btc alphabet: the `z` prefix `eddsa-jcs-2022` uses for
/// `proofValue` and `did:key` Ed25519 identifiers.
pub fn multibase_base58btc(bytes: &[u8]) -> String {
    format!("z{}", bs58::encode(bytes).into_string())
}

/// Decode a multibase base58btc string. `None` for any other multibase
/// prefix or for bytes that are not base58.
pub fn multibase_base58btc_decode(s: &str) -> Option<Vec<u8>> {
    let body = s.strip_prefix('z')?;
    bs58::decode(body).into_vec().ok()
}

/// Multibase, unpadded URL-safe base64 alphabet: the `u` prefix W3C
/// Quantum-Resistant Cryptosuites uses for `mldsa65-jcs-2024` `proofValue`
/// and `publicKeyMultibase`.
pub fn multibase_base64url(bytes: &[u8]) -> String {
    format!("u{}", b64url(bytes))
}

/// Decode a multibase unpadded URL-safe base64 string (`u...`).
pub fn multibase_base64url_decode(s: &str) -> Option<Vec<u8>> {
    let body = s.strip_prefix('u')?;
    b64url_decode(body)
}

/// Unpadded URL-safe base64 per RFC 7515.
///
/// Kept for the non-credential signatures that use a detached JWS shape
/// (`talent`, `course`): a second copy of signature encoding is exactly the
/// kind of thing that drifts apart.
pub fn b64url(bytes: &[u8]) -> String {
    use base64::Engine;
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

/// Decode an unpadded URL-safe base64 string. Returns `None` on any
/// decode failure — verifiers treat this as a signature mismatch.
pub fn b64url_decode(s: &str) -> Option<Vec<u8>> {
    use base64::Engine;
    base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(s.as_bytes())
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vc::{Claim, Proof, SkillClaim, VerifiableCredential, DATA_INTEGRITY_PROOF};
    use fips204::traits::Verifier as _;
    use sha2::Sha384;

    fn test_signing_key(role: &str) -> HybridSigningKey {
        let mut bytes = [0u8; 32];
        let b = role.as_bytes();
        for (i, byte) in bytes.iter_mut().enumerate() {
            *byte = b[i % b.len().max(1)];
        }
        HybridSigningKey::from_ed25519_derived(SigningKey::from_bytes(&bytes))
    }

    fn unsigned_skeleton(issuer: Did, subject: Did) -> UnsignedCredential {
        let claim = Claim::Skill(SkillClaim {
            skill_id: "skill_x".into(),
            level: 3,
            score: 0.65,
            evidence_refs: vec![],
            rubric_version: None,
            assessment_method: None,
            provenance: None,
        });
        UnsignedCredential {
            credential: VerifiableCredential {
                context: vec!["https://www.w3.org/ns/credentials/v2".into()],
                id: Some("urn:uuid:sign-unit-test".into()),
                type_: vec!["VerifiableCredential".into(), "FormalCredential".into()],
                issuer: issuer.into(),
                issuer_did_document: None,
                valid_from: "2026-04-13T00:00:00Z".into(),
                valid_until: None,
                credential_subject: claim.into_subject(subject),
                credential_status: None,
                terms_of_use: None,
                witness: None,
                integrity: None,
                evidence: Vec::new(),
                related_resource: Vec::new(),
                proof: Proof::unsigned_set("2026-04-13T00:00:00Z"),
            },
        }
    }

    #[test]
    fn sign_credential_emits_a_dual_data_integrity_proof_set() {
        let key = test_signing_key("issuer");
        let issuer = key.short_did().clone();
        let subject = test_signing_key("subject").short_did().clone();
        let signed =
            sign_credential(unsigned_skeleton(issuer.clone(), subject), &key, &issuer).unwrap();
        assert_eq!(signed.proof.len(), 2);
        assert_eq!(
            signed.issuer_did_document.as_deref(),
            Some(key.long_did().as_str())
        );

        let ed = &signed.proof[0];
        assert_eq!(ed.type_, DATA_INTEGRITY_PROOF);
        assert_eq!(ed.cryptosuite, EDDSA_JCS_2022);
        assert_eq!(ed.proof_purpose, "assertionMethod");
        assert!(ed.proof_value.starts_with('z'));
        assert_eq!(
            multibase_base58btc_decode(&ed.proof_value).unwrap().len(),
            64
        );
        assert_eq!(
            ed.verification_method.0,
            format!("{}#key-ed25519", issuer.as_str())
        );

        let pq = &signed.proof[1];
        assert_eq!(pq.type_, DATA_INTEGRITY_PROOF);
        assert_eq!(pq.cryptosuite, MLDSA65_JCS_2024);
        assert_eq!(pq.proof_purpose, "assertionMethod");
        assert_eq!(pq.context.as_ref(), Some(&signed.context));
        assert!(pq.proof_value.starts_with('u'));
        assert_eq!(
            multibase_base64url_decode(&pq.proof_value).unwrap().len(),
            MLDSA65_SIGNATURE_LEN
        );
        assert_eq!(
            pq.verification_method.0,
            format!("{}#key-mldsa65", issuer.as_str())
        );
    }

    #[test]
    fn both_proof_values_verify_against_the_published_algorithms_by_hand() {
        let key = test_signing_key("issuer");
        let issuer = key.short_did().clone();
        let subject = test_signing_key("subject").short_did().clone();
        let signed =
            sign_credential(unsigned_skeleton(issuer.clone(), subject), &key, &issuer).unwrap();

        let mut doc = serde_json::to_value(&signed).unwrap();
        let proofs = doc.as_object_mut().unwrap().remove("proof").unwrap();
        let arr = proofs.as_array().unwrap();
        assert_eq!(arr.len(), 2);

        // 1. eddsa-jcs-2022: SHA-256(JCS(proofConfig)) || SHA-256(JCS(doc))
        let mut ed_cfg = arr[0].clone();
        ed_cfg.as_object_mut().unwrap().remove("proofValue");
        ed_cfg["@context"] = doc["@context"].clone();
        let mut ed_hash = Vec::new();
        ed_hash.extend_from_slice(&Sha256::digest(canonicalize(&ed_cfg).unwrap()));
        ed_hash.extend_from_slice(&Sha256::digest(canonicalize(&doc).unwrap()));
        let ed_sig = ed25519_dalek::Signature::from_slice(
            &multibase_base58btc_decode(arr[0]["proofValue"].as_str().unwrap()).unwrap(),
        )
        .unwrap();
        key.ed25519()
            .verifying_key()
            .verify_strict(&ed_hash, &ed_sig)
            .expect("eddsa-jcs-2022 verifies by hand");

        // 2. mldsa65-jcs-2024: SHA-384(JCS(proofConfig)) || SHA-384(JCS(doc))
        let mut pq_cfg = arr[1].clone();
        pq_cfg.as_object_mut().unwrap().remove("proofValue");
        assert_eq!(pq_cfg["@context"], doc["@context"]);
        let mut pq_hash = Vec::new();
        pq_hash.extend_from_slice(&Sha384::digest(canonicalize(&pq_cfg).unwrap()));
        pq_hash.extend_from_slice(&Sha384::digest(canonicalize(&doc).unwrap()));
        let pq_sig: [u8; MLDSA65_SIGNATURE_LEN] =
            multibase_base64url_decode(arr[1]["proofValue"].as_str().unwrap())
                .unwrap()
                .try_into()
                .unwrap();
        let pk = fips204::ml_dsa_65::PublicKey::try_from_bytes(*key.mldsa65().public_key_bytes())
            .unwrap();
        assert!(
            pk.verify(&pq_hash, &pq_sig, &[]),
            "mldsa65-jcs-2024 verifies by hand"
        );
    }

    #[test]
    fn sign_credential_is_deterministic_for_same_inputs() {
        let key = test_signing_key("issuer");
        let issuer = key.short_did().clone();
        let subject = test_signing_key("subject").short_did().clone();
        let a = sign_credential(
            unsigned_skeleton(issuer.clone(), subject.clone()),
            &key,
            &issuer,
        )
        .unwrap();
        let b = sign_credential(unsigned_skeleton(issuer.clone(), subject), &key, &issuer).unwrap();
        assert_eq!(a.proof[0].proof_value, b.proof[0].proof_value);
        assert_eq!(a.proof[1].proof_value, b.proof[1].proof_value);
    }

    #[test]
    fn a_preset_verification_method_under_the_issuer_is_kept() {
        let key = test_signing_key("issuer");
        let issuer = key.short_did().clone();
        let subject = test_signing_key("subject").short_did().clone();
        let mut unsigned = unsigned_skeleton(issuer.clone(), subject);
        unsigned.credential.proof[0].verification_method =
            VerificationMethodRef(format!("{}#key-2", issuer.as_str()));
        let signed = sign_credential(unsigned, &key, &issuer).unwrap();
        assert!(signed.proof[0].verification_method.0.ends_with("#key-2"));
    }

    #[test]
    fn signed_credential_serializes_proof_as_a_w3c_proof_set_array() {
        let key = test_signing_key("issuer");
        let issuer = key.short_did().clone();
        let subject = test_signing_key("subject").short_did().clone();
        let signed =
            sign_credential(unsigned_skeleton(issuer.clone(), subject), &key, &issuer).unwrap();
        let v = serde_json::to_value(&signed).unwrap();
        assert!(v.get("validFrom").is_some(), "missing validFrom in {v}");
        assert!(v.get("credentialSubject").is_some());
        let proofs = v["proof"].as_array().expect("proof must be a JSON array");
        assert_eq!(proofs.len(), 2);
        assert_eq!(proofs[0]["type"], "DataIntegrityProof");
        assert_eq!(proofs[0]["cryptosuite"], EDDSA_JCS_2022);
        assert_eq!(proofs[1]["type"], "DataIntegrityProof");
        assert_eq!(proofs[1]["cryptosuite"], MLDSA65_JCS_2024);
        assert!(v.get("issuance_date").is_none());
    }
}
