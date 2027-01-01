use std::collections::HashSet;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::LazyLock;

use alexandria_verify::json::{decode_untrusted, JsonLimits, UntrustedJsonError};
use alexandria_verify::qualification::QualificationPolicySet;
use ed25519_dalek::VerifyingKey;
use libp2p::PeerId;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;
use url::Url;

pub const NETWORK_PROFILE_SCHEMA_VERSION: u32 = 1;
pub const MAX_NETWORK_PROFILE_BYTES: usize = 64 * 1024;

/// Structural limits for a network profile document, checked before typed
/// decoding. A profile nests relays and their fallback addresses at most four
/// levels deep and carries short identifiers, keys, digests and origins.
pub const NETWORK_PROFILE_JSON_LIMITS: JsonLimits = JsonLimits {
    max_bytes: MAX_NETWORK_PROFILE_BYTES,
    max_depth: 8,
    max_array_len: 256,
    max_object_entries: 64,
    max_string_bytes: 4096,
};

const EMBEDDED_PREPROD_JSON: &[u8] = include_bytes!("../resources/networks/preprod.json");
const EMBEDDED_BOOTSTRAP_REGISTRY_JSON: &[u8] =
    include_bytes!("../resources/bootstrap_registry.json");
/// Exact canonical bytes of every reviewed subject qualification policy this
/// build ships. Each must match a digest in
/// `subject_qualification_policy_digests`, and every pinned digest must have
/// its document here. This demo build pins a narrowly scoped instructor policy.
const EMBEDDED_QUALIFICATION_POLICY_DOCUMENTS: &[&[u8]] = &[include_bytes!(
    "../resources/networks/demo-opinions-policy.json"
)];

// Temporary single-operator demo governance, explicitly accepted for this
// preprod build. Its exact public identity is pinned in preprod.json.
const EMBEDDED_GOVERNANCE_GENESIS: Option<&[u8]> = Some(include_bytes!(
    "../resources/networks/preprod-demo-genesis.json"
));

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct NetworkProfile {
    pub schema_version: u32,
    pub network_id: String,
    /// Domains authorised to appoint independent support contacts for this network.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub safety_organisation_domains: Vec<String>,
    pub profile_revision: u32,
    pub cardano_network: String,
    pub cardano_network_magic: u64,
    /// Ordered list of Cardano chain HTTP providers for this network, tried in
    /// order with automatic failover. Empty until the Release 1 profile
    /// revision populates a default endpoint; [`Self::validate_chain_providers`]
    /// enforces non-empty presence.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub chain_providers: Vec<ChainProviderProfile>,
    /// Public Cardano node-to-node (N2N) relays for direct transaction
    /// submission alongside the HTTP chain provider. Empty until populated by
    /// a profile revision.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cardano_relays: Vec<CardanoRelayProfile>,
    pub relays: Vec<RelayProfile>,
    pub receipt_issuer_keys: Vec<String>,
    pub stake_registry_founder_keys: Vec<NamedVerifyingKey>,
    pub signed_bootstrap_registry_identity: ResourceIdentity,
    pub subject_qualification_policy_digests: Vec<String>,
    /// `did:key` DIDs whose plugins are first-party (the built-ins' publisher).
    /// Read through [`crate::plugins::publisher::is_first_party`].
    pub first_party_plugin_publishers: Vec<String>,
    /// Web sources of built-in plugin screen files, tried in order after the
    /// device's own store and its peers. A file is fetched from
    /// `{origin}/{release tag}/{BLAKE3}`; see [`Self::release_file_urls`].
    #[serde(default)]
    pub release_file_origins: Vec<String>,
    #[serde(default)]
    pub default_governance_anchor: Option<GovernanceAnchorIdentity>,
    pub cloud_https_origin: Option<String>,
    pub cloud_service_id: Option<String>,
    /// The public verify page a share link points at: the link is this
    /// address, `#`, then the share file. Absent until the page can read
    /// share links; Share then offers the file only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verify_page_https_url: Option<String>,
    /// Play Integrity response keys from the Play Console. Absent until the
    /// developer downloads them; Android sessions then stay `local`.
    pub play_integrity_response_keys: Option<crate::sentinel::attestation::PlayIntegrityKeys>,
    pub governance_locator: Option<String>,
    pub committee_instance_id: Option<String>,
    pub committee_https_endpoints: Vec<String>,
    pub protocol_namespace: String,
    pub optional_governance_anchor_address: Option<String>,
    /// The deployed anchor sponsor (spec §11.3.1): the treasury script that
    /// pays credential-anchor fees. Absent until it is deployed; nodes then
    /// fund anchors from the issuer's wallet.
    #[serde(default)]
    pub anchor_sponsor: Option<AnchorSponsorProfile>,
}

/// Coordinates and parameters of the deployed `anchor_sponsor` validator.
/// The parameters repeat what was applied to the script so a node can build a
/// spend the script accepts; the script hash is what binds them.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct AnchorSponsorProfile {
    /// Blake2b-224 hash of the parameterised script, hex.
    pub script_hash: String,
    /// The script's enterprise address, bech32.
    pub address: String,
    /// The CIP-33 reference-script UTxO, `<tx_hash>#<index>`.
    pub reference_input: String,
    /// Most lovelace one sponsored transaction may spend on its fee.
    pub fee_cap_lovelace: u64,
    /// Rate-limit window per sponsor UTxO, POSIX milliseconds.
    pub window_ms: u64,
    /// Widest validity interval the script accepts, POSIX milliseconds.
    pub max_validity_ms: u64,
    /// This network's Shelley-era slot clock: `posix_seconds = slot +
    /// slot_offset_secs`. The script sees POSIX time and the ledger slots,
    /// so a sponsored spend's datum is computed through this.
    pub slot_offset_secs: u64,
}

impl AnchorSponsorProfile {
    /// POSIX milliseconds at the start of `slot`.
    pub fn slot_to_posix_ms(&self, slot: u64) -> u64 {
        (slot + self.slot_offset_secs) * 1000
    }

    /// The reference input as `(tx_hash, index)`.
    pub fn reference(&self) -> Option<(&str, u64)> {
        let (hash, index) = self.reference_input.split_once('#')?;
        Some((hash, index.parse().ok()?))
    }

