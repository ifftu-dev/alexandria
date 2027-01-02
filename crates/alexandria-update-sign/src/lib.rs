//! Detached `SLH-DSA-SHA2-192s` (FIPS 205) signing and verification for
//! Alexandria desktop application update artifacts.
//!
//! Desktop updates carry three signatures, by two independent keys:
//! 1. Tauri's built-in minisign (Ed25519) signature embedded in `latest.json`.
//! 2. A detached `HashSLH-DSA-SHA2-192s` (FIPS 205 Algorithms 23 & 25 with
//!    SHA-512 pre-hash) signature published alongside each artifact at
//!    `<artifact_url>.slhdsa.sig`.
//! 3. A detached *release* signature by the same SLH-DSA key, published at
//!    `<artifact_url>.release.slhdsa.sig`, over an [`UpdateRelease`] statement:
//!    the version, the updater platform and the SHA-512 of the artifact. The
//!    file holds only the signature; whoever checks it builds the statement from
//!    the version and platform they expect.
//!
//! All must verify over the exact downloaded artifact bytes before installation
//! proceeds. Verification fails closed if the pinned public key is unconfigured,
//! if a detached signature is missing or malformed, or if the cryptographic
//! check fails. Each detached signature has its own header line and FIPS 205
//! context string, so neither is ever accepted for the other.

use std::fmt;
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

use base64::Engine as _;
use fips205::pre_hash::SHA2_512;
use fips205::slh_dsa_sha2_192s::{self, PrivateKey, PublicKey, PK_LEN, SIG_LEN, SK_LEN};
use fips205::traits::{SerDes, Signer, Verifier};
use sha2::{Digest, Sha512};
use zeroize::Zeroizing;

/// Pinned trusted `SLH-DSA-SHA2-192s` public key for official Alexandria
/// desktop updates.
///
/// Format: `slhdsa-sha2-192s-pk1:<96 lowercase hex chars>`.
///
/// Operator provisioning (two steps):
/// 1. Run `cargo run --release -p alexandria-update-sign -- keygen`.
/// 2. Paste the printed `slhdsa-sha2-192s-pk1:...` value into this constant,
///    and store the printed `slhdsa-sha2-192s-sk1:...` value in the repository
///    CI secret `ALEXANDRIA_UPDATE_SLHDSA_SECRET_KEY`.
///
/// While empty, [`pinned_public_key`] fails closed so no build can silently
/// skip post-quantum update verification.
pub const PINNED_UPDATE_PUBLIC_KEY: &str =
    "slhdsa-sha2-192s-pk1:2a144f44b95408de8a977a99c72292d062922ba5dce9b2f6e396546564c30beaa1b48c17c7663b578839121c41eb234a";

/// Filename / URL suffix for detached SLH-DSA update signatures.
pub const DETACHED_SIG_SUFFIX: &str = ".slhdsa.sig";

/// Header line identifying the detached signature format and algorithm.
pub const SIG_FORMAT_HEADER: &str = "alexandria-slhdsa-sha2-192s-v1";

/// FIPS 205 domain-separation context string for app update artifacts.
pub const SIG_CONTEXT: &[u8] = b"alexandria-app-update-v1";

/// Filename / URL suffix for detached release signatures.
pub const RELEASE_SIG_SUFFIX: &str = ".release.slhdsa.sig";

/// Header line identifying the detached release signature format.
pub const RELEASE_SIG_FORMAT_HEADER: &str = "alexandria-slhdsa-sha2-192s-release-v1";

/// FIPS 205 domain-separation context string for release statements.
pub const RELEASE_SIG_CONTEXT: &[u8] = b"alexandria-app-update-release-v1";

/// Longest version or platform a release statement takes, in bytes.
const MAX_RELEASE_FIELD_BYTES: usize = 128;

/// Encoded prefix for serialized `SLH-DSA-SHA2-192s` public keys.
pub const PUBLIC_KEY_PREFIX: &str = "slhdsa-sha2-192s-pk1:";

/// Encoded prefix for serialized `SLH-DSA-SHA2-192s` secret keys.
pub const SECRET_KEY_PREFIX: &str = "slhdsa-sha2-192s-sk1:";

/// Environment variable read by the signing CLI when `--key-file` is omitted.
pub const ENV_SECRET_KEY: &str = "ALEXANDRIA_UPDATE_SLHDSA_SECRET_KEY";

