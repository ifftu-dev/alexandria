//! Guardian invite codes (cross-device parental oversight).
//!
//! The learner creates a single-use code containing dial information and a
//! fresh 32-byte link key. The adult confirms the named learner on their own
//! profile and sends a credential-backed offer. The learner reviews that adult
//! and an example of future updates before confirming on their own profile.
//!
//! An unexpired offer survives disconnects. The adult's next matching request
//! after learner confirmation consumes the invite, activates the ward link and
//! records the boundary for future sharing. The sealed completion reply lets
//! the adult activate their side. Earlier learning activity stays private.

use base64::Engine;
use serde::{Deserialize, Serialize};
use zeroize::Zeroize;

use crate::crypto::hash::blake2b_256;

/// Everything the parent's device needs to dial the child and complete
/// the guardian link. Serialised into the invite code.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuardianInvite {
    /// Child's did:key.
    pub child_did: String,
    /// Child's stake address (for display / record only — no match check).
    pub child_stake_address: String,
    /// Child's libp2p PeerId (base58).
    pub child_peer_id: String,
    /// Child's dialable multiaddresses.
    pub addresses: Vec<String>,
    /// The 32-byte symmetric key sealing every guardian exchange.
    pub shared_key: [u8; 32],
    /// Child's display name, for the parent's confirmation screen.
    pub display_name: Option<String>,
}

impl std::fmt::Debug for GuardianInvite {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GuardianInvite")
            .field("identity", &"<redacted>")
            .field("routing", &"<redacted>")
            .field("shared_key", &"<redacted>")
            .finish()
    }
}

impl Drop for GuardianInvite {
    fn drop(&mut self) {
        self.shared_key.zeroize();
    }
}

/// Encode a [`GuardianInvite`] into its transportable string form.
pub fn encode(invite: &GuardianInvite) -> Result<String, String> {
    let json = serde_json::to_vec(invite).map_err(|e| format!("encode guardian invite: {e}"))?;
    Ok(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(json))
}

/// Decode an invite code string back into a [`GuardianInvite`].
pub fn decode(code: &str) -> Result<GuardianInvite, String> {
    let json = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(code.trim())
        .map_err(|e| format!("decode guardian invite: {e}"))?;
    serde_json::from_slice(&json).map_err(|e| format!("parse guardian invite: {e}"))
}

/// Stable hash of an invite code string: how both devices name the invite.
/// The learner's device keeps the code itself only until an adult uses it.
pub fn code_hash(code: &str) -> String {
    hex::encode(blake2b_256(code.trim().as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> GuardianInvite {
        GuardianInvite {
            child_did: "did:key:zChild".into(),
            child_stake_address: "stake_test1uchild".into(),
            child_peer_id: "12D3KooWChild".into(),
            addresses: vec!["/ip4/192.168.1.9/tcp/4001".into()],
            shared_key: [11u8; 32],
            display_name: Some("Ada".into()),
        }
    }

    #[test]
    fn encode_decode_round_trip() {
        let invite = sample();
        let s = encode(&invite).unwrap();
        assert_eq!(decode(&s).unwrap(), invite);
    }

    #[test]
    fn code_hash_is_stable_and_ignores_whitespace() {
        let s = encode(&sample()).unwrap();
        assert_eq!(code_hash(&s), code_hash(&format!(" {s}\n")));
    }

    #[test]
    fn decode_rejects_garbage() {
        assert!(decode("!!!nope!!!").is_err());
        assert!(decode("YWJj").is_err());
    }

    #[test]
    fn debug_output_redacts_invite_identity_and_key() {
        let invite = sample();
        let debug = format!("{invite:?}");

        assert!(debug.contains("<redacted>"));
        assert!(!debug.contains("did:key:zChild"));
        assert!(!debug.contains("stake_test1uchild"));
        assert!(!debug.contains("12D3KooWChild"));
        assert!(!debug.contains("192.168.1.9"));
        assert!(!debug.contains("Ada"));
        assert!(!debug.contains("11, 11, 11"));
    }
}