    fn validate(&self) -> Result<(), NetworkProfileError> {
        let hex_of = |value: &str, bytes: usize| {
            value.len() == bytes * 2 && value.bytes().all(|b| b.is_ascii_hexdigit())
        };
        if !hex_of(&self.script_hash, 28) {
            return invalid("anchor_sponsor.script_hash must be 28 bytes of hex");
        }
        if !self.address.starts_with("addr") {
            return invalid("anchor_sponsor.address must be a bech32 Shelley address");
        }
        match self.reference() {
            Some((hash, _)) if hex_of(hash, 32) => {}
            _ => return invalid("anchor_sponsor.reference_input must be <tx_hash>#<index>"),
        }
        if self.fee_cap_lovelace == 0 || self.max_validity_ms == 0 || self.slot_offset_secs == 0 {
            return invalid(
                "anchor_sponsor fee cap, validity width and slot offset must be positive",
            );
        }
        // The script's rate limit holds only when a spender cannot back-date
        // the interval past a whole window.
        if self.window_ms <= self.max_validity_ms {
            return invalid("anchor_sponsor.window_ms must exceed max_validity_ms");
        }
        Ok(())
    }
}

/// A Cardano chain HTTP provider entry in a network profile.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ChainProviderProfile {
    /// Public HTTPS base URL of the provider, without a trailing `/`.
    pub base_url: String,
    /// Wire protocol served by this endpoint.
    pub kind: ChainProviderKind,
}

/// Wire protocol spoken by a [`ChainProviderProfile`].
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum ChainProviderKind {
    /// Cardano HTTP REST API shape (e.g. Dolos minibf).
    CardanoHttp,
}

/// A Cardano node-to-node (N2N) relay endpoint in a network profile.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(deny_unknown_fields)]
pub struct CardanoRelayProfile {
    /// Lowercase DNS hostname or public IP literal.
    pub host: String,
    /// TCP port serving the Ouroboros node-to-node protocol.
    pub port: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct RelayProfile {
    pub peer_id: String,
    pub dns_name: String,
    pub port: u16,
    pub fallback_ips: Vec<IpAddr>,
    /// The transports the relay serves: at least one, none repeated, `tcp`
    /// always among them. Bootstrap dials QUIC only to relays that list it.
    pub transports: Vec<RelayTransport>,
    pub registry_https_origin: String,
}

impl RelayProfile {
    /// Whether the relay serves `transport`.
    pub fn serves(&self, transport: RelayTransport) -> bool {
        self.transports.contains(&transport)
    }
}

/// A transport a relay in the profile serves.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum RelayTransport {
    Tcp,
    Quic,
}