/// Hard upper bound on the size of either detached signature file in bytes.
///
/// A valid signature file is `SIG_FORMAT_HEADER` (29 bytes) + newline +
/// base64(16,224 bytes = 21,632 chars) + newline (~21.7 KiB). Capping at
/// 32 KiB rejects oversized responses before allocating or decoding.
pub const MAX_SIG_FILE_BYTES: usize = 32 * 1024;

/// Raw `SLH-DSA-SHA2-192s` public key length in bytes (48).
pub const PUBLIC_KEY_BYTES: usize = PK_LEN;

/// Raw `SLH-DSA-SHA2-192s` secret key length in bytes (96).
pub const SECRET_KEY_BYTES: usize = SK_LEN;

/// Raw `SLH-DSA-SHA2-192s` signature length in bytes (16,224).
pub const SIGNATURE_BYTES: usize = SIG_LEN;

const STREAM_CHUNK_BYTES: usize = 64 * 1024;

/// Errors returned by update signing and verification operations.
#[derive(Debug, thiserror::Error)]
pub enum UpdateSignError {
    /// `PINNED_UPDATE_PUBLIC_KEY` has not been populated yet.
    #[error("SLH-DSA update public key is not configured in this build (fail closed)")]
    PublicKeyNotConfigured,

    /// Encoded public key failed prefix, hex, or length validation.
    #[error("invalid SLH-DSA public key: {0}")]
    InvalidPublicKey(String),

    /// Encoded secret key failed prefix, hex, length, or root-integrity validation.
    #[error("invalid SLH-DSA secret key: {0}")]
    InvalidSecretKey(String),

    /// Detached `.slhdsa.sig` envelope failed size, header, base64, or length checks.
    #[error("invalid detached SLH-DSA signature format: {0}")]
    InvalidSignatureFormat(String),

    /// A version or platform that a release statement cannot hold.
    #[error("invalid update release: {0}")]
    InvalidRelease(String),

    /// Detached release signature failed size, header, base64, or length checks.
    #[error("invalid SLH-DSA release signature format: {0}")]
    InvalidReleaseSignatureFormat(String),

    /// The release signature is not over this version, platform and artifact.
    #[error(
        "SLH-DSA release signature is not for version {version} on {platform} with these bytes"
    )]
    ReleaseMismatch { version: String, platform: String },

    /// Cryptographic `HashSLH-DSA-SHA2-192s` verification returned false.
    #[error("SLH-DSA-SHA2-192s signature verification failed")]
    SignatureVerificationFailed,

    /// Underlying `fips205` key generation or signing error (e.g. OS RNG failure).
    #[error("SLH-DSA operation failed: {0}")]
    Crypto(String),

    /// Filesystem I/O failure while reading an artifact or key file.
    #[error("I/O error: {0}")]
    Io(#[from] io::Error),
}

/// What a release signature says about an artifact, besides its bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateRelease {
    version: String,
    platform: String,
}

impl UpdateRelease {
    /// `version` without a leading `v`, and `platform` as the updater names it
    /// in `latest.json` (e.g. `darwin-aarch64`).
    ///
    /// Only the characters of semantic versions and updater platforms are
    /// taken, so neither field can hold the statement's separators.
    pub fn new(version: &str, platform: &str) -> Result<Self, UpdateSignError> {
        let field = |name: &str, value: &str, extra: &str| {
            let valid = (1..=MAX_RELEASE_FIELD_BYTES).contains(&value.len())
                && value
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || extra.contains(c));
            if valid {
                Ok(value.to_string())
            } else {
                Err(UpdateSignError::InvalidRelease(format!(
                    "{value:?} is not a {name}"
                )))
            }
        };
        let version = field("version", version, ".-+")?;
        if !version.starts_with(|c: char| c.is_ascii_digit()) {
            return Err(UpdateSignError::InvalidRelease(format!(
                "{version:?} does not start with a number"
            )));
        }
        Ok(Self {
            version,
            platform: field("platform", platform, "-_")?,
        })
    }

    /// The canonical signed bytes: three labelled lines in a fixed order.
    fn statement(&self, artifact_sha512: &[u8; 64]) -> String {
        format!(
            "version:{}\nplatform:{}\nsha512:{}\n",
            self.version,
            self.platform,
            hex::encode(artifact_sha512)
        )
    }
}

