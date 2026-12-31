//! The key of a case, and the signed statements encrypted with it. Nothing
//! here reads the database.

use alexandria_verify::did::{Did, IdentityPublicKeys};
use alexandria_verify::vc::sign::HybridSigningKey;
use base64::{engine::general_purpose::STANDARD, Engine};
use ed25519_dalek::SigningKey;
use rand::RngCore;
use x_wing::DecapsulationKey;

use super::super::record::{canonical, check_signature, hash, is_id, sign_bytes, text};
use super::super::{CouncilError, Result, SEATS};
use crate::crypto::{group_key, seal};
use crate::domain::council::{Body, CouncilRecord};
use crate::domain::council_case::*;
use crate::domain::people::NameSnapshot;

pub const MAX_MATCHES: usize = 10;
pub const MAX_STATEMENT_CHARS: usize = 2000;
/// Compressed bytes of one course document or lesson.
pub const MAX_EVIDENCE_BYTES: usize = 64 * 1024;
const ENTRY_DOMAIN: &[u8] = b"alexandria-test-council-case/1\n";
const REVIEW_DOMAIN: &[u8] = b"alexandria-test-council-review/1\n";
const DRAW_DOMAIN: &[u8] = b"alexandria-test-council-draw/1\n";
const SEAL_DOMAIN: &[u8] = b"alexandria:council-case-key:v1";

/// Opens and signs everything in one case.
#[derive(Clone, PartialEq, Eq)]
pub struct CaseKey([u8; 32]);

impl CaseKey {
    /// The hash of the report, who made it and when, so no other report fits
    /// the case. The random nonce in it keeps the key from being guessed.
    fn of(report: &Report, reporter: &str, at: i64) -> Result<Self> {
        let bytes = canonical(ENTRY_DOMAIN, &(report, reporter, at))?;
        Ok(Self(blake3::derive_key(
            "alexandria test council case key 1",
            &bytes,
        )))
    }

    pub fn parse(hex_key: &str) -> Option<Self> {
        hex::decode(hex_key).ok()?.try_into().ok().map(Self)
    }

    pub fn to_hex(&self) -> String {
        hex::encode(self.0)
    }

    pub fn signing(&self) -> SigningKey {
        SigningKey::from_bytes(&blake3::derive_key(
            "alexandria test council case signing 1",
            &self.0,
        ))
    }

    fn sealing(&self) -> [u8; 32] {
        blake3::derive_key("alexandria test council case sealing 1", &self.0)
    }

    pub fn case_id(&self) -> String {
        CouncilRecord::case_actor(&self.signing().verifying_key())
    }

    /// This key for one person, found by their long-form DID.
    fn wrap(&self, document: &str) -> Result<String> {
        let identity = IdentityPublicKeys::from_long_did(&Did(document.to_owned()))
            .map_err(|_| CouncilError::BadRecord)?;
        let sealed = seal::encapsulation_key_from_identity(&identity)
            .and_then(|to| seal::seal(&to, SEAL_DOMAIN, self.case_id().as_bytes(), &self.0))
            .map_err(|e| CouncilError::Storage(e.to_string()))?;
        Ok(STANDARD.encode(sealed))
    }

    /// The case key in `wrapped`, if it was sealed to this person.
    pub fn unwrap(wrapped: &str, open: &DecapsulationKey, case_id: &str) -> Option<Self> {
        let sealed = STANDARD.decode(wrapped).ok()?;
        let bytes = seal::open(open, SEAL_DOMAIN, case_id.as_bytes(), &sealed).ok()?;
        let key = Self(bytes.try_into().ok()?);
        (key.case_id() == case_id).then_some(key)
    }

    /// Encrypt a statement into a record, and give the case key to the people
    /// with these long-form DIDs.
    pub fn seal(
        &self,
        council_id: &str,
        entry: &CaseEntry,
        documents: &[String],
    ) -> Result<CouncilRecord> {
        let data = group_key::encrypt_with_aad(
            &self.sealing(),
            entry.case_id.as_bytes(),
            &serde_json::to_vec(entry)?,
        )
        .map_err(|e| CouncilError::Storage(e.to_string()))?;
        let body = Body::Sealed {
            keys: documents
                .iter()
                .map(|document| self.wrap(document))
                .collect::<Result<_>>()?,
            data: STANDARD.encode(data),
        };
        CouncilRecord::sign_for_case(&self.signing(), council_id, entry.at, body)
    }

    /// [`Self::open`], and check who signed the statement and its shape.
    pub fn check(&self, record: &CouncilRecord) -> Result<(String, CaseEntry)> {
        let (id, entry) = self.open(record)?;
        entry.verify()?;
        Ok((id, entry))
    }

    /// The statement in a record of this case, with its own id. The record
    /// must have passed [`Self::check`] before it was stored.
    pub fn open(&self, record: &CouncilRecord) -> Result<(String, CaseEntry)> {
        let Body::Sealed { data, .. } = &record.body else {
            return Err(CouncilError::BadRecord);
        };
        let bytes = STANDARD
            .decode(data)
            .ok()
            .and_then(|data| {
                group_key::decrypt_with_aad(&self.sealing(), record.actor.as_bytes(), &data).ok()
            })
            .ok_or(CouncilError::BadRecord)?;
        let entry: CaseEntry =
            serde_json::from_slice(&bytes).map_err(|_| CouncilError::BadRecord)?;
        if entry.at != record.at || entry.case_id != record.actor {
            return Err(CouncilError::BadRecord);
        }
        let id = entry.id()?;
        if let CaseBody::Report { report } = &entry.body {
            if report.council_id != record.council_id
                || Self::of(report, &entry.actor, entry.at)? != *self
            {
                return Err(CouncilError::BadRecord);
            }
        }
        Ok((id, entry))
    }
}