impl std::fmt::Display for RelayTransport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            RelayTransport::Tcp => "tcp",
            RelayTransport::Quic => "quic",
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct NamedVerifyingKey {
    pub id: String,
    pub public_key_hex: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ResourceIdentity {
    pub schema_version: u32,
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct GovernanceAnchorIdentity {
    pub dao_id: String,
    pub envelope_blake3: String,
}

#[derive(Debug, Error)]
pub enum NetworkProfileError {
    #[error("network profile exceeds {MAX_NETWORK_PROFILE_BYTES} bytes")]
    TooLarge,
    #[error("invalid network profile JSON: {0}")]
    InvalidJson(UntrustedJsonError),
    #[error("network profile could not be encoded: {0}")]
    Encoding(#[from] serde_json::Error),
    #[error("unsupported network profile schema version: {0}")]
    UnsupportedSchema(u32),
    #[error("invalid network profile: {0}")]
    Invalid(String),
    #[error("embedded bootstrap registry digest does not match the network profile")]
    BootstrapRegistryMismatch,
    #[error("subject qualification policies are invalid: {0}")]
    QualificationPolicy(String),
    #[error("bundled governance trust anchor is invalid: {0}")]
    GovernanceAnchor(String),
}

static EMBEDDED_PREPROD: LazyLock<Result<NetworkProfile, NetworkProfileError>> =
    LazyLock::new(|| NetworkProfile::parse(EMBEDDED_PREPROD_JSON));

static EMBEDDED_QUALIFICATION_POLICIES: LazyLock<
    Result<QualificationPolicySet, NetworkProfileError>,
> = LazyLock::new(|| {
    embedded_preprod()
        .map_err(|error| NetworkProfileError::Invalid(error.to_string()))?
        .qualification_policies(EMBEDDED_QUALIFICATION_POLICY_DOCUMENTS)
});

/// The pinned subject qualification policies for the embedded network. App
/// setup validates this set before any profile opens, so privilege checks
/// never fall back to an empty or partial set after an error.
pub fn embedded_qualification_policies(
) -> Result<&'static QualificationPolicySet, &'static NetworkProfileError> {
    EMBEDDED_QUALIFICATION_POLICIES.as_ref()
}

pub fn embedded_preprod() -> Result<&'static NetworkProfile, &'static NetworkProfileError> {
    EMBEDDED_PREPROD.as_ref()
}

impl NetworkProfile {
    pub fn parse(bytes: &[u8]) -> Result<Self, NetworkProfileError> {
        let profile: Self =
            decode_untrusted(bytes, &NETWORK_PROFILE_JSON_LIMITS).map_err(|error| match error {
                UntrustedJsonError::TooLarge { .. } => NetworkProfileError::TooLarge,
                other => NetworkProfileError::InvalidJson(other),
            })?;
        profile.validate()?;
        Ok(profile)
    }

    pub fn validate(&self) -> Result<(), NetworkProfileError> {
        if self.schema_version != NETWORK_PROFILE_SCHEMA_VERSION {
            return Err(NetworkProfileError::UnsupportedSchema(self.schema_version));
        }
        let mut seen_domains = std::collections::HashSet::new();
        for domain in &self.safety_organisation_domains {
            if alexandria_verify::org::normalise_domain(domain)
                .as_ref()
                .ok()
                != Some(domain)
                || !seen_domains.insert(domain)
            {
                return Err(NetworkProfileError::Invalid(
                    "invalid or duplicate safety organisation domain".into(),
                ));
            }
        }
        validate_identifier("network_id", &self.network_id)?;
        if self.profile_revision == 0 {
            return invalid("profile_revision must be greater than zero");
        }
        validate_identifier("cardano_network", &self.cardano_network)?;
        validate_chain_provider_entries(&self.chain_providers)?;
        validate_cardano_relay_entries(&self.cardano_relays)?;
        if self.relays.is_empty() {
            return invalid("at least one relay is required");
        }
        let expected_namespace = format!("/alexandria/{}", self.network_id);
        if self.protocol_namespace != expected_namespace {
            return invalid(format!("protocol_namespace must be {expected_namespace:?}"));
        }

        let mut relay_ids = HashSet::new();
        let mut relay_hosts = HashSet::new();
        for relay in &self.relays {
            relay
                .peer_id
                .parse::<PeerId>()
                .map_err(|e| NetworkProfileError::Invalid(format!("invalid relay peer_id: {e}")))?;
            if !relay_ids.insert(relay.peer_id.as_str()) {
                return invalid(format!("duplicate relay peer_id: {}", relay.peer_id));
            }
            validate_dns_name(&relay.dns_name)?;
            if !relay_hosts.insert(relay.dns_name.as_str()) {
                return invalid(format!("duplicate relay dns_name: {}", relay.dns_name));
            }
            if relay.port == 0 {
                return invalid(format!("relay {} has port zero", relay.dns_name));
            }
            if relay.fallback_ips.is_empty() {
                return invalid(format!(
                    "relay {} requires at least one public fallback IP",
                    relay.dns_name
                ));
            }
            for ip in &relay.fallback_ips {
                if !is_public_ip(ip) {
                    return invalid(format!(
                        "relay {} has non-public fallback IP {ip}",
                        relay.dns_name
                    ));
                }
            }
            validate_relay_transports(&relay.dns_name, &relay.transports)?;
            validate_https_origin(&relay.registry_https_origin)?;
        }

        if self.receipt_issuer_keys.is_empty() {
            return invalid("at least one receipt issuer key is required");
        }
        let mut receipt_issuers = HashSet::new();
        for issuer in &self.receipt_issuer_keys {
            issuer.parse::<PeerId>().map_err(|e| {
                NetworkProfileError::Invalid(format!("invalid receipt issuer key: {e}"))
            })?;
            if !receipt_issuers.insert(issuer.as_str()) {
                return invalid(format!("duplicate receipt issuer key: {issuer}"));
            }
            if !relay_ids.contains(issuer.as_str()) {
                return invalid(format!(
                    "receipt issuer key {issuer} is not a configured relay"
                ));
            }
        }

        if self.stake_registry_founder_keys.is_empty() {
            return invalid("at least one stake-registry founder key is required");
        }
        let mut founder_ids = HashSet::new();
        let mut founder_keys = HashSet::new();
        for key in &self.stake_registry_founder_keys {
            validate_identifier("stake registry founder id", &key.id)?;
            if !founder_ids.insert(key.id.as_str()) {
                return invalid(format!("duplicate stake-registry founder id: {}", key.id));
            }
            let bytes = decode_32_byte_hex("stake-registry founder key", &key.public_key_hex)?;
            VerifyingKey::from_bytes(&bytes).map_err(|e| {
                NetworkProfileError::Invalid(format!(
                    "invalid stake-registry founder key {}: {e}",
                    key.id
                ))
            })?;
            if !founder_keys.insert(key.public_key_hex.as_str()) {
                return invalid("duplicate stake-registry founder public key");
            }
        }

        if self.signed_bootstrap_registry_identity.schema_version == 0 {
            return invalid("bootstrap registry schema_version must be greater than zero");
        }
        decode_32_byte_hex(
            "bootstrap registry SHA-256",
            &self.signed_bootstrap_registry_identity.sha256,
        )?;
        validate_unique_digests(
            "subject qualification policy digest",
            &self.subject_qualification_policy_digests,
        )?;
        if self.first_party_plugin_publishers.is_empty() {
            return invalid("at least one first-party plugin publisher is required");
        }
        let mut publishers = HashSet::new();
        for publisher in &self.first_party_plugin_publishers {
            alexandria_verify::did::parse_short_did(publisher).map_err(|e| {
                NetworkProfileError::Invalid(format!(
                    "invalid first-party plugin publisher {publisher}: {e}"
                ))
            })?;
            if !publishers.insert(publisher.as_str()) {
                return invalid(format!(
                    "duplicate first-party plugin publisher: {publisher}"
                ));
            }
        }
        let mut origins = HashSet::new();
        for origin in &self.release_file_origins {
            validate_https_page(origin)?;
            if origin.ends_with('/') {
                return invalid(format!(
                    "release file origin must not end with '/': {origin}"
                ));
            }
            if !origins.insert(origin.as_str()) {
                return invalid(format!("duplicate release file origin: {origin}"));
            }
        }
        if let Some(anchor) = &self.default_governance_anchor {
            decode_32_byte_hex("default governance DAO id", &anchor.dao_id)?;
            decode_32_byte_hex(
                "default governance envelope BLAKE3",
                &anchor.envelope_blake3,
            )?;
        }

        match (&self.cloud_https_origin, &self.cloud_service_id) {
            (None, None) => {}
            (Some(origin), Some(service_id)) => {
                validate_https_origin(origin)?;
                validate_identifier("cloud_service_id", service_id)?;
            }
            _ => return invalid("cloud_https_origin and cloud_service_id must be set together"),
        }

        if let Some(page) = &self.verify_page_https_url {
            validate_https_page(page)?;
        }

        if let Some(keys) = &self.play_integrity_response_keys {
            use base64::Engine as _;
            let dec = base64::engine::general_purpose::STANDARD
                .decode(keys.decryption_key_b64.trim())
                .map_err(|_| {
                    NetworkProfileError::Invalid(
                        "play_integrity_response_keys.decryption_key_b64 is not base64".into(),
                    )
                })?;
            if dec.len() != 32 {
                return invalid(
                    "play_integrity_response_keys.decryption_key_b64 must decode to 32 bytes",
                );
            }
            let ver = base64::engine::general_purpose::STANDARD
                .decode(keys.verification_key_b64.trim())
                .map_err(|_| {
                    NetworkProfileError::Invalid(
                        "play_integrity_response_keys.verification_key_b64 is not base64".into(),
                    )
                })?;
            use p256::pkcs8::DecodePublicKey as _;
            if p256::ecdsa::VerifyingKey::from_public_key_der(&ver).is_err() {
                return invalid(
                    "play_integrity_response_keys.verification_key_b64 is not a P-256 SPKI key",
                );
            }
        }

        match (
            &self.governance_locator,
            &self.committee_instance_id,
            self.committee_https_endpoints.is_empty(),
        ) {
            (None, None, true) => {
                if self.optional_governance_anchor_address.is_some() {
                    return invalid(
                        "optional_governance_anchor_address requires governance to be enabled",
                    );
                }
            }
            (Some(locator), Some(instance_id), false) => {
                reject_blank("governance_locator", locator)?;
                validate_identifier("committee_instance_id", instance_id)?;
                for endpoint in &self.committee_https_endpoints {
                    validate_https_origin(endpoint)?;
                }
                if let Some(address) = &self.optional_governance_anchor_address {
                    reject_blank("optional_governance_anchor_address", address)?;
                }
            }
            _ => {
                return invalid(
                    "governance_locator, committee_instance_id and committee_https_endpoints must be enabled together",
                )
            }
        }

        if let Some(sponsor) = &self.anchor_sponsor {
            sponsor.validate()?;
        }

        reject_placeholders(self)?;
        Ok(())
    }

    /// Require that this profile lists at least one valid chain provider.
    /// Kept separate from [`Self::validate`] until the bundled preprod profile
    /// ships its default provider list in the Release 1 profile revision.
    pub fn validate_chain_providers(&self) -> Result<(), NetworkProfileError> {
        if self.chain_providers.is_empty() {
            return invalid("at least one chain provider is required");
        }
        validate_chain_provider_entries(&self.chain_providers)
    }

    /// Where to download the file with BLAKE3 `blake3` of the release
    /// tagged `release_tag`, one address per origin, in profile order.
    pub fn release_file_urls(&self, release_tag: &str, blake3: &str) -> Vec<String> {
        self.release_file_origins
            .iter()
            .map(|origin| format!("{origin}/{release_tag}/{blake3}"))
            .collect()
    }

    pub fn verify_embedded_resources(&self) -> Result<(), NetworkProfileError> {
        let actual = hex::encode(Sha256::digest(EMBEDDED_BOOTSTRAP_REGISTRY_JSON));
        if actual != self.signed_bootstrap_registry_identity.sha256 {
            return Err(NetworkProfileError::BootstrapRegistryMismatch);
        }
        self.qualification_policies(EMBEDDED_QUALIFICATION_POLICY_DOCUMENTS)?;
        self.governance_genesis(EMBEDDED_GOVERNANCE_GENESIS)?;
        Ok(())
    }

    pub(crate) fn embedded_governance_genesis(
        &self,
    ) -> Result<Option<&'static [u8]>, NetworkProfileError> {
        self.governance_genesis(EMBEDDED_GOVERNANCE_GENESIS)
    }

    /// Verify the release document against both its exact bytes and network
    /// scope. A configured-but-missing anchor is an error, never a manual-flow
    /// fallback. No content is fetched and no keys are generated here.
    pub(crate) fn governance_genesis<'a>(
        &self,
        document: Option<&'a [u8]>,
    ) -> Result<Option<&'a [u8]>, NetworkProfileError> {
        let fail = |message: &str| NetworkProfileError::GovernanceAnchor(message.into());
        let (identity, bytes) = match (&self.default_governance_anchor, document) {
            (None, None) => return Ok(None),
            (Some(identity), Some(bytes)) => (identity, bytes),
            _ => {
                return Err(fail(
                    "the network identity and bundled document must be supplied together",
                ))
            }
        };
        if blake3::hash(bytes).to_hex().as_str() != identity.envelope_blake3 {
            return Err(fail("envelope digest does not match the network profile"));
        }
        let (envelope, _) = crate::domain::governance_certificate::decode_and_verify_genesis(
            bytes,
            Some(&identity.dao_id),
        )
        .map_err(|error| NetworkProfileError::GovernanceAnchor(error.to_string()))?;
        if envelope.core.scope.scope_type != "network"
            || envelope.core.scope.scope_id != self.network_id
        {
            return Err(fail("default genesis must govern this exact network"));
        }
        Ok(Some(bytes))
    }

    /// Derive every libp2p and iroh wire protocol identifier scoped under this
    /// profile's validated `protocol_namespace`.
    pub fn wire_protocols(&self) -> crate::p2p::protocols::WireProtocols {
        crate::p2p::protocols::WireProtocols::for_namespace(&self.protocol_namespace)
            .expect("validated network profile carries a valid protocol_namespace")
    }

    /// Build the policy set from exact policy documents. Every pinned digest
    /// must be supplied exactly once and nothing unpinned is accepted.
    pub fn qualification_policies(
        &self,
        documents: &[&[u8]],
    ) -> Result<QualificationPolicySet, NetworkProfileError> {
        QualificationPolicySet::from_pinned(
            documents,
            &self.subject_qualification_policy_digests,
            &self.network_id,
        )
        .map_err(|error| NetworkProfileError::QualificationPolicy(error.to_string()))
    }
}

