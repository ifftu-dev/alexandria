use alexandria_verify::json::JsonLimits;
use serde::{Deserialize, Serialize};

/// Largest gossip message the node publishes or accepts, in bytes.
pub const MAX_GOSSIP_MESSAGE_BYTES: usize = 64 * 1024;

/// Structural limits for a signed gossip envelope. The payload, signature and
/// public key encode as JSON arrays of bytes, so an array may hold a whole
/// message's worth of elements while nesting stays two levels deep.
pub const GOSSIP_ENVELOPE_JSON_LIMITS: JsonLimits = JsonLimits {
    max_bytes: MAX_GOSSIP_MESSAGE_BYTES,
    max_depth: 2,
    max_array_len: MAX_GOSSIP_MESSAGE_BYTES,
    max_object_entries: 16,
    max_string_bytes: 1024,
};

/// Structural limits for the topic payload inside a gossip envelope, checked
/// before any topic handler decodes it.
pub const GOSSIP_PAYLOAD_JSON_LIMITS: JsonLimits = JsonLimits {
    max_bytes: MAX_GOSSIP_MESSAGE_BYTES,
    max_depth: 32,
    max_array_len: 4096,
    max_object_entries: 256,
    max_string_bytes: 64 * 1024,
};

/// Structural limits for an unsigned peer exchange announcement.
pub const PEER_EXCHANGE_JSON_LIMITS: JsonLimits = JsonLimits {
    max_bytes: MAX_GOSSIP_MESSAGE_BYTES,
    max_depth: 2,
    max_array_len: 64,
    max_object_entries: 8,
    max_string_bytes: 1024,
};

use super::protocols::WireProtocols;

/// Network-scoped GossipSub topic identifiers derived from the active network
/// profile's `protocol_namespace` (`{protocol_namespace}/{name}/1.0`).
pub fn topic_catalog() -> &'static str {
    &WireProtocols::active().topic_catalog
}

/// Retired taxonomy update topic; every inbound message is rejected before
/// any database access.
pub fn topic_taxonomy() -> &'static str {
    &WireProtocols::active().topic_taxonomy
}

pub fn topic_governance() -> &'static str {
    &WireProtocols::active().topic_governance
}

pub fn topic_profiles() -> &'static str {
    &WireProtocols::active().topic_profiles
}

/// Field Commentary opinions — credentialed-in-domain video takes.
/// Receivers validate the envelope signature AND check that the
/// author's referenced credentials exist locally and cover at least
/// one skill under the target `subject_field_id`. Opinions whose
/// credentials haven't synced yet are held in
/// `opinions_pending_verification`.
pub fn topic_opinions() -> &'static str {
    &WireProtocols::active().topic_opinions
}

/// Peer exchange topic — nodes broadcast their PeerId + listen addresses
/// so that peers-of-peers can discover each other transitively.
pub fn topic_peer_exchange() -> &'static str {
    &WireProtocols::active().topic_peer_exchange
}

// ---- VC-first migration (PRs 2–13) --------------------------------------
/// DID announcements. A `did:key` is its key, so receivers record nothing;
/// an announcement only promotes credentials waiting on that issuer.
pub fn topic_vc_did() -> &'static str {
    &WireProtocols::active().topic_vc_did
}

/// Bitstring Status List snapshots / deltas (§11.2).
/// Versioned — receivers refuse older versions to prevent rollback.
pub fn topic_vc_status() -> &'static str {
    &WireProtocols::active().topic_vc_status
}

/// Subject-authored selective-disclosure presentations (§18). Opt-in;
/// a subject broadcasts a presentation to a specific audience and
/// network members relay it.
pub fn topic_vc_presentation() -> &'static str {
    &WireProtocols::active().topic_vc_presentation
}

/// PinBoard pinning commitments (§12 + §20.4). Peers broadcast opt-in
/// commitments to pin specific subjects' content for community
/// redundancy.
pub fn topic_pinboard() -> &'static str {
    &WireProtocols::active().topic_pinboard
}

// ---- Community plugin system (Phase 3) -----------------------------------
/// Plugin announcements — authors broadcast a manifest CID + metadata so
/// other nodes can discover and (optionally) install. Receivers cache the
/// announcement in `plugin_catalog` for opinion-weighted browse. The full
/// bundle bytes are *not* on this topic — they're fetched on demand from
/// the iroh blob store via the manifest CID.
pub fn topic_plugins() -> &'static str {
    &WireProtocols::active().topic_plugins
}

/// Reserved for the replacement committee certificate protocol. Messages on
/// this topic currently confer no plugin or credential authority.
pub fn topic_plugin_attestations() -> &'static str {
    &WireProtocols::active().topic_plugin_attestations
}

/// Retired Sentinel prior library topic. It stays subscribed until the
/// coordinated wire-protocol removal; every inbound message is rejected
/// before any database access.
pub fn topic_sentinel_priors() -> &'static str {
    &WireProtocols::active().topic_sentinel_priors
}

/// Retired goal-template version topic. It stays subscribed until the
/// coordinated wire-protocol removal; every inbound message is rejected
/// before any database access. Privileged.
pub fn topic_goal_templates() -> &'static str {
    &WireProtocols::active().topic_goal_templates
}

/// Retired question-bank version topic. It stays subscribed until the
/// coordinated wire-protocol removal; every inbound message is rejected
/// before any database access. Privileged.
pub fn topic_question_banks() -> &'static str {
    &WireProtocols::active().topic_question_banks
}

/// All gossip topics the node subscribes to under the active network profile.
pub fn all_topics() -> [&'static str; 16] {
    WireProtocols::active().all_topics()
}

