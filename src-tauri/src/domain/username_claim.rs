//! Signed username claims for the DHT username registry.
//!
//! A claim binds `@username → DID`, signed by the DID's own key —
//! `did:key` embeds the public key, so any node verifies a claim
//! offline with no PKI. Claims live in the Kademlia DHT under
//! `SHA256("alexandria:username:v1:" + username)` and are cached
//! locally in `username_claims`.
//!
//! Conflicting claims order deterministically (strongest first):
//!   1. tier — anchored (Cardano tx) > receipted (relay countersig) > bare
//!   2. time — anchor slot / receipt time / self-asserted `claimed_at`
//!   3. lexicographic DID as the final tiebreak
//!
//! Phase 1 produces bare claims only; `receipts` and `anchor` are
//! carried in the format now so later phases need no migration.

use std::cmp::Ordering;

use alexandria_verify::vc::sign::HybridSigningKey;
use ed25519_dalek::{Signer, SigningKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::crypto::did::{Did, IdentityPublicKeys};

pub const CLAIM_VERSION: u32 = 1;

/// How long a released username stays reserved for its old owner
/// before anyone may claim it (anti-squat + accidental-release undo).
pub const RELEASE_GRACE_SECS: i64 = 30 * 24 * 3600;

/// Owner-signed release of a username — the tombstone. After
/// [`RELEASE_GRACE_SECS`] the claim stops counting in conflict
/// ordering and relays free the name for new claimants. Within the
/// grace window the owner can undo by republishing without the
/// release.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Release {
    pub released_at: i64,
    /// Ed25519 (hex) by the claim's DID key over
    /// [`canonical_release_bytes`].
    pub sig: String,
}

pub fn canonical_release_bytes(username: &str, did: &str, released_at: i64) -> Vec<u8> {
    format!("alexandria-username-release-v1|{username}|{did}|{released_at}").into_bytes()
}

/// Relay countersignature (Phase 2). The relay attests it first saw
/// this claim at `received_at`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RelayReceipt {
    pub relay_peer_id: String,
    pub received_at: i64,
    pub sig: String,
}

/// Cardano anchor (Phase 3). The claim hash appears in a metadata tx;
/// the slot is a trustless timestamp.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CardanoAnchor {
    pub tx_hash: String,
    pub slot: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct UsernameClaim {
    pub version: u32,
    /// Normalized handle: lowercase `[a-z0-9_]{3,32}`.
    pub username: String,
    pub did: String,
    /// Long-form `did:peer:4zQm...:z...` document matching `did` for offline
    /// claim verification.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub did_document: Option<String>,
    /// Self-asserted claim time (unix seconds). Trust tier: weakest.
    pub claimed_at: i64,
    /// Ed25519 signature (hex) by the DID key over [`canonical_bytes`].
    pub sig: String,
    /// Receipts from independent relays. Ordering uses the UPPER
    /// MEDIAN of verified receipt times, so a minority of lying
    /// relays cannot backdate (or meaningfully delay) a claim.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub receipts: Vec<RelayReceipt>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor: Option<CardanoAnchor>,
    /// Owner-signed tombstone — see [`Release`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release: Option<Release>,
}

/// The DHT record key for a username.
pub fn dht_key(username: &str) -> Vec<u8> {
    let mut h = Sha256::new();
    h.update(b"alexandria:username:v1:");
    h.update(username.as_bytes());
    h.finalize().to_vec()
}

/// Bytes covered by the owner signature. The receipt/anchor are *not*
/// covered — they attest the claim from outside and arrive later.
fn canonical_bytes(username: &str, did: &str, claimed_at: i64) -> Vec<u8> {
    format!("alexandria-username-claim-v1|{username}|{did}|{claimed_at}").into_bytes()
}

impl UsernameClaim {
    /// Create + sign a bare claim with the DID's signing key.
    pub fn create(username: &str, did: &Did, claimed_at: i64, key: &HybridSigningKey) -> Self {
        let sig = key
            .ed25519()
            .sign(&canonical_bytes(username, did.as_str(), claimed_at));
        UsernameClaim {
            version: CLAIM_VERSION,
            username: username.to_string(),
            did: did.as_str().to_string(),
            did_document: Some(key.long_did().as_str().to_string()),
            claimed_at,
            sig: hex::encode(sig.to_bytes()),
            receipts: Vec::new(),
            anchor: None,
            release: None,
        }
    }

