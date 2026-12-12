# 0002. Networks are bundled profiles, and each user profile is bound to one

Status: implemented
Date: 2026-09-15

## Context

Relay PeerIds and addresses, username-receipt issuers, Cardano parameters, stake-registry founder keys, Cloud and committee endpoints, and the protocol namespace were separate constants spread across modules. They could drift apart, and nothing stopped a user profile created against one deployment from being opened against another deployment's relays, trust roots or ledger.

## Decision

A network is one reviewable JSON document bundled into the build: `src-tauri/resources/networks/preprod.json`, parsed and validated by `src-tauri/src/network_profile.rs`.

- **It owns the network's identity and coordinates**: `network_id`, `profile_revision`, Cardano network and magic, optional `chain_providers` (ordered keyless HTTP endpoints) and `cardano_relays` (Ouroboros N2N submission relays), relays (PeerId, DNS name, port, fallback IPs, transports, registry HTTPS origin), receipt-issuer keys, stake-registry founder keys, the bootstrap-registry digest, pinned subject-qualification policy digests, optional Cloud, governance and committee coordinates, the default governance anchor, and `protocol_namespace`.
- **No other copy.** Code and docs read values from the profile; they don't hard-code copies of them.
- **Validation is fail-closed.** Size and depth limits, duplicate keys, unknown fields, placeholders, malformed keys or digests, non-HTTPS origins, invalid or duplicate `chain_providers` / `cardano_relays`, and a namespace other than `/alexandria/<network_id>` are all rejected. An invalid profile stops application setup.
- **User profiles are bound to `network_id` for life.** `profiles_index.json` stores `network_id` on every profile. The app and CLI share `profile::manager::load_network_index`, which refuses any profile bound to a different network. Creation and restore must name the embedded network, and no operation changes an existing profile's network.
- **The namespace scopes every wire protocol ID.** `p2p::protocols::WireProtocols` derives all 28 wire protocol identifiers (Identify, Kademlia, 7 request-response protocols, 15 static + 2 dynamic classroom GossipSub topics, and 2 Alexandria-owned iroh overlay identifiers) alongside DHT provider-record keys (`SHA256("{protocol_namespace}.providers")`) from `protocol_namespace` with no unscoped fallback. The app, relay, and monitoring services consume the same namespace.

## Consequences

- Changing a trust root, relay or endpoint means a reviewed edit to one file and a new app release. There is no signed remote profile update.
- Each build has one network. Moving a profile between networks would need an explicit migration with its own data and credential rules.
- The relay and monitoring repos must not keep their own copies of profile values; they should link to the profile.
- Nodes running distinct `protocol_namespace` values cannot cross-talk; changing wire protocol IDs still requires a coordinated app, relay, and monitoring deployment.
- Details and the field table: [network-profiles.md](../network-profiles.md).