/// Peer exchange message — broadcast on TOPIC_PEER_EXCHANGE.
///
/// Contains the sender's PeerId and all known listen addresses so
/// other nodes can dial them directly.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PeerExchangeMessage {
    /// The PeerId of the broadcasting node.
    pub peer_id: String,
    /// Multiaddresses the node is listening on.
    pub addresses: Vec<String>,
}

/// A signed gossip message envelope.
///
/// Every message broadcast on the P2P network is wrapped in this
/// envelope. The sender signs the payload with their Cardano Ed25519
/// key, enabling receivers to verify authenticity and link the
/// message to an on-chain identity (stake address).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SignedGossipMessage {
    /// The topic this message was published on.
    pub topic: String,
    /// The actual message payload (JSON-encoded, topic-specific).
    /// If `encrypted` is true, this is ciphertext (encrypt-then-sign).
    pub payload: Vec<u8>,
    /// Ed25519 signature over `payload` by the sender's Cardano signing key.
    pub signature: Vec<u8>,
    /// The sender's Ed25519 public key (32 bytes).
    /// This is the Cardano payment verification key, not the libp2p peer key.
    pub public_key: Vec<u8>,
    /// Sender's Cardano stake address (bech32).
    pub stake_address: String,
    /// Unix timestamp (seconds) when the message was created.
    pub timestamp: u64,
    /// Whether the payload is encrypted (for private topics).
    #[serde(default)]
    pub encrypted: bool,
    /// Key identifier for encrypted payloads (e.g., classroom group key version).
    #[serde(default)]
    pub key_id: Option<String>,
}

/// Information about a known peer.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PeerInfo {
    /// libp2p PeerId (base58 encoded).
    pub peer_id: String,
    /// Cardano stake address (if known).
    pub stake_address: Option<String>,
    /// Display name (if known).
    pub display_name: Option<String>,
    /// Last seen timestamp (ISO 8601).
    pub last_seen: String,
    /// Known multiaddresses (JSON array).
    pub addresses: Vec<String>,
    /// Peer roles (e.g., ["instructor", "learner"]).
    pub roles: Vec<String>,
    /// Cached reputation score.
    pub reputation: Option<f64>,
}

/// NAT reachability status.
///
/// Determined by AutoNAT probing — peers try to dial us back
/// to determine if we're publicly reachable.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(tag = "status", content = "address")]
pub enum NatState {
    /// NAT status not yet determined (probing in progress).
    #[default]
    Unknown,
    /// Node is publicly reachable at the given address.
    Public(String),
    /// Node is behind a NAT and not directly reachable.
    Private,
}

/// P2P network status reported to the frontend.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NetworkStatus {
    /// Whether the P2P node is running.
    pub is_running: bool,
    /// The local PeerId (base58).
    pub peer_id: Option<String>,
    /// Number of connected peers.
    pub connected_peers: usize,
    /// Multiaddresses the node is listening on.
    pub listening_addresses: Vec<String>,
    /// Topics the node is subscribed to.
    pub subscribed_topics: Vec<String>,
    /// NAT traversal status (public, private, or unknown).
    pub nat_status: NatState,
    /// Addresses we are reachable at via circuit relay.
    pub relay_addresses: Vec<String>,
}

/// Events emitted by the P2P layer to the application.
#[derive(Debug, Clone)]
pub enum P2pEvent {
    CatalogSubscriber,
    ReviewNotification {
        session: crate::profile::scope::ProfileSession,
        recorded: crate::notifications::Recorded,
    },
    /// A new peer connected.
    PeerConnected {
        peer_id: String,
    },
    /// A peer disconnected.
    PeerDisconnected {
        peer_id: String,
    },
    /// Received a gossip message on a topic.
    GossipMessage {
        topic: String,
        message: SignedGossipMessage,
    },
    /// Network status changed.
    StatusChanged(NetworkStatus),
    /// NAT status changed (as determined by AutoNAT probing).
    NatStatusChanged(NatState),
    /// A relay reservation was accepted (we can be reached via relay).
    RelayReservation {
        relay_peer: String,
    },
    /// A relayed connection was upgraded to a direct connection via DCUtR.
    DirectConnectionUpgraded {
        peer_id: String,
    },
    /// A guardian-link exchange recorded a notification here: a guardian
    /// completed a link (the ward's side), a ward asked for approval (the
    /// guardian's side), or a guardian's answer arrived (the ward's side).
    /// The change is already recorded; this is what lets the app tell the
    /// profile's holder.
    GuardianNotified {
        /// The profile session the link was recorded under.
        session: crate::profile::scope::ProfileSession,
        notification: Option<Box<crate::notifications::Recorded>>,
        /// A guardian approval request changed here: a request arrived or
        /// settled, or an answer applied. Set whether or not a
        /// notification was recorded.
        approvals_changed: bool,
    },
    /// A guardian link being made heard from the other device here (a link
    /// request or a presence marker). `nudge` names a pending link whose
    /// learner said yes, for the adult's device to try again now.
    GuardianActivation {
        /// The profile session the exchange was recorded under.
        session: crate::profile::scope::ProfileSession,
        nudge: Option<String>,
    },
    /// A paired device's sync request changed these settings here. They are
    /// committed; this is what lets the app follow them as it follows a
    /// local write (push eligibility, the notification channel).
    SettingsSynced {
        /// The profile session the payload was applied under.
        session: crate::profile::scope::ProfileSession,
        keys: Vec<String>,
    },
    /// Another device accepted a pairing code made here.
    DevicePaired {
        session: crate::profile::scope::ProfileSession,
        device: super::device_sync::PairedDevice,
    },
}