/// Validated `SLH-DSA-SHA2-192s` public key for verifying app updates.
#[derive(Clone)]
pub struct UpdatePublicKey {
    inner: PublicKey,
    bytes: [u8; PK_LEN],
}

impl PartialEq for UpdatePublicKey {
    fn eq(&self, other: &Self) -> bool {
        self.bytes == other.bytes
    }
}

impl Eq for UpdatePublicKey {}

impl fmt::Debug for UpdatePublicKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "UpdatePublicKey({}{}..)",
            PUBLIC_KEY_PREFIX,
            hex::encode(&self.bytes[..8])
        )
    }
}

impl UpdatePublicKey {
    /// Parse a prefixed hex public key (`slhdsa-sha2-192s-pk1:<96 hex chars>`).
    pub fn parse(encoded: &str) -> Result<Self, UpdateSignError> {
        let trimmed = encoded.trim();
        let hex_part = trimmed.strip_prefix(PUBLIC_KEY_PREFIX).ok_or_else(|| {
            UpdateSignError::InvalidPublicKey(format!("expected prefix `{PUBLIC_KEY_PREFIX}`"))
        })?;

        let raw = hex::decode(hex_part)
            .map_err(|e| UpdateSignError::InvalidPublicKey(format!("invalid hex encoding: {e}")))?;
        let bytes: [u8; PK_LEN] = raw.try_into().map_err(|v: Vec<u8>| {
            UpdateSignError::InvalidPublicKey(format!("expected {PK_LEN} bytes, got {}", v.len()))
        })?;

        Self::from_bytes(bytes)
    }

    /// Construct from raw 48-byte FIPS 205 public key material.
    pub fn from_bytes(bytes: [u8; PK_LEN]) -> Result<Self, UpdateSignError> {
        let inner = PublicKey::try_from_bytes(bytes)
            .map_err(|e| UpdateSignError::InvalidPublicKey(e.to_string()))?;
        Ok(Self { inner, bytes })
    }

    /// Serialize to the canonical `slhdsa-sha2-192s-pk1:<hex>` representation.
    pub fn encode(&self) -> String {
        format!("{PUBLIC_KEY_PREFIX}{}", hex::encode(self.bytes))
    }

    /// Return the raw 48-byte public key.
    pub fn to_bytes(&self) -> [u8; PK_LEN] {
        self.bytes
    }
}

/// Validated `SLH-DSA-SHA2-192s` secret key for signing app updates.
///
/// The underlying `fips205` key implements `ZeroizeOnDrop`.
pub struct UpdateSecretKey {
    inner: PrivateKey,
}

impl fmt::Debug for UpdateSecretKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("UpdateSecretKey([REDACTED])")
    }
}

impl UpdateSecretKey {
    /// Generate a fresh `SLH-DSA-SHA2-192s` keypair using the OS CSPRNG.
    pub fn generate() -> Result<(UpdatePublicKey, Self), UpdateSignError> {
        let (pk, sk) =
            slh_dsa_sha2_192s::try_keygen().map_err(|e| UpdateSignError::Crypto(e.to_string()))?;
        let pk_bytes = pk.into_bytes();
        let pubkey = UpdatePublicKey::from_bytes(pk_bytes)?;
        Ok((pubkey, Self { inner: sk }))
    }

    /// Parse a prefixed hex secret key (`slhdsa-sha2-192s-sk1:<192 hex chars>`).
    ///
    /// Also validates internal consistency (`PK.root` matches recomputed tree root).
    pub fn parse(encoded: &str) -> Result<Self, UpdateSignError> {
        let trimmed = encoded.trim();
        let hex_part = trimmed.strip_prefix(SECRET_KEY_PREFIX).ok_or_else(|| {
            UpdateSignError::InvalidSecretKey(format!("expected prefix `{SECRET_KEY_PREFIX}`"))
        })?;

        let raw = Zeroizing::new(hex::decode(hex_part).map_err(|e| {
            UpdateSignError::InvalidSecretKey(format!("invalid hex encoding: {e}"))
        })?);
        if raw.len() != SK_LEN {
            return Err(UpdateSignError::InvalidSecretKey(format!(
                "expected {SK_LEN} bytes, got {}",
                raw.len()
            )));
        }

        let mut bytes = Zeroizing::new([0u8; SK_LEN]);
        bytes.copy_from_slice(&raw);
        let inner = PrivateKey::try_from_bytes(*bytes)
            .map_err(|e| UpdateSignError::InvalidSecretKey(e.to_string()))?;
        Ok(Self { inner })
    }

