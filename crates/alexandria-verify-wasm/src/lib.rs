//! The reference credential verifier, exposed to JavaScript.
//!
//! Two calls, both taking and returning JSON text:
//!
//! - [`inspect`] reads the input and says what it is, how many credentials it
//!   holds and which DNS names the caller should look up TXT records for (one
//!   per organisation a credential's issuer names).
//! - [`verify`] verifies every credential in the input at a given time under
//!   the default policy, with whatever DNS answers and attestation trust
//!   inputs the caller has, and returns one outcome per credential: the
//!   decision, the pending reasons, the per-check result, the provenance case
//!   and the status date.
//!
//! Everything returned is a code, never a sentence: the caller words it. An
//! input that cannot be read is refused by throwing a JSON [`InputError`].
//!
//! The input is a share link (or just the text after its `#`), a share file
//! or bundle of any supported format version, a bare credential, or an array
//! of credentials. A bundle's own signed status lists are the only status
//! evidence; nothing is fetched. Like `alexandria-verify`, this crate
//! performs no I/O.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use wasm_bindgen::prelude::wasm_bindgen;

use alexandria_verify::attestation::AttestationTrust;
use alexandria_verify::bundle::{self, BundleError, OpenedBundle, BUNDLE_JSON_LIMITS};
use alexandria_verify::json::{parse_untrusted, UntrustedJsonError};
use alexandria_verify::org::{self, OrgError, OrganisationBacking};
use alexandria_verify::share_link::{self, LinkError};
use alexandria_verify::vc::anchor::{
    self, AnchorKind, AnchorReceipt, BitcoinHeaderMatch, OfflineAnchorVerification,
};
use alexandria_verify::vc::verify::verify_credential_with_attestation;
use alexandria_verify::vc::{
    decode_credential, AcceptanceDecision, VerifiableCredential, VerificationPendingReason,
    VerificationPolicy, VerificationResult,
};
use alexandria_verify::{NullStore, VerificationStore};

pub mod trust_inputs;

/// What the input turned out to be.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InputKind {
    /// A share link or its fragment, whatever it carries.
    ShareLink,
    /// A share file or bundle, carrying the status lists it holds.
    Bundle,
    /// One bare credential.
    Credential,
    /// An array of bare credentials.
    Credentials,
}

/// Why an input, a time or a caller-supplied argument was refused. Thrown by
/// both calls as JSON: `{"error": <code>, ...}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "error", rename_all = "snake_case")]
pub enum InputError {
    /// Neither JSON nor a share link.
    Unrecognised,
    /// A share link or fragment that does not decode. `reason` is one of
    /// `no_fragment`, `unsupported_version`, `too_long`, `encoding`,
    /// `compression`, `trailing_data`, `too_large`.
    ShareLink { reason: &'static str },
    /// Not JSON, or JSON over the bundle limits. `reason` is the limit
    /// outcome the shared vectors name: `too_large`, `too_deep`,
    /// `too_many_elements`, `too_many_entries`, `string_too_long`,
    /// `duplicate_key`, `unsafe_number` or `invalid`.
    Json { reason: &'static str },
    /// A bundle of a format version this build does not know.
    UnsupportedBundleVersion,
    /// A bundle whose fields do not have the shape its version defines.
    MalformedBundle,
    /// An entry that is not a credential or exceeds the credential limits.
    /// `index` is its position in a bundle or array; absent for a bare
    /// credential. `reason` as for [`InputError::Json`].
    Credential {
        #[serde(skip_serializing_if = "Option::is_none")]
        index: Option<usize>,
        reason: &'static str,
    },
    /// The verification time is not an RFC 3339 UTC timestamp ending in `Z`,
    /// the only form that compares correctly with the credential's times.
    Time,
    /// The DNS answers are not a JSON object of names to string arrays or
    /// `null`.
    DnsAnswers,
    /// The trust inputs are not the JSON of an `AttestationTrust`.
    Trust,
    /// The anchor receipt JSON could not be decoded.
    AnchorReceipt,
    /// The Bitcoin block header JSON could not be decoded or was not 80 bytes of hex.
    BitcoinHeader,
    /// Offline anchor verification failed.
    AnchorInvalid { detail: String },
}

impl InputError {
    /// The JSON both calls throw for this error.
    fn to_thrown_json(&self) -> String {
        serde_json::to_string(self).expect("an error code serialises")
    }
}

fn json_reason(error: &UntrustedJsonError) -> &'static str {
    match error {
        UntrustedJsonError::TooLarge { .. } => "too_large",
        UntrustedJsonError::TooDeep { .. } => "too_deep",
        UntrustedJsonError::TooManyElements { .. } => "too_many_elements",
        UntrustedJsonError::TooManyEntries { .. } => "too_many_entries",
        UntrustedJsonError::StringTooLong { .. } => "string_too_long",
        UntrustedJsonError::DuplicateKey(_) => "duplicate_key",
        UntrustedJsonError::UnsafeNumber(_) => "unsafe_number",
        UntrustedJsonError::InvalidLimits(_) | UntrustedJsonError::Invalid(_) => "invalid",
    }
}

fn link_reason(error: &LinkError) -> &'static str {
    match error {
        LinkError::NoFragment => "no_fragment",
        LinkError::UnsupportedVersion => "unsupported_version",
        LinkError::TooLong => "too_long",
        LinkError::Encoding => "encoding",
        LinkError::Compression(_) => "compression",
        LinkError::TrailingData => "trailing_data",
        LinkError::TooLarge => "too_large",
    }
}