/// Sign the report that starts a case.
pub fn start(
    key: &HybridSigningKey,
    name: NameSnapshot,
    at: i64,
    report: Report,
) -> Result<(CaseKey, CaseEntry)> {
    let case = CaseKey::of(&report, key.short_did().as_str(), at)?;
    let entry = CaseEntry::sign(key, &case, name, at, CaseBody::Report { report })?;
    Ok((case, entry))
}

impl CaseEntry {
    fn signing_bytes(&self) -> Result<Vec<u8>> {
        canonical(
            ENTRY_DOMAIN,
            &(
                &self.case_id,
                &self.actor,
                &self.actor_document,
                &self.actor_name,
                self.at,
                &self.body,
            ),
        )
    }

    pub fn sign(
        key: &HybridSigningKey,
        case: &CaseKey,
        actor_name: NameSnapshot,
        at: i64,
        body: CaseBody,
    ) -> Result<Self> {
        let mut entry = Self {
            case_id: case.case_id(),
            actor: key.short_did().as_str().to_owned(),
            actor_document: key.long_did().as_str().to_owned(),
            actor_name,
            at,
            body,
            signature: String::new(),
        };
        entry.signature = sign_bytes(key.ed25519(), &entry.signing_bytes()?);
        Ok(entry)
    }

    pub fn id(&self) -> Result<String> {
        Ok(hash(&self.signing_bytes()?))
    }

    /// Check the signature and shape. Whether this person may say this now is
    /// up to the case.
    fn verify(&self) -> Result<()> {
        let bytes = self.signing_bytes()?;
        check_signature(
            &self.actor,
            Some(&self.actor_document),
            &bytes,
            &self.signature,
        )?;
        let said = |value: &str| text(value, MAX_STATEMENT_CHARS);
        let ok = self.actor_name.validate().is_ok()
            && match &self.body {
                CaseBody::Report { report } => {
                    is_id(&report.nonce)
                        && is_id(&report.author)
                        && report.author != self.actor
                        && is_hash(&report.course_cid)
                        && is_hash(&report.source_cid)
                        && is_hash(&report.draw_hash)
                        && (1..=MAX_MATCHES).contains(&report.matches.len())
                        && report
                            .matches
                            .iter()
                            .all(|m| is_id(&m.lesson_id) && is_id(&m.source_lesson_id))
                        && said(&report.statement)
                }
                CaseBody::Evidence { data } => data.len() <= MAX_EVIDENCE_BYTES * 4 / 3 + 4,
                CaseBody::Reply { text } => said(text),
                CaseBody::Fixed { course_cid } => is_hash(course_cid),
                CaseBody::Ask { response_id, draw } => {
                    response_id.as_deref().is_none_or(is_hash) && is_id(draw)
                }
                CaseBody::Commit { ask_id, hash } => is_hash(ask_id) && is_hash(hash),
                CaseBody::Open {
                    commits,
                    reason,
                    salt,
                    ..
                } => {
                    commits.len() <= SEATS
                        && commits.iter().all(|c| is_hash(c))
                        && said(reason)
                        && is_id(salt)
                }
                CaseBody::Appeal { reason } => said(reason),
                CaseBody::Check { fix_id, .. } => is_hash(fix_id),
                CaseBody::Withdraw
                | CaseBody::StepAside
                | CaseBody::Decide { .. }
                | CaseBody::MoveOn => true,
            };
        if ok {
            Ok(())
        } else {
            Err(CouncilError::BadRecord)
        }
    }
}

fn is_hash(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

pub fn nonce() -> String {
    let mut bytes = [0; 32];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    hex::encode(bytes)
}

/// The hash a reviewer signs before anyone can read the review.
pub fn review_hash(
    case_id: &str,
    ask_id: &str,
    reviewer: &str,
    finding: Finding,
    reason: &str,
    salt: &str,
) -> Result<String> {
    let review = (case_id, ask_id, reviewer, finding, reason, salt);
    Ok(hash(&canonical(REVIEW_DOMAIN, &review)?))
}

/// The reporter's half of the draw: fixed when they report, so it cannot be
/// chosen once the author has replied. Only they can work it out.
pub fn draw(key: &HybridSigningKey, nonce: &str) -> Result<String> {
    Ok(hash(
        sign_bytes(key.ed25519(), &canonical(DRAW_DOMAIN, &nonce)?).as_bytes(),
    ))
}

pub fn draw_hash(draw: &str) -> String {
    hash(draw.as_bytes())
}

/// A member's place in the draw. The author's signed response is in it, so
/// neither side alone decides who reviews.
pub fn draw_place(case_id: &str, draw: &str, response_id: Option<&str>, did: &str) -> String {
    hash(format!("{case_id}\n{draw}\n{}\n{did}", response_id.unwrap_or("")).as_bytes())
}