fn invalid<T>(message: impl Into<String>) -> Result<T, NetworkProfileError> {
    Err(NetworkProfileError::Invalid(message.into()))
}

fn reject_blank(field: &str, value: &str) -> Result<(), NetworkProfileError> {
    if value.trim().is_empty() {
        return invalid(format!("{field} must not be blank"));
    }
    Ok(())
}

fn validate_identifier(field: &str, value: &str) -> Result<(), NetworkProfileError> {
    reject_blank(field, value)?;
    if value.len() > 64
        || !value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
    {
        return invalid(format!(
            "{field} must contain only lowercase ASCII letters, digits, '-' or '_'"
        ));
    }
    Ok(())
}

/// A relay's `transports`: at least one, none repeated, and `tcp` among
/// them, since circuit addresses and the PROXY protocol path are TCP only.
/// Unknown values never get here: the decoder refuses them.
fn validate_relay_transports(
    dns_name: &str,
    transports: &[RelayTransport],
) -> Result<(), NetworkProfileError> {
    if transports.is_empty() {
        return invalid(format!("relay {dns_name} must list at least one transport"));
    }
    let mut seen = HashSet::new();
    for transport in transports {
        if !seen.insert(transport) {
            return invalid(format!(
                "relay {dns_name} lists transport {transport} more than once"
            ));
        }
    }
    if !transports.contains(&RelayTransport::Tcp) {
        return invalid(format!(
            "relay {dns_name} must list tcp among its transports"
        ));
    }
    Ok(())
}

fn validate_chain_provider_entries(
    providers: &[ChainProviderProfile],
) -> Result<(), NetworkProfileError> {
    let mut seen = HashSet::new();
    for provider in providers {
        validate_https_page(&provider.base_url)?;
        if provider.base_url.ends_with('/') {
            return invalid(format!(
                "chain provider base_url must not end with '/': {}",
                provider.base_url
            ));
        }
        if !seen.insert(provider.base_url.as_str()) {
            return invalid(format!(
                "duplicate chain provider base_url: {}",
                provider.base_url
            ));
        }
    }
    Ok(())
}

fn validate_cardano_relay_entries(
    relays: &[CardanoRelayProfile],
) -> Result<(), NetworkProfileError> {
    let mut seen = HashSet::new();
    for relay in relays {
        validate_cardano_relay_host(&relay.host)?;
        if relay.port == 0 {
            return invalid(format!("cardano relay {} has port zero", relay.host));
        }
        if !seen.insert((relay.host.as_str(), relay.port)) {
            return invalid(format!(
                "duplicate cardano relay endpoint: {}:{}",
                relay.host, relay.port
            ));
        }
    }
    Ok(())
}