    /// Serialize to the canonical `slhdsa-sha2-192s-sk1:<hex>` string, wrapped
    /// in [`Zeroizing`] so it is wiped on drop.
    pub fn encode(&self) -> Zeroizing<String> {
        let bytes = Zeroizing::new(self.inner.clone().into_bytes());
        Zeroizing::new(format!("{SECRET_KEY_PREFIX}{}", hex::encode(*bytes)))
    }

    /// Derive the corresponding [`UpdatePublicKey`].
    pub fn public_key(&self) -> UpdatePublicKey {
        let bytes = self.inner.get_public_key().into_bytes();
        UpdatePublicKey::from_bytes(bytes)
            .expect("derived SLH-DSA-SHA2-192s public key is always valid")
    }

    /// Sign in-memory artifact bytes using hedged `HashSLH-DSA-SHA2-192s`
    /// (FIPS 205 Algorithm 23, SHA-512 pre-hash) and return the formatted
    /// detached `.slhdsa.sig` text.
    pub fn sign_bytes(&self, artifact_bytes: &[u8]) -> Result<String, UpdateSignError> {
        let digest = Sha512::digest(artifact_bytes);
        self.sign_sha512_digest(&digest)
    }

    /// Stream an artifact from `reader` in fixed-size chunks, hash with SHA-512,
    /// and return the formatted detached `.slhdsa.sig` text.
    pub fn sign_reader<R: Read>(&self, reader: &mut R) -> Result<String, UpdateSignError> {
        let digest = hash_reader_sha512(reader)?;
        self.sign_sha512_digest(&digest)
    }

    /// Stream an artifact file from disk and return its detached `.slhdsa.sig` text.
    pub fn sign_file(&self, path: &Path) -> Result<String, UpdateSignError> {
        let mut file = File::open(path)?;
        self.sign_reader(&mut file)
    }

    fn sign_sha512_digest(&self, digest: &[u8]) -> Result<String, UpdateSignError> {
        let sig = self.hash_sign(digest, SIG_CONTEXT)?;
        Ok(format_detached_signature(&sig))
    }

    /// Stream an artifact from `reader` and return the formatted detached
    /// `.release.slhdsa.sig` text saying it is `release`.
    pub fn sign_release<R: Read>(
        &self,
        reader: &mut R,
        release: &UpdateRelease,
    ) -> Result<String, UpdateSignError> {
        let statement = release.statement(&hash_reader_sha512(reader)?);
        let sig = self.hash_sign(&Sha512::digest(statement), RELEASE_SIG_CONTEXT)?;
        Ok(format_envelope(RELEASE_SIG_FORMAT_HEADER, &sig))
    }

    fn hash_sign(&self, digest: &[u8], context: &[u8]) -> Result<[u8; SIG_LEN], UpdateSignError> {
        self.inner
            .try_hash_sign(digest, context, &SHA2_512, true)
            .map_err(|e| UpdateSignError::Crypto(e.to_string()))
    }
}

/// Return the pinned production `SLH-DSA-SHA2-192s` public key.
///
/// Fails closed with [`UpdateSignError::PublicKeyNotConfigured`] until
/// [`PINNED_UPDATE_PUBLIC_KEY`] is populated with a valid key.
pub fn pinned_public_key() -> Result<UpdatePublicKey, UpdateSignError> {
    parse_pinned_public_key(PINNED_UPDATE_PUBLIC_KEY)
}

/// Parse a pinned public-key constant, distinguishing unconfigured (empty)
/// from malformed values.
pub fn parse_pinned_public_key(raw: &str) -> Result<UpdatePublicKey, UpdateSignError> {
    if raw.trim().is_empty() {
        return Err(UpdateSignError::PublicKeyNotConfigured);
    }
    UpdatePublicKey::parse(raw)
}

/// Format raw 16,224-byte `SLH-DSA-SHA2-192s` signature bytes as a detached
/// `.slhdsa.sig` envelope.
pub fn format_detached_signature(sig: &[u8; SIG_LEN]) -> String {
    format_envelope(SIG_FORMAT_HEADER, sig)
}

fn format_envelope(header: &str, sig: &[u8; SIG_LEN]) -> String {
    let b64 = base64::engine::general_purpose::STANDARD.encode(sig);
    format!("{header}\n{b64}\n")
}