    /// Sign + attach a release tombstone.
    pub fn release(&mut self, released_at: i64, key: &SigningKey) {
        let sig = key.sign(&canonical_release_bytes(
            &self.username,
            &self.did,
            released_at,
        ));
        self.release = Some(Release {
            released_at,
            sig: hex::encode(sig.to_bytes()),
        });
    }

    /// Verify the release signature (when present) against the
    /// claim's own DID key. Invalid releases are treated as absent —
    /// nobody but the owner can tombstone a name.
    pub fn release_valid(&self) -> bool {
        let Some(ref rel) = self.release else {
            return false;
        };
        let Ok(identity) = IdentityPublicKeys::resolve_from_did_or_doc(
            &Did(self.did.clone()),
            self.did_document.as_deref(),
        ) else {
            return false;
        };
        let vk = identity.ed25519;
        let Ok(bytes) = hex::decode(&rel.sig) else {
            return false;
        };
        let Ok(sig_bytes) = <[u8; 64]>::try_from(bytes) else {
            return false;
        };
        let sig = ed25519_dalek::Signature::from_bytes(&sig_bytes);
        vk.verify_strict(
            &canonical_release_bytes(&self.username, &self.did, rel.released_at),
            &sig,
        )
        .is_ok()
    }

    /// `true` once a valid release has aged past the grace window —
    /// the claim no longer counts and the name is free.
    pub fn is_expired(&self, now: i64) -> bool {
        match self.release {
            Some(ref rel) if self.release_valid() => now >= rel.released_at + RELEASE_GRACE_SECS,
            _ => false,
        }
    }

    /// Dedupe receipts by relay — one receipt per relay counts. Call
    /// after deserializing.
    pub fn normalize(mut self) -> Self {
        self.receipts
            .sort_by(|a, b| a.relay_peer_id.cmp(&b.relay_peer_id));
        self.receipts
            .dedup_by(|a, b| a.relay_peer_id == b.relay_peer_id);
        self
    }

    /// Add a receipt (one per relay; first wins).
    pub fn add_receipt(&mut self, r: RelayReceipt) {
        if !self
            .receipts
            .iter()
            .any(|x| x.relay_peer_id == r.relay_peer_id)
        {
            self.receipts.push(r);
            self.receipts
                .sort_by(|a, b| a.relay_peer_id.cmp(&b.relay_peer_id));
        }
    }

    /// Verify the owner signature against the key embedded in the DID.
    pub fn verify(&self) -> Result<(), String> {
        if self.version != CLAIM_VERSION {
            return Err(format!("unsupported claim version {}", self.version));
        }
        let identity = IdentityPublicKeys::resolve_from_did_or_doc(
            &Did(self.did.clone()),
            self.did_document.as_deref(),
        )
        .map_err(|e| format!("bad did: {e:?}"))?;
        let vk = identity.ed25519;
        let sig_bytes: [u8; 64] = hex::decode(&self.sig)
            .map_err(|e| format!("bad sig hex: {e}"))?
            .try_into()
            .map_err(|_| "bad sig length".to_string())?;
        let sig = ed25519_dalek::Signature::from_bytes(&sig_bytes);
        vk.verify_strict(
            &canonical_bytes(&self.username, &self.did, self.claimed_at),
            &sig,
        )
        .map_err(|_| "signature verification failed".to_string())
    }

    /// Trust tier: 2 = anchored, 1 = receipted, 0 = bare.
    pub fn tier(&self) -> u8 {
        if self.anchor.is_some() {
            2
        } else if !self.receipts.is_empty() {
            1
        } else {
            0
        }
    }

    /// The timestamp that counts for ordering, per tier. Receipted
    /// claims use the UPPER MEDIAN of receipt times: with a minority
    /// of dishonest relays, the median is bounded by honest receipts,
    /// so a lying relay can neither backdate a friend nor stall a
    /// victim past the honest timestamps.
    fn effective_time(&self) -> i64 {
        if let Some(a) = self.anchor.as_ref() {
            return a.slot as i64;
        }
        let mut times: Vec<i64> = self.receipts.iter().map(|r| r.received_at).collect();
        if times.is_empty() {
            return self.claimed_at;
        }
        times.sort_unstable();
        times[times.len() / 2]
    }

    /// `true` if `self` beats `other` for the same username.
    /// Deterministic across all nodes: tier desc, time asc, DID asc.
    pub fn beats(&self, other: &UsernameClaim) -> bool {
        match self.tier().cmp(&other.tier()) {
            Ordering::Greater => true,
            Ordering::Less => false,
            Ordering::Equal => match self.effective_time().cmp(&other.effective_time()) {
                Ordering::Less => true,
                Ordering::Greater => false,
                Ordering::Equal => self.did < other.did,
            },
        }
    }
}