fn validate_cardano_relay_host(value: &str) -> Result<(), NetworkProfileError> {
    reject_blank("cardano relay host", value)?;
    if let Ok(ip) = value.parse::<IpAddr>() {
        if !is_public_ip(&ip) {
            return invalid(format!("cardano relay has non-public IP: {value}"));
        }
        return Ok(());
    }
    if !value.contains('.')
        || value
            .rsplit('.')
            .next()
            .is_some_and(|tld| tld.bytes().all(|b| b.is_ascii_digit()))
    {
        return invalid(format!("invalid cardano relay host: {value}"));
    }
    validate_dns_name_for("cardano relay host", value)
}

fn validate_dns_name(value: &str) -> Result<(), NetworkProfileError> {
    validate_dns_name_for("relay dns_name", value)
}

fn validate_dns_name_for(field: &str, value: &str) -> Result<(), NetworkProfileError> {
    reject_blank(field, value)?;
    if value.len() > 253
        || value.starts_with('.')
        || value.ends_with('.')
        || value.split('.').any(|label| {
            label.is_empty()
                || label.len() > 63
                || label.starts_with('-')
                || label.ends_with('-')
                || !label
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
    {
        return invalid(format!("invalid {field}: {value}"));
    }
    Ok(())
}

fn validate_https_origin(value: &str) -> Result<(), NetworkProfileError> {
    let url = public_https_url("origin", value)?;
    if !matches!(url.path(), "" | "/") {
        return invalid(format!("invalid public HTTPS origin: {value}"));
    }
    Ok(())
}

/// A public HTTPS page address that a `#` fragment can be appended to: an
/// origin, optionally with a path.
fn validate_https_page(value: &str) -> Result<(), NetworkProfileError> {
    public_https_url("page", value).map(drop)
}

/// `value` parsed as an `https` URL with a host and no credentials, query or
/// fragment.
fn public_https_url(what: &str, value: &str) -> Result<Url, NetworkProfileError> {
    let url = Url::parse(value)
        .map_err(|e| NetworkProfileError::Invalid(format!("invalid HTTPS {what}: {e}")))?;
    if url.scheme() != "https"
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return invalid(format!("invalid public HTTPS {what}: {value}"));
    }
    Ok(url)
}

fn decode_32_byte_hex(field: &str, value: &str) -> Result<[u8; 32], NetworkProfileError> {
    let decoded = hex::decode(value)
        .map_err(|e| NetworkProfileError::Invalid(format!("invalid {field}: {e}")))?;
    decoded
        .try_into()
        .map_err(|_| NetworkProfileError::Invalid(format!("{field} must be 32 bytes")))
}

fn validate_unique_digests(field: &str, values: &[String]) -> Result<(), NetworkProfileError> {
    let mut unique = HashSet::new();
    for value in values {
        decode_32_byte_hex(field, value)?;
        if !unique.insert(value.as_str()) {
            return invalid(format!("duplicate {field}: {value}"));
        }
    }
    Ok(())
}

fn is_public_ip(ip: &IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => is_public_ipv4(*ip),
        IpAddr::V6(ip) => is_public_ipv6(*ip),
    }
}

fn is_public_ipv4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    !(ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_multicast()
        || ip.is_broadcast()
        || ip.is_unspecified()
        || a == 0
        || (a == 100 && (64..=127).contains(&b))
        || (a == 192 && b == 0 && c == 0)
        || (a == 192 && b == 0 && c == 2)
        || (a == 198 && (b == 18 || b == 19))
        || (a == 198 && b == 51 && c == 100)
        || (a == 203 && b == 0 && c == 113)
        || a >= 240)
}

fn is_public_ipv6(ip: Ipv6Addr) -> bool {
    let segments = ip.segments();
    if let Some(mapped) = ip.to_ipv4_mapped() {
        return is_public_ipv4(mapped);
    }
    !(ip.is_loopback()
        || ip.is_multicast()
        || ip.is_unspecified()
        || (segments[0] & 0xffc0) == 0xfe80
        || (segments[0] & 0xfe00) == 0xfc00
        || (segments[0] == 0x2001 && segments[1] == 0x0db8)
        || (segments[0] == 0x0100 && segments[1..].iter().all(|segment| *segment == 0)))
}