/// Parse a detached `.release.slhdsa.sig`: exactly what [`format_envelope`]
/// writes, with no other whitespace.
fn parse_release_signature(sig_text: &str) -> Result<Box<[u8; SIG_LEN]>, UpdateSignError> {
    let invalid = |reason: &str| UpdateSignError::InvalidReleaseSignatureFormat(reason.to_string());
    if sig_text.len() > MAX_SIG_FILE_BYTES {
        return Err(invalid("it exceeds the maximum size"));
    }
    let payload = sig_text
        .strip_prefix(RELEASE_SIG_FORMAT_HEADER)
        .and_then(|rest| rest.strip_prefix('\n'))
        .ok_or_else(|| invalid("unexpected header"))?
        .strip_suffix('\n')
        .ok_or_else(|| invalid("the last line is not complete"))?;
    let decoded = base64::engine::general_purpose::STANDARD
        .decode(payload)
        .map_err(|e| invalid(&format!("invalid base64 payload: {e}")))?;
    decoded
        .into_boxed_slice()
        .try_into()
        .map_err(|_| invalid(&format!("expected {SIG_LEN} signature bytes")))
}

/// Strictly parse a detached `.slhdsa.sig` text envelope into a boxed 16,224-byte
/// raw signature array.
pub fn parse_detached_signature(sig_text: &str) -> Result<Box<[u8; SIG_LEN]>, UpdateSignError> {
    if sig_text.len() > MAX_SIG_FILE_BYTES {
        return Err(UpdateSignError::InvalidSignatureFormat(format!(
            "signature exceeds maximum size ({} > {MAX_SIG_FILE_BYTES} bytes)",
            sig_text.len()
        )));
    }

    let mut lines = sig_text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty());

    let header = lines.next().ok_or_else(|| {
        UpdateSignError::InvalidSignatureFormat("detached signature is empty".to_string())
    })?;
    if header != SIG_FORMAT_HEADER {
        return Err(UpdateSignError::InvalidSignatureFormat(format!(
            "unexpected header `{header}` (expected `{SIG_FORMAT_HEADER}`)"
        )));
    }

    let payload_b64 = lines.next().ok_or_else(|| {
        UpdateSignError::InvalidSignatureFormat("missing base64 signature line".to_string())
    })?;

    if lines.next().is_some() {
        return Err(UpdateSignError::InvalidSignatureFormat(
            "unexpected trailing content in detached signature".to_string(),
        ));
    }

    let decoded = base64::engine::general_purpose::STANDARD
        .decode(payload_b64)
        .map_err(|e| {
            UpdateSignError::InvalidSignatureFormat(format!("invalid base64 payload: {e}"))
        })?;

    if decoded.len() != SIG_LEN {
        return Err(UpdateSignError::InvalidSignatureFormat(format!(
            "expected {SIG_LEN} signature bytes, got {}",
            decoded.len()
        )));
    }

    let mut out = Box::new([0u8; SIG_LEN]);
    out.copy_from_slice(&decoded);
    Ok(out)
}

/// Verify an in-memory update artifact against a detached `.slhdsa.sig` text
/// and trusted [`UpdatePublicKey`].
pub fn verify_bytes(
    artifact_bytes: &[u8],
    sig_text: &str,
    pubkey: &UpdatePublicKey,
) -> Result<(), UpdateSignError> {
    let sig = parse_detached_signature(sig_text)?;
    let digest = Sha512::digest(artifact_bytes);
    if pubkey
        .inner
        .hash_verify(&digest, &sig, SIG_CONTEXT, &SHA2_512)
    {
        Ok(())
    } else {
        Err(UpdateSignError::SignatureVerificationFailed)
    }
}

/// Stream an artifact from `reader` and verify it against a detached
/// `.slhdsa.sig` text and trusted [`UpdatePublicKey`].
pub fn verify_reader<R: Read>(
    reader: &mut R,
    sig_text: &str,
    pubkey: &UpdatePublicKey,
) -> Result<(), UpdateSignError> {
    let sig = parse_detached_signature(sig_text)?;
    let digest = hash_reader_sha512(reader)?;
    if pubkey
        .inner
        .hash_verify(&digest, &sig, SIG_CONTEXT, &SHA2_512)
    {
        Ok(())
    } else {
        Err(UpdateSignError::SignatureVerificationFailed)
    }
}

