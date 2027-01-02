# Network Profiles

Status: live
Updated: 2026-12-12

The version-1 preprod profile is implemented in the main app, and all 30 wire
protocol IDs are derived from `protocol_namespace` across the app, relay, and
monitoring services (see [Wire protocol scoping](#wire-protocol-scoping)).
Decision record: [ADR 0002](adr/0002-bundled-network-profiles.md).

## Purpose

A network profile gives one reviewable identity to an Alexandria deployment.
It prevents relay addresses, receipt issuers, Cardano parameters, founder keys,
cloud endpoints, committee coordinates, and protocol namespaces from drifting
across unrelated constants.

The current profile is bundled at:

```text
src-tauri/resources/networks/preprod.json
```

`src-tauri/src/network_profile.rs` parses and validates it. The app validates
the profile and its embedded resource identities during Tauri setup, before it
opens the profile manager or activates a user profile.

## Version-1 schema

| Field | Meaning | Current preprod state |
|---|---|---|
| `schema_version` | Parser compatibility version | `1` |
| `network_id` | Immutable application-network identity | `preprod` |
| `profile_revision` | Revision of this network's configuration | See the bundled profile |
| `cardano_network` / `cardano_network_magic` | Ledger selection | Cardano preprod / `1` |
| `chain_providers` | Optional ordered list of Cardano HTTP chain providers (`{ base_url, kind }`, with `kind: "cardano_http"`). Keyless by default; `ChainHttpClient` tries entries in order and fails over on connect error, timeout, HTTP 429, and HTTP 5xx. Each `base_url` must be a unique public HTTPS URL with no trailing `/` | Empty until populated in a coordinated profile revision |
| `cardano_relays` | Optional list of Cardano Ouroboros node-to-node (N2N) relay endpoints (`{ host, port }`, lowercase DNS hostname or public IP literal, non-zero port, unique). `Ledger::submit` fans out concurrently via `pallas-network` TxSubmission v2 alongside the HTTP provider | Empty until populated in a coordinated profile revision |
| `relays` | Relay PeerId, DNS name, port, fallback IPs, and registry HTTPS origin | Singapore and Frankfurt Fly.io relays |
| `relays[].transports` | Required list of distinct transport names. Every entry includes `tcp` and may include `quic`. Bootstrap dials QUIC on the relay’s DNS name and fallback IPs only when listed. | See each relay entry in the bundled profile |
| `receipt_issuer_keys` | Relay PeerIds trusted to sign username receipts | Both configured relays |
| `stake_registry_founder_keys` | Named Ed25519 keys that verify the bootstrap registry | Three founder public keys |
| `signed_bootstrap_registry_identity` | Expected schema and SHA-256 of the bundled signed registry | Bound to `bootstrap_registry.json` |
| `subject_qualification_policy_digests` | SHA-256 digests of the exact canonical subject qualification policies this network pins; each needs its document embedded in the build, and app setup refuses a missing, extra or overlapping policy | One pinned demo policy (`demo-opinions-policy.json`) |
| `first_party_plugin_publishers` | Short-form `did:peer:4zQm...` DIDs whose plugins are first-party; at least one, unique | The built-in plugins' publisher |
| `release_file_origins` | Web sources of built-in plugin screen files and example course videos, tried in order after the device's own store and peers; a file is fetched from `{origin}/{release tag}/{BLAKE3}`. Unique HTTPS addresses with no trailing `/`, query or fragment; may be empty | GitHub release assets |
| `cloud_https_origin` / `cloud_service_id` | Optional Alexandria Cloud identity | Disabled (`null`) |
| `verify_page_https_url` | Optional public verify page a share link points at: the link is this address, `#`, then the share file (protocol specification §14.20.5). An HTTPS address with an optional path and no query or fragment; when absent, Share offers the file only | Absent, until the verify page reads share links |
| `governance_locator` / committee fields | Optional governance/committee service identity | Disabled |
| `protocol_namespace` | Namespace scoping DHT provider-record keys and all 30 wire protocol IDs (`{protocol_namespace}/...`) | `/alexandria/preprod` |
| `optional_governance_anchor_address` | Optional Cardano governance anchor | Disabled |
| `default_governance_anchor` | Governance DAO pinned for new profiles (`dao_id`, `envelope_blake3`) | Demo genesis pinned |

The cloud fields remaining unset is deliberate. The hosted demo may later opt
into cloud custody of its organization signing key, but the cloud service,
custody protocol, OIDC provider, and deployment budget are separate prerequisites.
The OIDC provider is intentionally undecided.

## Validation and fail-closed behavior

The parser rejects:

- a profile over 64 KiB, nested deeper than 8 levels, or with an array over
  256 elements, an object over 64 entries, or a string over 4096 bytes;
- duplicate JSON keys, numbers outside JavaScript's exact integer range,
  trailing bytes, or unknown fields;
- unsupported schema versions or revision zero;
- malformed identifiers, PeerIds, Ed25519 keys, and SHA-256 digests;
- duplicate relay, receipt-issuer, founder, or first-party publisher identities;
- relay receipt issuers that are not configured relays;
- invalid DNS names, zero ports, non-public fallback IPs, or non-HTTPS origins;
- invalid or duplicate `chain_providers` entries (non-HTTPS `base_url`, trailing `/`, query/fragment, or non-public host) or invalid/duplicate `cardano_relays` entries (non-public IP, invalid hostname, or port zero);
- a verify page address that is not HTTPS or carries credentials, a query or
  a fragment;
- a protocol namespace other than `/alexandria/<network_id>`;
- partially configured cloud or governance service groups;
- placeholder values; and
- a bundled bootstrap-registry digest that differs from the profile.

An invalid profile or resource identity prevents application setup. This is a
network activation boundary, not a warning-only preference.

## Immutable local profile binding

`profiles_index.json` format version 2 stores `network_id` on every
`ProfileSummary`. The profile manager:

1. rejects version-1 indexes before deserializing their rows;
2. rejects unknown future index versions;
3. validates every stored row against the embedded network on open;
4. requires creation and mnemonic-restore requests to name that network; and
5. exposes no operation that changes an existing profile's network.

This avoids opening the same identity database against a different set of
relays, status publishers, governance roots, or ledger parameters by accident.
A future cross-network move must be an explicit migration with its own data and
credential semantics.

## Consumers implemented in the main app

The main app currently reads the profile for:

- authoritative relay discovery and public fallback addresses;
- relay registry HTTPS origins;
- username receipt-issuer trust;
- first-party plugin publishers;
- plugin file origins, tried after the device's own store and peers when a
  built-in plugin screen downloads ([plugins.md](plugins.md#downloads));
- stake-registry founder verification keys;
- the embedded bootstrap-registry digest;
- the optional governance anchor;
- optional Cardano HTTP `chain_providers` (ordered failover) and Ouroboros N2N `cardano_relays` (concurrent tx fan-out);
- DHT provider-record key namespacing; and
- all 30 wire protocol identifiers derived from `protocol_namespace` via `p2p::protocols::WireProtocols`.

Public relay-registry queries use HTTPS. User-supplied extra relays may help
transport connectivity but do not become authoritative registry HTTP sources.

## Wire protocol scoping

`p2p::protocols::WireProtocols` is the single source of truth for every wire
protocol identifier in the app. All 30 identifiers are derived from the active
profile's `protocol_namespace` (`{ns}` = `/alexandria/<network_id>`) with no
unscoped fallback:

- **Identify & Kademlia (2):** `{ns}/id/1.0`, `{ns}/kad/1.0`.
- **Request-Response (8):** `{ns}/private-review/1.0`, `{ns}/vc-fetch/1.0`,
  `{ns}/sync/1.0`, `{ns}/guardian/1.0`, `{ns}/graph-fetch/1.0`,
  `{ns}/username-reg/1.0`, `{ns}/profile-fetch/1.0`, `{ns}/content-peer/1.0`.
- **Static GossipSub topics (16):** `{ns}/{name}/1.0` for `catalog`,
  `taxonomy`, `governance`, `profiles`, `opinions`, `peer-exchange`, `vc-did`,
  `vc-status`, `vc-presentation`, `pinboard`, `plugins`, `plugin-attestations`,
  `sentinel-priors`, `goal-templates`, `question-banks`, and `presence`.
- **Dynamic classroom GossipSub templates (2):** `{ns}/classroom/{id}/1.0` and
  `{ns}/classroom/{id}/meta/1.0`.
- **Alexandria-owned iroh overlay identifiers (2):**
  `{ns}/content-discovery/v1` (iroh-gossip discovery seed) and
  `{ns}/sentinel-companion/1` (companion ALPN).

The relay and monitoring services consume the same `protocol_namespace` so
nodes on distinct namespaces cannot cross-talk. Any future wire-protocol or
namespace change must still be rolled out in coordination across the app,
relay, and monitoring repositories.

## Updating a profile

Any profile change that affects trust or interoperability must be reviewed with
the resources it names. At minimum:

1. update the profile and affected embedded resource together;
2. recompute resource digests over the final exact bytes;
3. run the network-profile and bootstrap-registry tests;
4. run `cargo fmt -- --check` and `cargo clippy -- -D warnings`;
5. test existing profile-index rejection and same-network open/create/restore;
6. verify each configured HTTPS service and expected identity; and
7. coordinate protocol-affecting changes across the app, relay, and monitoring
   repositories before deployment.

There is no signed remote profile-update mechanism yet. Changing an embedded
trust root requires a new application release.