fn reject_placeholders(profile: &NetworkProfile) -> Result<(), NetworkProfileError> {
    let value = serde_json::to_value(profile)?;
    fn visit(value: &serde_json::Value) -> Option<&str> {
        match value {
            serde_json::Value::String(text) => {
                let upper = text.to_ascii_uppercase();
                ["PLACEHOLDER", "CHANGEME", "REPLACE_ME", "TODO"]
                    .iter()
                    .any(|marker| upper.contains(marker))
                    .then_some(text.as_str())
            }
            serde_json::Value::Array(values) => values.iter().find_map(visit),
            serde_json::Value::Object(values) => values.values().find_map(visit),
            _ => None,
        }
    }
    if let Some(value) = visit(&value) {
        return invalid(format!("unresolved placeholder value: {value}"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn valid_profile() -> NetworkProfile {
        NetworkProfile::parse(EMBEDDED_PREPROD_JSON).unwrap()
    }

    #[test]
    fn default_genesis_requires_exact_document_dao_and_network() {
        let profile = valid_profile();
        let bytes = profile.embedded_governance_genesis().unwrap().unwrap();
        assert!(profile.governance_genesis(None).is_err());
        let mut unconfigured = profile.clone();
        unconfigured.default_governance_anchor = None;
        assert!(unconfigured.governance_genesis(Some(bytes)).is_err());
        assert!(unconfigured.governance_genesis(None).unwrap().is_none());
        let mut changed = bytes.to_vec();
        changed.push(b' ');
        assert!(profile.governance_genesis(Some(&changed)).is_err());
        let mut wrong_dao = profile.clone();
        wrong_dao.default_governance_anchor.as_mut().unwrap().dao_id = "ab".repeat(32);
        assert!(wrong_dao.governance_genesis(Some(bytes)).is_err());
        let mut wrong_network = profile.clone();
        wrong_network.network_id = "other-network".into();
        assert!(wrong_network.governance_genesis(Some(bytes)).is_err());
        // A matching digest is insufficient: cryptographic proofs still verify.
        let mut envelope: crate::domain::governance_certificate::FoundingGenesisEnvelope =
            serde_json::from_slice(bytes).unwrap();
        envelope.acceptances[0].governance_signature_hex = "00".repeat(64);
        let corrupted = serde_json_canonicalizer::to_vec(&envelope).unwrap();
        let mut bad_signature = profile.clone();
        bad_signature
            .default_governance_anchor
            .as_mut()
            .unwrap()
            .envelope_blake3 = blake3::hash(&corrupted).to_hex().to_string();
        assert!(bad_signature.governance_genesis(Some(&corrupted)).is_err());
    }

    #[test]
    fn embedded_preprod_profile_and_resource_identity_are_valid() {
        let profile = embedded_preprod().unwrap();
        profile.verify_embedded_resources().unwrap();
        assert_eq!(profile.network_id, "preprod");
        assert_eq!(profile.protocol_namespace, "/alexandria/preprod");
        assert!(profile.cloud_https_origin.is_none());
        assert!(profile.committee_instance_id.is_none());
    }

    #[test]
    fn first_party_publishers_must_be_unique_did_keys() {
        let profile = valid_profile();
        assert!(!profile.first_party_plugin_publishers.is_empty());

        let mut empty = profile.clone();
        empty.first_party_plugin_publishers.clear();
        assert!(empty.validate().is_err());

        let mut malformed = profile.clone();
        malformed.first_party_plugin_publishers = vec!["did:web:example.com".into()];
        assert!(malformed.validate().is_err());

        let mut duplicated = profile.clone();
        let publisher = duplicated.first_party_plugin_publishers[0].clone();
        duplicated.first_party_plugin_publishers.push(publisher);
        assert!(duplicated.validate().is_err());
    }

    #[test]
    fn release_file_origins_are_unique_public_https_addresses() {
        let profile = valid_profile();
        assert!(!profile.release_file_origins.is_empty());
        let origin = profile.release_file_origins[0].clone();
        assert!(origin.starts_with("https://"));
        assert_eq!(
            profile.release_file_urls("v1.2.3", "ab12"),
            vec![format!("{origin}/v1.2.3/ab12")]
        );

        for bad in [
            "http://example.com/files",
            "https://example.com/files/",
            "https://example.com/files?x=1",
            "https://user@example.com/files",
            "not a url",
        ] {
            let mut profile = valid_profile();
            profile.release_file_origins = vec![bad.into()];
            assert!(profile.validate().is_err(), "{bad} was accepted");
        }

        let mut duplicated = valid_profile();
        duplicated.release_file_origins.push(origin);
        assert!(duplicated.validate().is_err());

        let mut none = valid_profile();
        none.release_file_origins.clear();
        none.validate().unwrap();
    }

    #[test]
    fn embedded_qualification_policies_are_complete_and_pinned_digests_need_documents() {
        let set = embedded_qualification_policies().unwrap();
        assert_eq!(set.network_id(), "preprod");
        assert_eq!(set.policies().len(), 1);

        let mut profile = valid_profile();
        profile.subject_qualification_policy_digests = vec!["ab".repeat(32)];
        assert!(matches!(
            profile.qualification_policies(&[]),
            Err(NetworkProfileError::QualificationPolicy(_))
        ));
        assert!(matches!(
            profile.verify_embedded_resources(),
            Err(NetworkProfileError::QualificationPolicy(_))
        ));
    }

    #[test]
    fn malformed_and_oversized_profiles_fail_closed() {
        assert!(matches!(
            NetworkProfile::parse(b"{"),
            Err(NetworkProfileError::InvalidJson(_))
        ));
        assert!(matches!(
            NetworkProfile::parse(&vec![b' '; MAX_NETWORK_PROFILE_BYTES + 1]),
            Err(NetworkProfileError::TooLarge)
        ));
    }

    #[test]
    fn unknown_fields_are_rejected() {
        let mut value: serde_json::Value = serde_json::from_slice(EMBEDDED_PREPROD_JSON).unwrap();
        value["api_secret"] = serde_json::json!("must never be accepted");
        assert!(matches!(
            NetworkProfile::parse(&serde_json::to_vec(&value).unwrap()),
            Err(NetworkProfileError::InvalidJson(_))
        ));
    }

    #[test]
    fn duplicate_fields_are_rejected() {
        let bytes = EMBEDDED_PREPROD_JSON;
        let end = bytes.iter().rposition(|byte| *byte == b'}').unwrap();
        let mut duplicated = bytes[..end].to_vec();
        duplicated.extend_from_slice(b",\n  \"network_id\": \"other\"\n}");
        assert!(matches!(
            NetworkProfile::parse(&duplicated),
            Err(NetworkProfileError::InvalidJson(UntrustedJsonError::DuplicateKey(key)))
                if key == "network_id"
        ));
    }

    #[test]
    fn structural_limits_are_checked_before_typed_decoding() {
        let max = MAX_NETWORK_PROFILE_BYTES;
        let mut exact = EMBEDDED_PREPROD_JSON.to_vec();
        exact.resize(max, b' ');
        assert!(NetworkProfile::parse(&exact).is_ok());
        exact.push(b' ');
        assert!(matches!(
            NetworkProfile::parse(&exact),
            Err(NetworkProfileError::TooLarge)
        ));

        let with_member = |member: &str| {
            let rest = std::str::from_utf8(EMBEDDED_PREPROD_JSON)
                .unwrap()
                .trim_start()
                .strip_prefix('{')
                .unwrap();
            format!("{{{member},{rest}").into_bytes()
        };
        let depth = NETWORK_PROFILE_JSON_LIMITS.max_depth;
        assert!(matches!(
            NetworkProfile::parse(&with_member(&format!(
                "\"extra\":{}{}",
                "[".repeat(depth),
                "]".repeat(depth)
            ))),
            Err(NetworkProfileError::InvalidJson(UntrustedJsonError::TooDeep { max })) if max == depth
        ));
        assert!(matches!(
            NetworkProfile::parse(&with_member("\"extra\":9007199254740992")),
            Err(NetworkProfileError::InvalidJson(
                UntrustedJsonError::UnsafeNumber(_)
            ))
        ));
    }

    #[test]
    fn plaintext_registry_origin_is_rejected() {
        let mut profile = valid_profile();
        profile.relays[0].registry_https_origin = "http://relay.example".into();
        assert!(profile.validate().is_err());
    }

    #[test]
    fn private_fallback_ip_is_rejected() {
        let mut profile = valid_profile();
        profile.relays[0].fallback_ips = vec!["127.0.0.1".parse().unwrap()];
        assert!(profile.validate().is_err());
    }

    #[test]
    fn receipt_issuer_must_be_a_configured_relay() {
        let mut profile = valid_profile();
        profile.receipt_issuer_keys[0] =
            "12D3KooWDpJ7As7BWAwRMfu1VU2WCqNjvq387JEYKDBj4kx6nXTN".into();
        assert!(profile.validate().is_err());
    }

    #[test]
    fn play_integrity_keys_are_validated_when_present() {
        use crate::sentinel::attestation::PlayIntegrityKeys;
        let mut profile = valid_profile();
        assert!(profile.play_integrity_response_keys.is_none());
        profile.play_integrity_response_keys = Some(PlayIntegrityKeys {
            decryption_key_b64: "not base64!".into(),
            verification_key_b64: "AA==".into(),
        });
        assert!(profile.validate().is_err());
        profile.play_integrity_response_keys = Some(PlayIntegrityKeys {
            decryption_key_b64: "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=".into(),
            verification_key_b64: "AA==".into(),
        });
        assert!(profile.validate().is_err());
        // A real P-256 SPKI key and a 32-byte secret validate.
        use p256::pkcs8::EncodePublicKey as _;
        let vk = p256::ecdsa::SigningKey::from_slice(&[7u8; 32]).unwrap();
        use base64::Engine as _;
        profile.play_integrity_response_keys = Some(PlayIntegrityKeys {
            decryption_key_b64: base64::engine::general_purpose::STANDARD.encode([1u8; 32]),
            verification_key_b64: base64::engine::general_purpose::STANDARD
                .encode(vk.verifying_key().to_public_key_der().unwrap().as_bytes()),
        });
        assert!(profile.validate().is_ok());
    }

    #[test]
    fn optional_service_fields_must_be_enabled_together() {
        let mut profile = valid_profile();
        profile.cloud_https_origin = Some("https://cloud.example".into());
        assert!(profile.validate().is_err());

        let mut profile = valid_profile();
        profile.committee_instance_id = Some("committee-a".into());
        assert!(profile.validate().is_err());
    }

    #[test]
    fn the_verify_page_is_an_https_address_a_fragment_can_follow() {
        assert!(valid_profile().verify_page_https_url.is_none());
        for good in ["https://verify.example", "https://verify.example/check"] {
            let mut profile = valid_profile();
            profile.verify_page_https_url = Some(good.into());
            assert!(profile.validate().is_ok(), "{good}");
        }
        for bad in [
            "http://verify.example/check",
            "https://verify.example/check#v1.",
            "https://verify.example/check#",
            "https://verify.example/check?share=1",
            "https://user@verify.example/check",
            "verify.example/check",
        ] {
            let mut profile = valid_profile();
            profile.verify_page_https_url = Some(bad.into());
            assert!(profile.validate().is_err(), "{bad}");
        }
    }

    #[test]
    fn protocol_namespace_is_bound_to_network_identity() {
        let mut profile = valid_profile();
        profile.network_id = "other-network".into();
        assert!(profile.validate().is_err());
        profile.protocol_namespace = "/alexandria/other-network".into();
        assert!(profile.validate().is_ok());
    }

    #[test]
    fn unresolved_placeholder_is_rejected() {
        let mut profile = valid_profile();
        profile.cloud_https_origin = Some("https://placeholder.example".into());
        profile.cloud_service_id = Some("cloud-a".into());
        assert!(profile.validate().is_err());
    }

    /// The embedded profile with the first relay's `transports` replaced by
    /// `value` (or removed when `None`), parsed.
    fn parse_with_transports(
        value: Option<serde_json::Value>,
    ) -> Result<NetworkProfile, NetworkProfileError> {
        let mut doc: serde_json::Value = serde_json::from_slice(EMBEDDED_PREPROD_JSON).unwrap();
        let relay = doc["relays"][0].as_object_mut().unwrap();
        match value {
            Some(value) => relay.insert("transports".into(), value),
            None => relay.remove("transports"),
        };
        NetworkProfile::parse(&serde_json::to_vec(&doc).unwrap())
    }

    #[test]
    fn embedded_relays_list_tcp() {
        let profile = valid_profile();
        for relay in &profile.relays {
            assert!(
                relay.serves(RelayTransport::Tcp),
                "relay {} does not list tcp",
                relay.dns_name
            );
        }
    }

    #[test]
    fn relay_transports_accept_tcp_alone_or_with_quic() {
        for good in [
            json!(["tcp"]),
            json!(["tcp", "quic"]),
            json!(["quic", "tcp"]),
        ] {
            let profile = parse_with_transports(Some(good.clone()))
                .unwrap_or_else(|e| panic!("{good} refused: {e}"));
            assert_eq!(
                profile.relays[0].serves(RelayTransport::Quic),
                good.as_array().unwrap().contains(&json!("quic"))
            );
        }
    }

    #[test]
    fn relay_transports_refuse_a_missing_field_or_an_unknown_value() {
        for (value, what) in [
            (None, "missing field"),
            (Some(json!(["tcp", "udp"])), "unknown value"),
            (Some(json!(["TCP"])), "unknown value"),
            (Some(json!("tcp")), "not a list"),
            (Some(json!(null)), "null"),
        ] {
            assert!(
                matches!(
                    parse_with_transports(value),
                    Err(NetworkProfileError::InvalidJson(_))
                ),
                "{what} was accepted"
            );
        }
    }

    #[test]
    fn relay_transports_refuse_an_empty_repeated_or_tcp_less_list() {
        for (value, expected) in [
            (json!([]), "at least one transport"),
            (json!(["tcp", "tcp"]), "more than once"),
            (json!(["tcp", "quic", "quic"]), "more than once"),
            (json!(["quic"]), "must list tcp"),
        ] {
            let error = parse_with_transports(Some(value.clone()))
                .expect_err("profile accepted")
                .to_string();
            assert!(error.contains(expected), "{value}: {error}");
        }
    }

    #[test]
    fn changed_bootstrap_bytes_fail_identity_check() {
        let mut profile = valid_profile();
        profile.signed_bootstrap_registry_identity.sha256 = "00".repeat(32);
        assert!(matches!(
            profile.verify_embedded_resources(),
            Err(NetworkProfileError::BootstrapRegistryMismatch)
        ));
    }

    fn parse_with_chain_providers(
        value: Option<serde_json::Value>,
    ) -> Result<NetworkProfile, NetworkProfileError> {
        let mut doc: serde_json::Value = serde_json::from_slice(EMBEDDED_PREPROD_JSON).unwrap();
        let root = doc.as_object_mut().unwrap();
        match value {
            Some(value) => root.insert("chain_providers".into(), value),
            None => root.remove("chain_providers"),
        };
        NetworkProfile::parse(&serde_json::to_vec(&doc).unwrap())
    }

    #[test]
    fn embedded_preprod_profile_has_chain_providers_relays_and_no_fly_dev() {
        let raw = std::str::from_utf8(EMBEDDED_PREPROD_JSON).expect("preprod.json is UTF-8");
        assert!(
            !raw.to_ascii_lowercase().contains("fly.dev"),
            "embedded preprod.json must not contain any fly.dev values"
        );

        let profile = embedded_preprod().expect("embedded preprod profile is valid");
        assert_eq!(profile.profile_revision, 8);
        profile
            .validate_chain_providers()
            .expect("embedded preprod profile must declare chain_providers");
        assert!(
            !profile.cardano_relays.is_empty(),
            "embedded preprod profile must declare cardano_relays"
        );
        assert!(
            profile
                .relays
                .iter()
                .all(|r| r.serves(RelayTransport::Quic) && r.serves(RelayTransport::Tcp)),
            "preprod relays must serve both QUIC and TCP"
        );
    }

    #[test]
    fn profile_without_chain_providers_fails_validation() {
        let missing = parse_with_chain_providers(None).unwrap();
        let err = missing.validate_chain_providers().unwrap_err().to_string();
        assert!(err.contains("at least one chain provider"), "{err}");

        let empty = parse_with_chain_providers(Some(json!([]))).unwrap();
        let err = empty.validate_chain_providers().unwrap_err().to_string();
        assert!(err.contains("at least one chain provider"), "{err}");
    }

    #[test]
    fn chain_providers_accept_ordered_https_entries() {
        let profile = parse_with_chain_providers(Some(json!([
            { "base_url": "https://chain-a.example", "kind": "cardano_http" },
            { "base_url": "https://chain-b.example/api/v0", "kind": "cardano_http" }
        ])))
        .unwrap();
        profile.validate_chain_providers().unwrap();
        assert_eq!(
            profile.chain_providers,
            vec![
                ChainProviderProfile {
                    base_url: "https://chain-a.example".into(),
                    kind: ChainProviderKind::CardanoHttp,
                },
                ChainProviderProfile {
                    base_url: "https://chain-b.example/api/v0".into(),
                    kind: ChainProviderKind::CardanoHttp,
                },
            ]
        );
    }

    #[test]
    fn chain_providers_refuse_unknown_kind_extra_fields_or_bad_urls() {
        for (value, what) in [
            (
                json!([{ "base_url": "https://chain.example", "kind": "unknown_kind" }]),
                "unknown kind",
            ),
            (
                json!([{ "base_url": "https://chain.example", "kind": "cardano_http", "api_key": "secret" }]),
                "unknown field",
            ),
            (json!("https://chain.example"), "not a list"),
        ] {
            assert!(
                matches!(
                    parse_with_chain_providers(Some(value)),
                    Err(NetworkProfileError::InvalidJson(_))
                ),
                "{what} was accepted"
            );
        }

        for bad_url in [
            "http://chain.example",
            "https://chain.example/",
            "https://chain.example/api/v0/",
            "https://chain.example?x=1",
            "https://user@chain.example",
            "https://chain.example#frag",
            "https://placeholder.example",
            "not a url",
        ] {
            let result = parse_with_chain_providers(Some(json!([
                { "base_url": bad_url, "kind": "cardano_http" }
            ])));
            assert!(result.is_err(), "{bad_url} was accepted");
        }

        let dup = parse_with_chain_providers(Some(json!([
            { "base_url": "https://chain.example", "kind": "cardano_http" },
            { "base_url": "https://chain.example", "kind": "cardano_http" }
        ])));
        assert!(dup.is_err(), "duplicate chain provider was accepted");
    }

    fn parse_with_cardano_relays(
        value: Option<serde_json::Value>,
    ) -> Result<NetworkProfile, NetworkProfileError> {
        let mut doc: serde_json::Value = serde_json::from_slice(EMBEDDED_PREPROD_JSON).unwrap();
        let root = doc.as_object_mut().unwrap();
        match value {
            Some(value) => root.insert("cardano_relays".into(), value),
            None => root.remove("cardano_relays"),
        };
        NetworkProfile::parse(&serde_json::to_vec(&doc).unwrap())
    }

    #[test]
    fn cardano_relays_default_empty_and_accept_dns_or_public_ip() {
        let omitted = parse_with_cardano_relays(None).unwrap();
        assert!(omitted.cardano_relays.is_empty());

        let profile = parse_with_cardano_relays(Some(json!([
            { "host": "preprod-node.play.dev.cardano.org", "port": 3001 },
            { "host": "cf1r1.preprod.pool.cardanofoundation.org", "port": 30000 },
            { "host": "195.48.82.218", "port": 30000 },
            { "host": "2600:1f16:1825:b402:bfa4:985e:c275:4a16", "port": 3001 }
        ])))
        .unwrap();
        assert_eq!(profile.cardano_relays.len(), 4);
        assert_eq!(
            profile.cardano_relays[0],
            CardanoRelayProfile {
                host: "preprod-node.play.dev.cardano.org".into(),
                port: 3001,
            }
        );
    }

    #[test]
    fn cardano_relays_refuse_invalid_hosts_ports_duplicates_and_extra_fields() {
        assert!(matches!(
            parse_with_cardano_relays(Some(json!([
                { "host": "relay.example.org", "port": 3001, "extra": true }
            ]))),
            Err(NetworkProfileError::InvalidJson(_))
        ));

        for (entry, what) in [
            (json!({ "host": "", "port": 3001 }), "blank host"),
            (
                json!({ "host": "localhost", "port": 3001 }),
                "single-label host",
            ),
            (
                json!({ "host": "Relay.Example.Org", "port": 3001 }),
                "uppercase host",
            ),
            (
                json!({ "host": "relay.example.org.", "port": 3001 }),
                "trailing dot",
            ),
            (
                json!({ "host": "127.0.0.1", "port": 3001 }),
                "loopback IPv4",
            ),
            (json!({ "host": "10.0.0.1", "port": 3001 }), "private IPv4"),
            (
                json!({ "host": "192.168.1.5", "port": 3001 }),
                "RFC1918 IPv4",
            ),
            (json!({ "host": "::1", "port": 3001 }), "loopback IPv6"),
            (
                json!({ "host": "fe80::1", "port": 3001 }),
                "link-local IPv6",
            ),
            (
                json!({ "host": "999.999.999.999", "port": 3001 }),
                "all-numeric TLD",
            ),
            (
                json!({ "host": "placeholder.example", "port": 3001 }),
                "placeholder",
            ),
            (
                json!({ "host": "relay.example.org", "port": 0 }),
                "port zero",
            ),
        ] {
            assert!(
                parse_with_cardano_relays(Some(json!([entry]))).is_err(),
                "{what} was accepted"
            );
        }

        let dup = parse_with_cardano_relays(Some(json!([
            { "host": "relay.example.org", "port": 3001 },
            { "host": "relay.example.org", "port": 3001 }
        ])));
        assert!(dup.is_err(), "duplicate cardano relay was accepted");

        // Same host on different ports is allowed.
        let diff_port = parse_with_cardano_relays(Some(json!([
            { "host": "relay.example.org", "port": 3001 },
            { "host": "relay.example.org", "port": 30000 }
        ])));
        assert!(
            diff_port.is_ok(),
            "same host on different ports was rejected"
        );
    }
}