impl From<BundleError> for InputError {
    fn from(error: BundleError) -> Self {
        match error {
            BundleError::Json(e) => InputError::Json {
                reason: json_reason(&e),
            },
            BundleError::UnsupportedVersion(_) => InputError::UnsupportedBundleVersion,
            BundleError::NotABundle | BundleError::Malformed(_) => InputError::MalformedBundle,
            BundleError::Credential { index, source } => InputError::Credential {
                index: Some(index),
                reason: json_reason(&source),
            },
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Inspection {
    kind: InputKind,
    credentials: usize,
    /// TXT names to look up, sorted and without duplicates.
    dns_names: Vec<String>,
}

/// Who stands behind a credential: one of the five cases of the verdicts
/// table, as a code the caller words. Judged apart from the decision, which
/// it never changes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "case", rename_all = "snake_case")]
pub enum Provenance {
    /// The organisation's domain lists the signing key. `name` and `domain`
    /// are the ones the domain publishes.
    Organisation { name: String, domain: String },
    /// The credential names an organisation whose domain answered and does
    /// not list the signing key: its Alexandria record leaves the key out, or
    /// it publishes no Alexandria record at all.
    OrganisationKeyNotListed {
        key: String,
        name: Option<String>,
        domain: String,
    },
    /// The credential names an organisation, and its domain could not be
    /// checked: the answer for it was `null` or not supplied, or its
    /// Alexandria record cannot be read or appears more than once.
    OrganisationUnchecked {
        key: String,
        name: Option<String>,
        domain: String,
    },
    /// Names no organisation; the issuer is not the holder.
    Key { key: String },
    /// The issuer is the holder.
    SelfReported,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct CredentialOutcome {
    index: usize,
    credential_id: String,
    decision: AcceptanceDecision,
    pending_reasons: Vec<VerificationPendingReason>,
    provenance: Provenance,
    status_valid_from: Option<String>,
    result: VerificationResult,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Verification {
    kind: InputKind,
    credentials: Vec<CredentialOutcome>,
}

enum Opened {
    Bundle(Box<OpenedBundle>),
    Bare(Vec<VerifiableCredential>),
}

impl Opened {
    fn credentials(&self) -> &[VerifiableCredential] {
        match self {
            Opened::Bundle(b) => &b.credentials,
            Opened::Bare(v) => v,
        }
    }
}

/// Read `input` as one of the four forms.
fn open(input: &str) -> Result<(InputKind, Opened), InputError> {
    let input = input.trim();
    let (link, bytes) = if input.starts_with(['{', '[']) {
        (false, input.as_bytes().to_vec())
    } else {
        let fragment = match input.split_once('#') {
            Some((_, fragment)) => fragment,
            None if input.starts_with(share_link::VERSION_TAG) => input,
            None if input.starts_with("https://") || input.starts_with("http://") => {
                return Err(InputError::ShareLink {
                    reason: link_reason(&LinkError::NoFragment),
                })
            }
            None => return Err(InputError::Unrecognised),
        };
        let bytes = share_link::decode_fragment(fragment).map_err(|e| InputError::ShareLink {
            reason: link_reason(&e),
        })?;
        (true, bytes)
    };
    let value = parse_untrusted(&bytes, &BUNDLE_JSON_LIMITS).map_err(|e| InputError::Json {
        reason: json_reason(&e),
    })?;
    let kind = |bare| if link { InputKind::ShareLink } else { bare };
    match &value {
        Value::Object(map) if map.contains_key("format_version") => {
            let opened = bundle::open_value(&value)?;
            Ok((kind(InputKind::Bundle), Opened::Bundle(Box::new(opened))))
        }
        Value::Array(entries) => {
            let credentials = entries
                .iter()
                .enumerate()
                .map(|(i, entry)| credential(entry, Some(i)))
                .collect::<Result<Vec<_>, _>>()?;
            Ok((kind(InputKind::Credentials), Opened::Bare(credentials)))
        }
        _ => Ok((
            kind(InputKind::Credential),
            Opened::Bare(vec![credential(&value, None)?]),
        )),
    }
}

fn credential(value: &Value, index: Option<usize>) -> Result<VerifiableCredential, InputError> {
    let refused = |e: &UntrustedJsonError| InputError::Credential {
        index,
        reason: json_reason(e),
    };
    let bytes = serde_json::to_vec(value)
        .map_err(|e| refused(&UntrustedJsonError::Invalid(e.to_string())))?;
    decode_credential(&bytes).map_err(|e| refused(&e))
}

/// `YYYY-MM-DDTHH:MM:SS`, optional fraction, `Z`: what `Date.toISOString()`
/// gives. The library compares times as strings, which is sound only when
/// every time is UTC in this form.
fn is_utc_timestamp(s: &str) -> bool {
    let b = s.as_bytes();
    let digits = |r: std::ops::Range<usize>| b[r].iter().all(u8::is_ascii_digit);
    b.len() >= 20
        && digits(0..4)
        && b[4] == b'-'
        && digits(5..7)
        && b[7] == b'-'
        && digits(8..10)
        && b[10] == b'T'
        && digits(11..13)
        && b[13] == b':'
        && digits(14..16)
        && b[16] == b':'
        && digits(17..19)
        && match &b[19..] {
            [b'Z'] => true,
            [b'.', fraction @ .., b'Z'] => {
                !fraction.is_empty() && fraction.iter().all(u8::is_ascii_digit)
            }
            _ => false,
        }
}

/// The TXT name to look up for a credential's organisation, if it names one.
fn dns_name(vc: &VerifiableCredential) -> Option<(String, String)> {
    let domain = vc.issuer.domain()?;
    let name = org::txt_name(domain).ok()?;
    Some((domain.to_string(), name))
}

fn provenance(
    vc: &VerifiableCredential,
    dns_answers: &BTreeMap<String, Option<Vec<String>>>,
) -> Provenance {
    if vc.issuer.id() == &vc.credential_subject.id {
        return Provenance::SelfReported;
    }
    let key = vc.issuer.as_str().to_string();
    let Some((domain, txt_name)) = dns_name(vc) else {
        return Provenance::Key { key };
    };
    let name = vc.issuer.name().map(str::to_string);
    let Some(Some(records)) = dns_answers.get(&txt_name) else {
        return Provenance::OrganisationUnchecked { key, name, domain };
    };
    // The domain answered. With no Alexandria record, or a readable one
    // without this key, it does not stand behind the key. A record of ours
    // that cannot be read, or two of them, says nothing either way: the same
    // as a failed lookup, as the app treats an unreadable descriptor.
    let backing = org::descriptor_from_txt(&domain, records)
        .map(|descriptor| org::organisation_backing(vc, Some(&descriptor)));
    match backing {
        Ok(OrganisationBacking::Verified { name, domain }) => {
            Provenance::Organisation { name, domain }
        }
        Ok(OrganisationBacking::KeyNotListed) | Err(OrgError::NoRecord) => {
            Provenance::OrganisationKeyNotListed { key, name, domain }
        }
        Ok(_) | Err(_) => Provenance::OrganisationUnchecked { key, name, domain },
    }
}

/// [`verify`] before serialisation. `bare_store` is what a bare credential
/// is verified against: [`NullStore`] in the exported call, the vectors'
/// stores in the tests. A bundle always uses its own.
fn run(
    input: &str,
    now: &str,
    dns_answers: Option<&str>,
    trust: Option<&str>,
    bare_store: &dyn VerificationStore,
) -> Result<Verification, InputError> {
    if !is_utc_timestamp(now) {
        return Err(InputError::Time);
    }
    let dns_answers: BTreeMap<String, Option<Vec<String>>> = match dns_answers {
        None | Some("") => BTreeMap::new(),
        Some(json) => serde_json::from_str(json).map_err(|_| InputError::DnsAnswers)?,
    };
    let trust: AttestationTrust = match trust {
        None | Some("") => AttestationTrust::default(),
        Some(json) => serde_json::from_str(json).map_err(|_| InputError::Trust)?,
    };
    let (kind, opened) = open(input)?;
    let store: &dyn VerificationStore = match &opened {
        Opened::Bundle(b) => &b.store,
        Opened::Bare(_) => bare_store,
    };
    let policy = VerificationPolicy::default();
    let credentials = opened
        .credentials()
        .iter()
        .enumerate()
        .map(|(index, vc)| {
            let result = verify_credential_with_attestation(store, vc, now, &policy, &trust);
            CredentialOutcome {
                index,
                credential_id: result.credential_id.clone(),
                decision: result.acceptance_decision,
                pending_reasons: result.pending_reasons.clone(),
                provenance: provenance(vc, &dns_answers),
                status_valid_from: result.status_valid_from.clone(),
                result,
            }
        })
        .collect();
    Ok(Verification { kind, credentials })
}

/// What `input` is, how many credentials it holds and which DNS names to
/// look up, as JSON: `{"kind", "credentials", "dnsNames"}`. Throws an
/// [`InputError`] as JSON.
#[wasm_bindgen]
pub fn inspect(input: &str) -> Result<String, String> {
    let (kind, opened) = open(input).map_err(|e| e.to_thrown_json())?;
    let dns_names: BTreeSet<String> = opened
        .credentials()
        .iter()
        .filter_map(|vc| dns_name(vc).map(|(_, name)| name))
        .collect();
    let inspection = Inspection {
        kind,
        credentials: opened.credentials().len(),
        dns_names: dns_names.into_iter().collect(),
    };
    Ok(serde_json::to_string(&inspection).expect("an inspection serialises"))
}

/// Verify every credential in `input` at `now` under the default policy.
///
/// `now` is an RFC 3339 UTC timestamp ending in `Z`, as
/// `Date.prototype.toISOString` gives.
///
/// `dns_answers` is JSON mapping each name [`inspect`] returned to the TXT
/// records found there (each record's character-strings unquoted and
/// joined), or to `null` when the lookup failed. A name left out counts as
/// failed. It decides the provenance case only, never the decision.
///
/// `trust` is the JSON of the attestation trust inputs (the release
/// archive's `trust.json`); without it, device attestation evidence verifies
/// as `unverifiable`.
///
/// Returns JSON: `{"kind", "credentials": [{"index", "credentialId",
/// "decision", "pendingReasons", "provenance": {"case", ...},
/// "statusValidFrom", "result"}]}`, in input order. Throws an
/// [`InputError`] as JSON.
#[wasm_bindgen]
pub fn verify(
    input: &str,
    now: &str,
    dns_answers: Option<String>,
    trust: Option<String>,
) -> Result<String, String> {
    let verification = run(
        input,
        now,
        dns_answers.as_deref(),
        trust.as_deref(),
        &NullStore,
    )
    .map_err(|e| e.to_thrown_json())?;
    Ok(serde_json::to_string(&verification).expect("a verification serialises"))
}

#[derive(Debug, Deserialize)]
struct BitcoinHeaderInput {
    block_height: u64,
    block_header_hex: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct AnchorVerificationOutcome {
    credential_hash: String,
    kind: AnchorKind,
    network: String,
    offline: OfflineAnchorVerification,
    #[serde(skip_serializing_if = "Option::is_none")]
    bitcoin_header_match: Option<BitcoinHeaderMatch>,
}

fn run_verify_anchor(
    credential_json: &str,
    receipt_json: &str,
    bitcoin_header: Option<&str>,
) -> Result<AnchorVerificationOutcome, InputError> {
    let vc = decode_credential(credential_json.as_bytes()).map_err(|e| InputError::Credential {
        index: None,
        reason: json_reason(&e),
    })?;
    let receipt: AnchorReceipt =
        serde_json::from_str(receipt_json).map_err(|_| InputError::AnchorReceipt)?;
    let credential_hash = anchor::integrity_hash(&vc).map_err(|e| InputError::AnchorInvalid {
        detail: e.to_string(),
    })?;
    let offline = anchor::verify_anchor_offline(&receipt, &vc, &credential_hash).map_err(|e| {
        InputError::AnchorInvalid {
            detail: e.to_string(),
        }
    })?;
    let bitcoin_header_match = match bitcoin_header {
        None | Some("") => None,
        Some(json) => {
            let input: BitcoinHeaderInput =
                serde_json::from_str(json).map_err(|_| InputError::BitcoinHeader)?;
            let bytes = decode_hex_80(&input.block_header_hex).ok_or(InputError::BitcoinHeader)?;
            let matched = anchor::verify_ots_anchor_with_header(
                &receipt,
                &vc,
                &credential_hash,
                input.block_height,
                &bytes,
            )
            .map_err(|e| InputError::AnchorInvalid {
                detail: e.to_string(),
            })?;
            Some(matched)
        }
    };
    Ok(AnchorVerificationOutcome {
        credential_hash,
        kind: receipt.kind(),
        network: receipt.network().to_string(),
        offline,
        bitcoin_header_match,
    })
}

fn decode_hex_80(s: &str) -> Option<[u8; 80]> {
    if s.len() != 160 {
        return None;
    }
    let mut out = [0u8; 80];
    let bytes = s.as_bytes();
    for (i, slot) in out.iter_mut().enumerate() {
        let hi = (bytes[i * 2] as char).to_digit(16)? as u8;
        let lo = (bytes[i * 2 + 1] as char).to_digit(16)? as u8;
        *slot = (hi << 4) | lo;
    }
    Some(out)
}

/// Verify an [`AnchorReceipt`] (Cardano signed CBOR or OpenTimestamps `.ots`)
/// against a credential completely offline.
///
/// For OpenTimestamps receipts, an optional `bitcoin_header` JSON object
/// (`{"block_height": <u64>, "block_header_hex": "<160-char hex>"}`) also
/// verifies proof-of-work and Merkle root inclusion against that header.
#[wasm_bindgen]
pub fn verify_anchor(
    credential_json: &str,
    receipt_json: &str,
    bitcoin_header: Option<String>,
) -> Result<String, String> {
    let outcome = run_verify_anchor(credential_json, receipt_json, bitcoin_header.as_deref())
        .map_err(|e| e.to_thrown_json())?;
    Ok(serde_json::to_string(&outcome).expect("an anchor verification serialises"))
}

#[cfg(test)]
mod tests;
