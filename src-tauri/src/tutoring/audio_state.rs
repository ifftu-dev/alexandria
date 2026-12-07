//! Ephemeral microphone and speaking state on the encrypted room channel.
use iroh::{PublicKey, SecretKey, Signature};

pub(super) const PREFIX: &[u8] = b"ALXAS1";
const BODY_LEN: usize = 32 + 8 + 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub(super) enum AudioState {
    Muted = 0,
    Quiet = 1,
    Speaking = 2,
}

pub(super) fn encode(key: &SecretKey, topic: &[u8], timestamp: u64, state: AudioState) -> Vec<u8> {
    let mut bytes = PREFIX.to_vec();
    bytes.extend_from_slice(key.public().as_bytes());
    bytes.extend_from_slice(&timestamp.to_be_bytes());
    bytes.push(state as u8);
    let signature = key.sign(&[PREFIX, topic, &bytes[PREFIX.len()..]].concat());
    bytes.extend_from_slice(&signature.to_bytes());
    bytes
}

/// Exact-length frames have a single signer, room, timestamp and state.
/// Only the verified key identifies the peer to update.
pub(super) fn decode(bytes: &[u8], topic: &[u8]) -> Option<(PublicKey, u64, AudioState)> {
    let payload = bytes.strip_prefix(PREFIX)?;
    if payload.len() != BODY_LEN + Signature::LENGTH {
        return None;
    }
    let (body, signature) = payload.split_at(BODY_LEN);
    let (key, rest) = body.split_first_chunk::<32>()?;
    let (time, flag) = rest.split_first_chunk::<8>()?;
    let state = match flag {
        [0] => AudioState::Muted,
        [1] => AudioState::Quiet,
        [2] => AudioState::Speaking,
        _ => return None,
    };
    let sender = PublicKey::from_bytes(key).ok()?;
    sender
        .verify(
            &[PREFIX, topic, body].concat(),
            &Signature::try_from(signature).ok()?,
        )
        .ok()?;
    Some((sender, u64::from_be_bytes(*time), state))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_room_recovers_the_signing_node_and_its_audio_state() {
        let sender = iroh::SecretKey::from_bytes(&[12; 32]);
        let room = [3; 32];
        let bytes = encode(&sender, &room, 42, AudioState::Speaking);
        assert_eq!(
            decode(&bytes, &room),
            Some((sender.public(), 42, AudioState::Speaking))
        );
        assert!(decode(&bytes, &[4; 32]).is_none());
    }

    #[test]
    fn a_malformed_or_oversized_announcement_cannot_change_a_peer() {
        let key = iroh::SecretKey::from_bytes(&[1; 32]);
        let room = [7; 32];
        let bytes = encode(&key, &room, 9, AudioState::Muted);
        let mut forged = bytes.clone();
        forged[PREFIX.len()..PREFIX.len() + 32]
            .copy_from_slice(iroh::SecretKey::from_bytes(&[2; 32]).public().as_bytes());
        assert!(decode(&forged, &room).is_none());
        assert!(decode(&bytes[..bytes.len() - 1], &room).is_none());
        assert!(decode(&[bytes, vec![0; 4096]].concat(), &room).is_none());
    }
}