/// Verify an artifact file on disk against a detached `.slhdsa.sig` text and
/// trusted [`UpdatePublicKey`].
pub fn verify_file(
    path: &Path,
    sig_text: &str,
    pubkey: &UpdatePublicKey,
) -> Result<(), UpdateSignError> {
    let mut file = File::open(path)?;
    verify_reader(&mut file, sig_text, pubkey)
}

/// Stream an artifact from `reader` and verify that a detached
/// `.release.slhdsa.sig` text by [`UpdatePublicKey`] says it is `release`.
pub fn verify_release<R: Read>(
    reader: &mut R,
    release: &UpdateRelease,
    sig_text: &str,
    pubkey: &UpdatePublicKey,
) -> Result<(), UpdateSignError> {
    let sig = parse_release_signature(sig_text)?;
    let digest = Sha512::digest(release.statement(&hash_reader_sha512(reader)?));
    if pubkey
        .inner
        .hash_verify(&digest, &sig, RELEASE_SIG_CONTEXT, &SHA2_512)
    {
        Ok(())
    } else {
        Err(UpdateSignError::ReleaseMismatch {
            version: release.version.clone(),
            platform: release.platform.clone(),
        })
    }
}

fn hash_reader_sha512<R: Read>(reader: &mut R) -> Result<[u8; 64], io::Error> {
    let mut hasher = Sha512::new();
    let mut buf = [0u8; STREAM_CHUNK_BYTES];
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher.finalize().into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn sign_and_verify_bytes_roundtrip() {
        let (pk, sk) = UpdateSecretKey::generate().expect("keygen");
        let artifact = b"alexandria-update-payload-v1";
        let sig = sk.sign_bytes(artifact).expect("sign");

        assert!(sig.starts_with(SIG_FORMAT_HEADER));
        assert!(sig.len() <= MAX_SIG_FILE_BYTES);
        verify_bytes(artifact, &sig, &pk).expect("valid signature must verify");
    }

    #[test]
    fn key_serialization_roundtrip_and_redaction() {
        let (pk, sk) = UpdateSecretKey::generate().expect("keygen");
        let pk_str = pk.encode();
        let sk_str = sk.encode();

        assert!(pk_str.starts_with(PUBLIC_KEY_PREFIX));
        assert!(sk_str.starts_with(SECRET_KEY_PREFIX));
        assert_eq!(format!("{sk:?}"), "UpdateSecretKey([REDACTED])");

        let pk2 = UpdatePublicKey::parse(&pk_str).expect("parse pk");
        let sk2 = UpdateSecretKey::parse(&sk_str).expect("parse sk");
        assert_eq!(pk, pk2);
        assert_eq!(sk2.public_key(), pk);

        // Swapping prefixes must fail closed.
        assert!(matches!(
            UpdatePublicKey::parse(&sk_str),
            Err(UpdateSignError::InvalidPublicKey(_))
        ));
        assert!(matches!(
            UpdateSecretKey::parse(&pk_str),
            Err(UpdateSignError::InvalidSecretKey(_))
        ));
    }

    #[test]
    fn tampered_artifact_fails_verification() {
        let (pk, sk) = UpdateSecretKey::generate().expect("keygen");
        let mut artifact = b"legitimate-installer-binary-bytes".to_vec();
        let sig = sk.sign_bytes(&artifact).expect("sign");

        artifact[5] ^= 0x01;
        let err = verify_bytes(&artifact, &sig, &pk).expect_err("tampered artifact must fail");
        assert!(matches!(err, UpdateSignError::SignatureVerificationFailed));
    }

    #[test]
    fn tampered_signature_fails_verification() {
        let (pk, sk) = UpdateSecretKey::generate().expect("keygen");
        let artifact = b"legitimate-installer-binary-bytes";
        let sig_text = sk.sign_bytes(artifact).expect("sign");
        let mut raw = parse_detached_signature(&sig_text).expect("parse sig");
        raw[100] ^= 0x80;
        let bad_sig = format_detached_signature(&raw);

        let err = verify_bytes(artifact, &bad_sig, &pk).expect_err("tampered sig must fail");
        assert!(matches!(err, UpdateSignError::SignatureVerificationFailed));
    }

    #[test]
    fn wrong_public_key_fails_verification() {
        let (_pk1, sk1) = UpdateSecretKey::generate().expect("keygen 1");
        let (pk2, _sk2) = UpdateSecretKey::generate().expect("keygen 2");
        let artifact = b"legitimate-installer-binary-bytes";
        let sig = sk1.sign_bytes(artifact).expect("sign");

        let err = verify_bytes(artifact, &sig, &pk2).expect_err("wrong pubkey must fail");
        assert!(matches!(err, UpdateSignError::SignatureVerificationFailed));
    }

    #[test]
    fn malformed_signature_envelopes_fail_closed() {
        let (pk, sk) = UpdateSecretKey::generate().expect("keygen");
        let artifact = b"payload";
        let valid_sig = sk.sign_bytes(artifact).expect("sign");

        // Empty
        assert!(matches!(
            verify_bytes(artifact, "", &pk),
            Err(UpdateSignError::InvalidSignatureFormat(_))
        ));
        // Wrong header (e.g. HTML 404 or minisign)
        assert!(matches!(
            verify_bytes(artifact, "<html>404 Not Found</html>", &pk),
            Err(UpdateSignError::InvalidSignatureFormat(_))
        ));
        // Trailing garbage line
        let with_extra = format!("{valid_sig}extra-line\n");
        assert!(matches!(
            verify_bytes(artifact, &with_extra, &pk),
            Err(UpdateSignError::InvalidSignatureFormat(_))
        ));
        // Truncated base64 payload
        let short = format!("{SIG_FORMAT_HEADER}\nAAAA\n");
        assert!(matches!(
            verify_bytes(artifact, &short, &pk),
            Err(UpdateSignError::InvalidSignatureFormat(_))
        ));
        // Oversized payload
        let oversized = "A".repeat(MAX_SIG_FILE_BYTES + 1);
        assert!(matches!(
            verify_bytes(artifact, &oversized, &pk),
            Err(UpdateSignError::InvalidSignatureFormat(_))
        ));
    }

    #[test]
    fn streaming_file_sign_matches_in_memory_verify() {
        let (pk, sk) = UpdateSecretKey::generate().expect("keygen");
        let mut tmp = tempfile::NamedTempFile::new().expect("tempfile");
        let payload = vec![0x5Au8; 200_000]; // spans multiple 64 KiB chunks
        tmp.write_all(&payload).expect("write");
        tmp.flush().expect("flush");

        let sig = sk.sign_file(tmp.path()).expect("sign_file");
        verify_bytes(&payload, &sig, &pk).expect("in-memory verify must match streaming sign");
        verify_file(tmp.path(), &sig, &pk).expect("streaming verify must match");
    }

    #[test]
    fn release_signature_binds_version_platform_and_bytes() {
        let (pk, sk) = UpdateSecretKey::generate().expect("keygen");
        let (other_pk, _) = UpdateSecretKey::generate().expect("other keygen");
        let artifact = b"installer".as_slice();
        let release = |version, platform| UpdateRelease::new(version, platform).expect("release");
        let signed = release("1.2.3", "linux-x86_64");
        let sig = sk.sign_release(&mut &*artifact, &signed).expect("sign");

        assert!(sig.len() <= MAX_SIG_FILE_BYTES);
        verify_release(&mut &*artifact, &signed, &sig, &pk).expect("genuine release");

        for (bytes, release, key) in [
            (artifact, release("1.2.4", "linux-x86_64"), &pk),
            (artifact, release("1.2.3-alpha", "linux-x86_64"), &pk),
            (artifact, release("1.2.3", "linux-aarch64"), &pk),
            (b"other".as_slice(), signed.clone(), &pk),
            (artifact, signed.clone(), &other_pk),
        ] {
            assert!(matches!(
                verify_release(&mut &*bytes, &release, &sig, key),
                Err(UpdateSignError::ReleaseMismatch { .. })
            ));
        }
    }

    #[test]
    fn each_signature_kind_is_refused_as_the_other() {
        let (pk, sk) = UpdateSecretKey::generate().expect("keygen");
        let release = UpdateRelease::new("1.2.3", "linux-x86_64").expect("release");
        let artifact = b"installer".as_slice();
        let plain = sk.sign_bytes(artifact).expect("sign");
        let named = sk.sign_release(&mut &*artifact, &release).expect("sign");

        assert!(matches!(
            verify_release(&mut &*artifact, &release, &plain, &pk),
            Err(UpdateSignError::InvalidReleaseSignatureFormat(_))
        ));
        assert!(matches!(
            verify_bytes(artifact, &named, &pk),
            Err(UpdateSignError::InvalidSignatureFormat(_))
        ));

        // Under the other header, over the very bytes the other kind signs, the
        // context string still tells them apart.
        let statement = release.statement(&Sha512::digest(artifact).into());
        let relabel = |sig: &str, from, to| sig.replacen(from, to, 1);
        let plain = relabel(
            &sk.sign_bytes(statement.as_bytes()).expect("sign"),
            SIG_FORMAT_HEADER,
            RELEASE_SIG_FORMAT_HEADER,
        );
        assert!(matches!(
            verify_release(&mut &*artifact, &release, &plain, &pk),
            Err(UpdateSignError::ReleaseMismatch { .. })
        ));
        let named = relabel(&named, RELEASE_SIG_FORMAT_HEADER, SIG_FORMAT_HEADER);
        assert!(matches!(
            verify_bytes(statement.as_bytes(), &named, &pk),
            Err(UpdateSignError::SignatureVerificationFailed)
        ));
    }

    #[test]
    fn release_statement_has_one_reading() {
        let release = UpdateRelease::new("1.2.3-alpha.1+5", "linux-x86_64").expect("release");
        assert_eq!(
            release.statement(&[0xab; 64]),
            format!(
                "version:1.2.3-alpha.1+5\nplatform:linux-x86_64\nsha512:{}\n",
                "ab".repeat(64)
            )
        );
        let long = "1".repeat(MAX_RELEASE_FIELD_BYTES + 1);
        for (version, platform) in [
            ("", "linux-x86_64"),
            ("1.2.3", ""),
            ("v1.2.3", "linux-x86_64"),
            ("1.2.3 ", "linux-x86_64"),
            ("1.2.3\nplatform:windows-x86_64", "linux-x86_64"),
            ("1.2.3", "linux-x86_64\nsha512:00"),
            ("1.2.3", "linux:x86_64"),
            ("1.2.\u{0663}", "linux-x86_64"),
            (long.as_str(), "linux-x86_64"),
            ("1.2.3", long.as_str()),
        ] {
            assert!(
                matches!(
                    UpdateRelease::new(version, platform),
                    Err(UpdateSignError::InvalidRelease(_))
                ),
                "{version:?} {platform:?}"
            );
        }
    }

    #[test]
    fn malformed_release_signatures_fail_closed() {
        let good = format_envelope(RELEASE_SIG_FORMAT_HEADER, &[7; SIG_LEN]);
        parse_release_signature(&good).expect("canonical envelope");
        for bad in [
            String::new(),
            "<html>404 Not Found</html>".to_string(),
            good.trim_end().to_string(),
            format!("{good}\n"),
            format!("{good}extra\n"),
            format!(" {good}"),
            good.replace('\n', "\r\n"),
            format!("{RELEASE_SIG_FORMAT_HEADER}\nAAAA\n"),
        ] {
            assert!(
                matches!(
                    parse_release_signature(&bad),
                    Err(UpdateSignError::InvalidReleaseSignatureFormat(_))
                ),
                "{:?}",
                bad.chars().take(60).collect::<String>()
            );
        }

        // Well formed apart from its length, one byte over and at the limit.
        let framing = RELEASE_SIG_FORMAT_HEADER.len() + 2;
        for (size, reason) in [
            (MAX_SIG_FILE_BYTES + 1, "maximum size"),
            (MAX_SIG_FILE_BYTES, "signature bytes"),
        ] {
            let payload = "A".repeat(size - framing);
            let err = parse_release_signature(&format!("{RELEASE_SIG_FORMAT_HEADER}\n{payload}\n"))
                .expect_err("too long");
            assert!(err.to_string().contains(reason), "{size}: {err}");
        }
    }

    #[test]
    fn empty_pinned_public_key_fails_closed() {
        assert!(matches!(
            parse_pinned_public_key(""),
            Err(UpdateSignError::PublicKeyNotConfigured)
        ));
        assert!(matches!(
            parse_pinned_public_key("   \n\t "),
            Err(UpdateSignError::PublicKeyNotConfigured)
        ));
        let pinned = pinned_public_key().expect("configured pinned public key must parse");
        assert_eq!(pinned.encode(), PINNED_UPDATE_PUBLIC_KEY);
    }
}