/// Pick the winning claim among verified candidates. `now` gates
/// release tombstones: claims whose release has aged past
/// [`RELEASE_GRACE_SECS`] are skipped entirely.
pub fn best_claim_at(claims: Vec<UsernameClaim>, now: i64) -> Option<UsernameClaim> {
    let mut best: Option<UsernameClaim> = None;
    for c in claims {
        if c.verify().is_err() || c.is_expired(now) {
            continue;
        }
        best = match best {
            None => Some(c),
            Some(b) => {
                if c.beats(&b) {
                    Some(c)
                } else {
                    Some(b)
                }
            }
        };
    }
    best
}

/// [`best_claim_at`] with the current wall-clock time.
pub fn best_claim(claims: Vec<UsernameClaim>) -> Option<UsernameClaim> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    best_claim_at(claims, now)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::did::test_did as derive_did_key;

    fn keypair(seed: u8) -> (SigningKey, Did) {
        let key = SigningKey::from_bytes(&[seed; 32]);
        let did = derive_did_key(&key);
        (key, did)
    }

    #[test]
    fn claim_signs_and_verifies() {
        let (key, did) = keypair(7);
        let c = UsernameClaim::create("ada_99", &did, 1000, &crate::crypto::did::test_hybrid(&key));
        assert!(c.verify().is_ok());
    }

    #[test]
    fn tampered_claim_fails_verification() {
        let (key, did) = keypair(7);
        let mut c =
            UsernameClaim::create("ada_99", &did, 1000, &crate::crypto::did::test_hybrid(&key));
        c.username = "eve_99".into();
        assert!(c.verify().is_err());
        // Binding to a different DID also fails.
        let (_, other_did) = keypair(9);
        let mut c2 =
            UsernameClaim::create("ada_99", &did, 1000, &crate::crypto::did::test_hybrid(&key));
        c2.did = other_did.as_str().to_string();
        assert!(c2.verify().is_err());
    }

    #[test]
    fn ordering_earlier_bare_claim_wins() {
        let (k1, d1) = keypair(1);
        let (k2, d2) = keypair(2);
        let a = UsernameClaim::create("x_name", &d1, 100, &crate::crypto::did::test_hybrid(&k1));
        let b = UsernameClaim::create("x_name", &d2, 200, &crate::crypto::did::test_hybrid(&k2));
        assert!(a.beats(&b));
        assert!(!b.beats(&a));
        assert_eq!(best_claim(vec![b, a.clone()]), Some(a));
    }

    #[test]
    fn ordering_anchor_beats_receipt_beats_bare() {
        let (k1, d1) = keypair(1);
        let (k2, d2) = keypair(2);
        // Later anchored claim still beats earlier bare claim.
        let mut anchored =
            UsernameClaim::create("x_name", &d2, 900, &crate::crypto::did::test_hybrid(&k2));
        anchored.anchor = Some(CardanoAnchor {
            tx_hash: "tx".into(),
            slot: 5000,
        });
        let bare = UsernameClaim::create("x_name", &d1, 100, &crate::crypto::did::test_hybrid(&k1));
        assert!(anchored.beats(&bare));

        let mut receipted =
            UsernameClaim::create("x_name", &d1, 100, &crate::crypto::did::test_hybrid(&k1));
        receipted.receipts = vec![RelayReceipt {
            relay_peer_id: "12D3".into(),
            received_at: 150,
            sig: String::new(),
        }];
        assert!(anchored.beats(&receipted));
        assert!(receipted.beats(&bare));
    }

    #[test]
    fn equal_time_tiebreaks_on_did() {
        let (k1, d1) = keypair(1);
        let (k2, d2) = keypair(2);
        let a = UsernameClaim::create("x_name", &d1, 100, &crate::crypto::did::test_hybrid(&k1));
        let b = UsernameClaim::create("x_name", &d2, 100, &crate::crypto::did::test_hybrid(&k2));
        let (lo, hi) = if d1.as_str() < d2.as_str() {
            (a, b)
        } else {
            (b, a)
        };
        assert!(lo.beats(&hi));
    }

    #[test]
    fn median_receipt_time_resists_one_liar() {
        let (k1, d1) = keypair(1);
        let (k2, d2) = keypair(2);
        let rcpt = |id: &str, t: i64| RelayReceipt {
            relay_peer_id: id.into(),
            received_at: t,
            sig: String::new(),
        };
        // Honest claim: receipts at 100 and 110 from two relays.
        let mut honest =
            UsernameClaim::create("x_name", &d1, 100, &crate::crypto::did::test_hybrid(&k1));
        honest.add_receipt(rcpt("relayA", 100));
        honest.add_receipt(rcpt("relayB", 110));
        // Attacker claimed later (real time 500) but one colluding
        // relay backdates to 1; the honest relay says 500.
        let mut attacker =
            UsernameClaim::create("x_name", &d2, 1, &crate::crypto::did::test_hybrid(&k2));
        attacker.add_receipt(rcpt("relayA", 500));
        attacker.add_receipt(rcpt("evil", 1));
        // Upper median: honest = 110, attacker = 500 → honest wins.
        assert!(honest.beats(&attacker));
        assert!(!attacker.beats(&honest));
    }

    #[test]
    fn normalize_keeps_one_receipt_per_relay() {
        let (k1, d1) = keypair(1);
        let mut c =
            UsernameClaim::create("x_name", &d1, 100, &crate::crypto::did::test_hybrid(&k1));
        c.receipts = vec![
            RelayReceipt {
                relay_peer_id: "relayA".into(),
                received_at: 100,
                sig: "s".into(),
            },
            RelayReceipt {
                relay_peer_id: "relayA".into(),
                received_at: 140,
                sig: "s2".into(),
            },
        ];

        let n = c.normalize();

        assert_eq!(n.receipts.len(), 1);
        assert_eq!(n.tier(), 1);
    }

    #[test]
    fn a_claim_carrying_the_retired_receipt_field_is_refused() {
        let (k1, d1) = keypair(1);
        let claim =
            UsernameClaim::create("x_name", &d1, 100, &crate::crypto::did::test_hybrid(&k1));
        let mut value = serde_json::to_value(&claim).expect("claim to json");
        value.as_object_mut().expect("object").insert(
            "receipt".into(),
            serde_json::json!({
                "relay_peer_id": "relayA",
                "received_at": 100,
                "sig": "s",
            }),
        );

        let parsed = serde_json::from_value::<UsernameClaim>(value);

        assert!(
            parsed.is_err(),
            "a claim carrying the retired single receipt must not parse"
        );
    }

    #[test]
    fn release_tombstone_lifecycle() {
        let (k1, d1) = keypair(1);
        let (k2, d2) = keypair(2);
        let mut released =
            UsernameClaim::create("x_name", &d1, 100, &crate::crypto::did::test_hybrid(&k1));
        released.release(1000, &k1);
        assert!(released.release_valid());
        // Within grace: still wins against a later claimant.
        let newcomer =
            UsernameClaim::create("x_name", &d2, 2000, &crate::crypto::did::test_hybrid(&k2));
        let in_grace = 1000 + RELEASE_GRACE_SECS - 1;
        assert_eq!(
            best_claim_at(vec![released.clone(), newcomer.clone()], in_grace),
            Some(released.clone())
        );
        // After grace: the released claim stops counting.
        let after = 1000 + RELEASE_GRACE_SECS;
        assert!(released.is_expired(after));
        assert_eq!(
            best_claim_at(vec![released.clone(), newcomer.clone()], after),
            Some(newcomer)
        );
        // Forged release (wrong key) is ignored entirely.
        let mut forged =
            UsernameClaim::create("x_name", &d1, 100, &crate::crypto::did::test_hybrid(&k1));
        let bogus =
            UsernameClaim::create("x_name", &d1, 100, &crate::crypto::did::test_hybrid(&k2)); // sig by k2
        forged.release = Some(Release {
            released_at: 1000,
            sig: bogus.sig.clone(),
        });
        assert!(!forged.release_valid());
        assert!(!forged.is_expired(after));
    }

    #[test]
    fn best_claim_skips_invalid() {
        let (k1, d1) = keypair(1);
        let (k2, d2) = keypair(2);
        let good = UsernameClaim::create("x_name", &d2, 500, &crate::crypto::did::test_hybrid(&k2));
        // Forged earlier claim: signed by k1 but bound to d2's name slot
        // with a fudged timestamp and broken sig.
        let mut forged =
            UsernameClaim::create("x_name", &d1, 1, &crate::crypto::did::test_hybrid(&k1));
        forged.sig = "00".repeat(64);
        assert_eq!(best_claim(vec![forged, good.clone()]), Some(good));
    }
}
