# Alexandria Protocol Specification

Status: live
Updated: 2027-01-02
Category: Standards Track

---

## Implementation Status

Credentials are W3C Verifiable Credentials (Data Model 2.0) secured by a W3C
Data Integrity proof set (`proof` array) carrying both `eddsa-jcs-2022` and
`mldsa65-jcs-2024` proofs, with revocation and suspension through Bitstring
Status Lists (§14). §14 is the only credential path. Credential status is
issuer-bound (§5.3). Cardano carries optional VC integrity anchors (§11.3,
version-2 receipts with offline-verifiable signed CBOR alongside OpenTimestamps
`.ots` receipts), the completion witness (§5.1), stake-key registrations (§3.1)
and batched username anchors (§6.5); the DAO validators are deployed, but no
application path submits governance transactions (§10.5). Desktop updates
require hybrid minisign (Ed25519) plus detached `SLH-DSA-SHA2-192s`
verification of the file, its version and its platform
(`check_desktop_update` / `install_desktop_update`).
Decision records: [`adr/0001-vc-first-credentials.md`](./adr/0001-vc-first-credentials.md),
[`adr/0002-bundled-network-profiles.md`](./adr/0002-bundled-network-profiles.md),
[`adr/0003-credential-authority.md`](./adr/0003-credential-authority.md),
[`adr/0005-sponsored-batched-anchoring.md`](./adr/0005-sponsored-batched-anchoring.md),
[`adr/0006-checkable-integrity-evidence.md`](./adr/0006-checkable-integrity-evidence.md),
[`adr/0008-hosted-organisation-issued-credentials.md`](./adr/0008-hosted-organisation-issued-credentials.md),
[`adr/0009-hosted-attempts-issuer-holds-answers.md`](./adr/0009-hosted-attempts-issuer-holds-answers.md) and
[`adr/0010-did-peer-4-four-key-identity.md`](./adr/0010-did-peer-4-four-key-identity.md)
(superseding [`adr/0007-did-key-never-rotates.md`](./adr/0007-did-key-never-rotates.md)).

---

## Conventions and Terminology

The key words "MUST", "MUST NOT", "REQUIRED", "SHALL", "SHALL NOT", "SHOULD", "SHOULD NOT", "RECOMMENDED", "MAY", and "OPTIONAL" in this document are to be interpreted as described in RFC 2119.

The following terms are used throughout this specification:

- **Subject Field** — A top-level domain of knowledge (e.g. "Computer Science", "Mathematics").
- **Subject** (taxonomy) — A discrete area of study contained within a Subject Field (e.g. "Distributed Systems", "Linear Algebra"). Used in §4, §5, §8, §10.
- **Subject** (credential) — In the §14 Verifiable Credentials Protocol, the entity about whom a claim is made, identified by a DID (see §14.4.1). Matches the W3C `credentialSubject` role; disambiguated from the taxonomy sense by surrounding context.
- **Skill** — An atomic, assessable unit of competence within a Subject. Skills form a directed acyclic graph (DAG) with explicit prerequisite edges.
- **VerifiableCredential** — A W3C-style signed credential issued under §14. Carries a claim about a subject, bound to an issuer DID, verifiable without Alexandria infrastructure.
- **Issuer** — In §14, the authority that signs and originates a credential. Exactly one primary issuer per credential (§14.4.2).
- **ReputationAssertion** — A computed, credential-derived score for an actor in a role, scoped to a skill and proficiency level (§4). Distinct from the §14.14 Derived Skill State, which aggregates a subject's evidence for one skill.
- **DerivedSkillState** — The explainable output of the §14 trust aggregation pipeline: (rawScore Q, confidence C, trustScore T, level L, evidenceMass M, uniqueIssuerClusters U) for a (subject, skill) pair.
- **DAO** — Decentralised Autonomous Organisation; a governance body responsible for decision-making within a defined scope.
- **ProficiencyLevel** — An ordered enumeration of learner capability within a Skill, based on Bloom's Taxonomy: `remember`, `understand`, `apply`, `analyze`, `evaluate`, `create`.
- **Node** — A running instance of the Alexandria application (desktop or mobile), containing a complete database, content store, P2P networking stack, and wallet.
- **Sentinel** — The client-side assessment integrity system that monitors behavioral signals during assessments.

For motivation, design rationale, and stakeholder context, see the companion document: *Alexandria: Free Knowledge, Verified Skills, No Gatekeepers*.

---

## 1. Scope

This specification defines the data models, verifiable credentials, reputation mechanics, query interfaces, governance structures, decentralisation requirements, peer-to-peer protocol, course completion, assessment integrity, and threat mitigations for the Alexandria protocol. It is intended as a normative reference for implementors, contributors, and governance participants.

---

## 2. Architecture

### 2.1 Overview

Alexandria is a **Tauri v2 application** — a single binary that bundles a Rust backend with a Vue 3 frontend. Every user runs a full node. There is no application server, no Docker container, and no external database. Relays assist peer discovery and NAT traversal; they hold no application state and cannot read the traffic they forward (see §6.1).

All state lives on the user's device in four locations:

| Store | Purpose |
|-------|---------|
| Profile index | Format-version-2 public sidecar `profiles_index.json` — immutable network IDs, display names, and avatars only (no crypto material). Rendered by the picker before any vault is unlocked. |
| SQLite | Per-profile SQLCipher-encrypted relational data (courses, skills, assessments, interviews, learning records, family/guardian state, verifiable credentials) across 81 migrations (210 live tables). One DB per profile at `profiles/<uuid>/alexandria.db`. |
| Encrypted vault | Per-profile wallet keys and mnemonic — IOTA Stronghold (desktop) or AES-256-GCM + Argon2id (mobile). One vault per profile under `profiles/<uuid>/vault/`. |
| iroh | Per-profile content-addressed blobs (course HTML, profiles) — BLAKE3 hashes. One blob store + node secret per profile at `profiles/<uuid>/iroh/`. |

### 2.2 Design Principles

The architecture MUST satisfy:

- **Offline-first**: Every operation MUST work without network access. Sync is opportunistic.
- **Self-sovereign identity**: The user's 24-word BIP-39 mnemonic IS their account. No email, no password recovery service, no OAuth provider.
- **Trustless verification**: Credentials anchored on Cardano MUST be independently verifiable without contacting the platform.
- **Privacy by architecture**: Raw behavioral data (Sentinel) MUST NOT leave the device by default; only derived scores and categorical flags cross the network, except when a learner explicitly retains and releases appeal evidence for a `review` or `flagged` session (§12.7).

### 2.3 Technology Stack

| Layer | Technology |
|-------|------------|
| Shell | Tauri 2 (2.10+ / 2.11), WebKit (macOS/iOS) / WebView2 (Windows) / Android WebView |
| Backend | Rust (2021 edition, MSRV 1.91), tokio async runtime |
| Frontend | Vue 3, TypeScript, Vite, Tailwind CSS v4 |
| Database | SQLite encrypted at rest via SQLCipher (`rusqlite` `bundled-sqlcipher`) |
| Content storage | iroh 1.6.0 / iroh-blobs 0.105 (BLAKE3 content-addressed blobs, `aws-lc-rs` TLS) |
| P2P networking | libp2p 0.57.1 (TCP, QUIC, GossipSub, Kademlia, Relay, DCUtR) |
| Wallet (desktop) | BIP-39 + CIP-1852 (pallas), per-profile IOTA Stronghold vault |
| Wallet (mobile) | BIP-39 + CIP-1852 (pallas), per-profile AES-256-GCM + Argon2id vault |
| Cardano | pallas 0.35 (Conway tx builder), `uplc` 1.1.24 (local Plutus evaluation), `ChainHttpClient` (`chain_providers` ordered failover, keyless by default), `pallas-network` 0.35.1 (Ouroboros N2N relay submission) |
| Sandboxed grading & on-device ML | `wasmtime` 36.0.24 (WASM plugin graders), `candle` (per-user Sentinel models & Whisper), `tract-onnx` (frozen Sentinel ONNX models) |

### 2.4 IPC Boundary

The frontend communicates with the Rust backend through Tauri IPC commands registered in `tauri::generate_handler!`. Commands MUST be answered only for the app's own page in the main window; plugin frames, package frames and package windows use their own message channels. Commands are split across domain-facing modules (100 modules in `src-tauri/src/commands/`, 661 registered commands) including profile, family profiles, settings, classroom, governance genesis (`governance_genesis`), taxonomy, tutoring, interview, identity, credentials, import, exchange, holder pull/release, sync, courses, attestation, opinions, integrity, content, pinning, storage, snapshot, reputation, enrollment, elements, chapters, catalog, P2P, aggregation, presentation, health, guardian, safety, instructor, completion, pairing, assessment, hosted attempts, goal templates, skill bootstrap, role assessment, packages, learning records, Sentinel, updater, users, and username registry. CI (`scripts/check-tauri-commands.mjs`) fails if any command in `scripts/retired-tauri-commands.json` (credential challenge, escrow, plugin-attestation ingest/status, local DAO/election/proposal/content-ratification authority) is registered, invoked, or allowlisted. The `profile` module owns the multi-user lifecycle (`list_profiles`, `create_profile`, `restore_profile_with_mnemonic`, `unlock_profile`, `lock_profile`, `rename_profile`, `set_profile_avatar`, `delete_profile`, `get_active_profile_id`, `get_profile_cleanup_required`, `get_incompatible_profile_data`, `move_incompatible_profile_data`, `get_profile_session_token`); the `identity` module owns operations against the active profile (`export_mnemonic`, `is_biometric_available`, `get_wallet_info`, `get_local_did`, `get_profile`, `update_profile`, `publish_profile`, `resolve_profile`, `get_account_status`, `set_account_roles`, `resolve_display_names`); the `settings` module owns the unified per-profile preference store (`list_settings`, `set_setting`, `reset_setting`), with `scope='sync'` rows propagated across the user's other devices via cross-device sync (LWW on `updated_at`). Interview records are local application state rather than a normative Alexandria gossip protocol; see [`interview-assistant.md`](interview-assistant.md).

---

## 3. Identity & Wallet

### 3.1 Key Derivation

```
24-word BIP-39 mnemonic
    |
    +--> BIP32-Ed25519 master key (Icarus / CIP-1852 via pallas-wallet)
    |        |
    |        +-- m/1852'/1815'/0'/0/0 --> Cardano payment key
    |        |                              +-- bech32: addr_test1...
    |        |                              +-- HKDF(payment_key, device_id)
    |        |                                    +-- per-device libp2p Ed25519 keypair
    |        |                                          +-- PeerId: 12D3KooW...
    |        |
    |        +-- m/1852'/1815'/0'/2/0 --> Cardano stake key
    |                                       +-- bech32: stake_test1...
    |                                       +-- signs `stake_pubkey_registration` txs
    |                                           (binds stake addr → gossip pubkey)
    |
    +--> BIP-39 64-byte seed --> HKDF-SHA256 (salt: "alexandria-pqc-kdf-v1")
             |
             +-- info "alexandria:identity-signing:ed25519:v1"       (32 B) --> #key-ed25519
             +-- info "alexandria:credential-signing:ml-dsa-65:v1"   (32 B) --> #key-mldsa65
             +-- info "alexandria:identity-reserve:slh-dsa-sha2-192s:v1" (72 B) --> #key-slhdsa192s
             +-- info "alexandria:identity-sealing:x-wing:v1"        (32 B) --> #key-xwing
```

All four `did:peer:4` identity keys derive independently from the BIP-39 seed via domain-separated HKDF-SHA256 and never share secret material with CIP-1852 Cardano payment/stake keys or per-device libp2p transport keys. `#key-ed25519` serves as the classical identity/credential signing key, GossipSub envelope signing key, content/profile document signing key, and Cardano anchor required signer. The libp2p peer identity is derived per device via `HKDF(payment_key, device_id)` so the same mnemonic restored onto multiple devices produces distinct `PeerId`s. The stake key signs the `stake_pubkey_registration` transactions that anchor a stake address's gossip-envelope public key on chain (see [`docs/stake-pubkey-registry.md`](./stake-pubkey-registry.md)).

### 3.2 Vault Storage

Keys MUST be stored in a per-profile encrypted vault under `<app_data>/profiles/<uuid>/vault/`. Each profile owns an independent vault; compromising one profile's vault MUST NOT expose any other profile on the same device. The implementation varies by platform:

**Desktop (IOTA Stronghold)**: Password → Argon2id (64 MB, 3 iterations, 4 lanes) with random salt → derived key. Mnemonic stored encrypted at a fixed vault path.

**Mobile (Portable AES-256-GCM + Argon2id)**: Password → Argon2id (64 MB, 3 iterations, 4 lanes) with random salt → 256-bit key. Mnemonic encrypted with AES-256-GCM (random 96-bit nonce) into `vault.bin` (`nonce || ciphertext + tag`).

On both platforms `vault_salt.bin` holds the 32-byte salt. A password or PIN MUST be checked only by decrypting what it protects with its Argon2id-derived key. App data MUST stay out of phone backups and device transfers, and on Unix desktops MUST be readable by the owning account only.

Both platforms MUST enforce a minimum 12-character password for standard profiles (local child/family profiles MAY wrap a random 32-byte internal vault password under an Argon2id-protected `AgeAppropriatePin` or `AdultAssisted` unlock). The Wallet struct MUST implement `Drop` with zeroization; `Clone` MUST NOT be derived.

### 3.3 Deterministic Entity IDs

Newly-created persistent entity IDs MUST be computed as `hex(blake2b_256(parts.join("|")))` (see `crypto::hash::entity_id`) rather than server-generated UUIDs. This ensures deterministic, collision-resistant identifiers derived from entity properties, gives the gossip mesh free dedup, and lets a verifier re-derive an id from the underlying inputs.

The VC layer follows a versioned variant: a credential's `id` is
`urn:alexandria:vc:<hex>` where `<hex>` is `entity_id(["vc:v1", issuer_did, subject_did, claim_kind, blake2b(JCS(claim)), valid_from, status_list_id, status_list_index])` (see `domain::vc::id::deterministic_credential_id`). The status-list slot guarantees uniqueness across legitimate re-issuance of the same claim for the same subject.

Presentation envelopes and PinBoard commitments still allocate `urn:uuid:` ids; they SHOULD move to deterministic ids before public launch.

### 3.4 DID Identity for the VC Layer

For the DID identity model used by the verifiable credentials layer (§14), see §14.5 and [ADR 0010](./adr/0010-did-peer-4-four-key-identity.md). Every Alexandria identity is a four-key DIF `did:peer:4` commitment over the four domain-separated HKDF-SHA256 keys derived in §3.1 (`#key-ed25519`, `#key-mldsa65`, reserve `#key-slhdsa192s`, and `#key-xwing`). The 57-character short form (`did:peer:4zQm...`) is the SHA2-256 multihash of the multibase-encoded canonical Input Document, so an identity never rotates (§14.5.3) and legacy `did:key` identifiers are rejected outright.

---

## 4. Reputation System

### 4.1 Purpose

Reputation is a computed, skill-scoped view of an actor's record, derived from verified credentials (§14). It is not a credential, not a global score, and not platform-owned.

### 4.2 Design Principles

The Reputation System MUST:

- Be derived solely from credentials that verify at computation time (§14.13).
- Be scoped to a specific Skill and ProficiencyLevel.
- Be role-specific (e.g. instructor vs learner).
- Be reproducible from disclosed evidence.
- Avoid global or identity-wide scalar scores.

The Reputation System MUST NOT:

- Assign reputation without evidence.
- Aggregate across unrelated skills.
- Override learner ownership controls.
- Depend on platform-specific trust assumptions.

### 4.3 Reputation Scope Model

Reputation MUST always be defined over the following tuple:

```
(subject, role, skill, proficiency_level)
```

Implementations MUST NOT produce or consume reputation values that omit any element of this tuple.

### 4.4 ReputationAssertion

A conforming ReputationAssertion MUST contain the following fields:

```
ReputationAssertion {
    actor_address: string         // The actor being evaluated (subject or issuer DID)
    role: instructor | assessor | author | learner | mentor
    skill_id: string              // Skill scope (rows omitting skill_id are excluded)
    proficiency_level: ProficiencyLevel
    score: number                 // Aggregated reputation score
    evidence_count: number        // Supporting evidence count
    median_impact: number | null
    impact_p25: number | null
    impact_p75: number | null
    learner_count: number | null
    impact_variance: number | null
}
```

Assertions are stored in `reputation_assertions`. Each row records its `computation_spec` and a fingerprint of the credentials it was computed from. Readers revalidate first: a row whose inputs were revoked, altered or removed is recomputed before it is presented, and a row whose verified sample becomes empty — or whose shape omits `skill_id`, `proficiency_level`, or uses an unimplemented role — is marked excluded rather than rewritten with a zero score.

### 4.5 Computation

The reference engine (`evidence::reputation`, computation spec `v5-session-status`) runs after each credential is accepted into the local store (`credentials::issue`, `credentials::receive`, `credentials::auto`) and derives two row kinds from `credentials` (`assessor`, `author`, and `mentor` are reserved):

| Role | Scope | Inputs | Score |
|------|-------|--------|-------|
| `learner` | (subject, skill, level) | Every skill-kind VC that verifies now and whose signed subject, skill and id match its row | Highest `SkillClaim.score` observed |
| `instructor` | (issuer, skill, level) | Only credentials classified as verified issuer-signed: a distinct issuer's valid signature over someone else's claim | Mean of the scores that issuer awarded |

Self-asserted, self-witnessed, and course-endorsed self-claims contribute only to the learner row. Issuer inequality alone does not credit an instructor; the signature classification does. A credential whose integrity session ended `suspended` or `flagged` enters no row when that status is reliable: the credential is issuer-signed, or its attestation evidence verified `device_attested` (§14.9.5; `companion_attested` is excluded). For any other credential the status is the holder's word and is ignored.

### 4.6 Reputation Distribution Model

Reputation MUST be exposed as a distribution, not as a single scalar. A conforming view MUST include median impact, 25th/75th percentile impact, variance, and learner count, computed over the sampled scores backing the row: instructor rows over the scores they issued across distinct learners, learner rows over the scores they were awarded across distinct issuers. Sample-size confidence is derived from `learner_count` as `n / (n + 5)` on both reads and snapshots.

### 4.7 Reputation Snapshots

A reputation snapshot is a self-issued `DerivedCredential` (§14.6.5). Its signed payload freezes every score, its distinct-counterparty confidence (`learner_count / (learner_count + 5)`), and the contributing eligible credentials (credential ID and integrity hash). Its integrity hash MAY be anchored through the ordinary credential-anchor queue (§11.3).

### 4.8 Learner Ownership

Reputation is computed from the credentials in the subject's own store. Platforms that compute reputation on behalf of actors MUST NOT claim ownership of the resulting assertions.

---

## 5. Course Completion and Credential Status

### 5.1 Flow

```
Graded element submissions (persisted, passing)
    |
    v
claim_course_completion
    - rebuilds gradeable evidence from persisted passing submissions
    - binds the enrollment's frozen course snapshot (§5.2)
    - derives the completion Merkle root
    |
    +--> completion_claims row + learner self-claim VCs (§14.7)
    |
    +--> optional completion endorsements (§5.2)
    |
    +--> optional completion witness: when a Cardano chain provider is
         configured (`chain_providers` or `cardano.chain_endpoint` /
         `ALEXANDRIA_CHAIN_ENDPOINT`), a mint under the `completion` validator
         is queued; the observer records each observed mint in
         `completion_observations`, and auto-issuance signs a VC whose
         `witness` block carries the mint tx hash and validator script hash
    |
    v
Reputation recomputed for the subject (§4.5)
```

Assessment evidence stays on the device. What crosses the network is the signed VC, carried by the `vc-did`, `vc-status`, and `vc-fetch/1.0` protocols (§6.5).

A grade from a plugin can become a credential only when the installed manifest bytes and the executed grader bytes exactly match a plugin bundled with the signed app. Any plugin may grade practice work; this restriction applies until a policy-backed community grader path exists.

### 5.2 Completion Endorsement

Course-document format v2 can carry an author-signed `completion_policy`. The
policy fixes its format version, the exact authorized attestor DIDs and
Ed25519 keys, a distinct-attestor threshold, and bounded evidence
requirements. A completion endorsement signs canonical, domain-separated
bytes that bind the network, learner DID, stable course ID, exact course
document CID and format version, completion root, evidence identities and an
optional chain-witness transaction hash. The shared I/O-free verifier
(`alexandria_verify::course`) rejects unlisted or duplicate attestors and any
changed binding field.

New course publications emit v2 documents whose signed payload uses canonical
JSON and whose author DID must match the embedded signing key. Version 1
documents remain readable and retain their original signing bytes; they cannot
carry a completion policy. No policy means the completion is a learner
self-claim.

Each new enrollment freezes the verified course-document CID, published course
version, and canonical completion policy on its `enrollments` row. Completion
claims bind that snapshot, the learner, the root, evidence, network, and exact
enrollment. Policies come only from that exact author-signed document; stored
rows never create or widen authority.

The application can export the canonical endorsement request, sign it with an
authorized local instructor key, import an endorsement only after shared
verification, and report a distinct-attestor threshold. Accepted endorsements
are stored in `course_completion_endorsements`, one per (claim, attestor). An
imported endorsement arrives as its exact JSON text. That text is parsed as
strict bounded JSON before verification: 128 KiB, depth 8, 64 elements, 16
entries and 1024-byte strings, with no duplicate keys, unsafe numbers or
trailing bytes. The verifier crate publishes exact-byte endorsement vectors,
which the app import and an independent verifier check. The course composer
edits the policy for the next signed publication and blocks publication while
policy changes are unsaved. The learner completion surface exports the exact
request, imports one signed artifact at a time through the verifier, and
reports the accepted threshold. The instructor surface parses the request and
displays its network, learner, course CID/version, root, evidence, and optional
witness before enabling local signing. This is an explicit manual exchange; it
does not authenticate delivery or the person presenting the request;
authenticated addressed delivery remains implementation work. Endorsements
count toward a privilege only through a qualification policy's
accepted-course-endorsement route, which requires at least
`minimum_accepted_attestors` endorsers from that policy's accepted issuers
(§14.14.4).

### 5.3 Credential Status Authority

Credential status is issuer-bound. Revocation, suspension, and reinstatement
require the active profile to derive the same issuer DID named by both the
credential and its status-list row; no peer, committee, or DAO can change
another issuer's credential status. Revocation is permanent; suspension is
reversible by that issuer.

---

## 6. Peer-to-Peer Protocol

### 6.1 Overview

Alexandria uses libp2p 0.57.1 to build a decentralized P2P mesh where every user runs a local node. The protocol has 8 logical layers:

This section describes the **libp2p mesh only**. Content blobs and live tutoring
media travel over a second, independent stack (iroh + iroh-blobs + MoQ) with its
own relays, discovery and node identity — see
[`architecture.md`](./architecture.md#two-transports-and-which-does-what). Claims
about relay independence in this section apply to the libp2p side; iroh currently
falls back to relays operated by a third party.

The application also embeds a strict versioned network profile at
`src-tauri/resources/networks/preprod.json`. It is validated before profile
state opens and centralizes the network ID, Cardano magic, optional
`chain_providers` and `cardano_relays`, relay identities and
HTTPS registry origins, receipt issuers, stake-registry founder keys, bootstrap
resource digest, and optional service identities. Each local profile is
immutably bound to that network ID. The configured `protocol_namespace`
(e.g. `/alexandria/preprod`) scopes DHT provider-record keys and all 30 wire
protocol IDs across the app, relay, and monitoring services
(`p2p::protocols::WireProtocols`, with no unscoped fallback). In §6.4–§6.5
below, `{ns}` denotes the active profile's `protocol_namespace`.

| Layer | Name | Description |
|:-----:|------|-------------|
| 8 | Application | Tauri IPC commands, frontend events |
| 7 | P2P Events | PeerConnected, PeerDisconnected, GossipMessage, NatStatusChanged, RelayReservation, DirectConnectionUpgraded, GuardianNotified, ReviewNotification, SettingsSynced |
| 6 | Sync | Cross-device sync (encrypted, LWW) |
| 5 | Domain | Catalog, Evidence, Taxonomy, Governance, Profiles, Classrooms |
| 4 | Validation | Signature, Identity, Freshness, Dedup, Schema, Authority |
| 3 | GossipSub | 15 global topics + per-classroom dynamic topics, peer scoring, rate limiting |
| 2 | Transport | QUIC, TCP, Kademlia, AutoNAT, Relay, DCUtR, Connection Limits |
| 1 | Crypto | Ed25519, ML-DSA-65, X-Wing (ML-KEM-768 + X25519), AES-256-GCM, HKDF-SHA256, Blake2b-256, BLAKE3, SHA-256 |

All signed gossip messages are JSON-encoded, wrapped in a signed envelope, and published via GossipSub v1.1. Every signed sender identifies themselves with their Cardano stake address and `#key-ed25519` identity signing public key (§3.1) — bound on chain for privileged topics via `stake_pubkey_registration`.

### 6.2 Cryptographic Primitives

| Function | Algorithm | Usage |
|----------|-----------|-------|
| `blake2b_256(data)` | Blake2b, 32-byte digest | Message dedup, entity IDs, GossipSub message IDs |
| `blake3(data)` | BLAKE3 | Content addressing (iroh), VC integrity hashes, Merkle trees, genesis locators, safety route slots |
| `sha256(data)` | SHA-256 | Envelope signature pre-hashing, DID multihash, HKDF-SHA256 key derivation |
| `entity_id(parts)` | `hex(blake2b_256(parts.join("\|")))` | Deterministic IDs for courses, evidence, credentials |
| Ed25519 | RFC 8032 via `ed25519-dalek` | Gossip envelopes, classical VC proofs, document signatures |
| X-Wing (`AXW1`) | ML-KEM-768 + X25519 + HKDF-SHA256 + AES-256-GCM | Post-quantum hybrid public-key sealing to `#key-xwing` (`crypto::seal`: classroom snapshots, which carry the classroom group key, independent safety help packets/permits, shared-tablet family planner key, Sentinel holdout shares, pending notification intents) |
| AES-256-GCM | Authenticated symmetric encryption | Cross-device sync, guardian pairwise envelopes, independent safety `AXR1` replies, mobile vault |

### 6.3 Transports

| Transport | Address | Platform |
|-----------|---------|----------|
| QUIC v1 | `/ip4/0.0.0.0/udp/0/quic-v1` | Desktop, Android (omitted on iOS) |
| QUIC v1 (IPv6) | `/ip6/::/udp/0/quic-v1` | Desktop, Android (best-effort) |
| TCP + TLS + Yamux | `/ip4/0.0.0.0/tcp/0` | All platforms (TLS-only; Noise removed) |
| TCP + TLS + Yamux (IPv6) | `/ip6/::/tcp/0` | All platforms (best-effort) |
| Relay Circuit | Full relay multiaddr + `/p2p-circuit` | All (NAT traversal) |

### 6.4 Network Behaviour

Eight base libp2p protocols (including connection limits) plus eight request-response protocols (§6.5) compose `AlexandriaBehaviour`:

| Protocol | Version | Purpose |
|----------|---------|---------|
| Connection Limits | — | Bound total, per-peer, and pending connections (`p2p::connection_limits`) |
| GossipSub v1.1 | — | Topic-based pub/sub with peer scoring |
| Kademlia | `{ns}/kad/1.0` | Private DHT — peer discovery via relay bootstrap |
| Identify | `{ns}/id/1.0` | Peer info exchange, push listen addr updates |
| AutoNAT | — | NAT reachability detection |
| Relay Server | — | Circuit Relay v2 server |
| Relay Client | — | Circuit Relay v2 client (NAT traversal) |
| DCUtR | — | Upgrade relayed connections via hole punching |

### 6.5 GossipSub Topics

| Topic Path | Description |
|------------|-------------|
| `{ns}/catalog/1.0` | Course announcements |
| `{ns}/taxonomy/1.0` | DAO-ratified skill graph updates |
| `{ns}/governance/1.0` | Governance events |
| `{ns}/profiles/1.0` | User profile announcements (subscribed and scored; profile resolution uses `{ns}/profile-fetch/1.0`, with no inbound gossip persistence handler) |
| `{ns}/opinions/1.0` | Qualified field commentary and signed discussion threads/interactions |
| `{ns}/peer-exchange/1.0` | Known peer address propagation |
| `{ns}/vc-did/1.0` | DID announcements (§14.5); peers hash-verify the announced long-form `did:peer:4` document and envelope signer before caching in `key_registry` and retrying pending credentials (rotation fields are ignored) |
| `{ns}/vc-status/1.0` | The issuer's signed status list documents (§14.11.2) |
| `{ns}/vc-presentation/1.0` | Opt-in selective-disclosure presentation envelopes (§14.18) |
| `{ns}/pinboard/1.0` | PinBoard pinning-commitment observations (§14.12, §14.20.4) |
| `{ns}/plugins/1.0` | Community plugin announcements (subscribed and scored; no inbound gossip persistence handler yet) |
| `{ns}/plugin-attestations/1.0` | Reserved compatibility topic. It is subscribed and scored but has no inbound persistence handler and grants no credential authority. |
| `{ns}/sentinel-priors/1.0` | Ratified Sentinel adversarial-prior metadata |
| `{ns}/goal-templates/1.0` | DAO-ratified goal → skill-graph templates (exam/curriculum/job-role) |
| `{ns}/question-banks/1.0` | DAO-ratified assessment question banks |
| `{ns}/presence/1.0` | Online status of people who let everyone see their dot (see Online Status below) |

Until domain handlers consume verified committee outcome certificates (§10.2.1), the current implementation still subscribes to and validates the taxonomy, governance, Sentinel prior, goal-template, and question-bank topics, but its handlers reject every inbound message on them before any database read or write, so no rows, sync-log entry, or UI event result.

All 16 topics MUST be subscribed on node startup. In addition, eight
request-response protocols (libp2p `request-response` + CBOR codec)
run alongside the gossip mesh and are 1-to-1, not gossip topics:
`{ns}/vc-fetch/1.0` handles authority-respecting credential
pull (enabled when the node has a `Database` wired into its swarm
event loop); `{ns}/sync/1.0` carries AES-256-GCM-sealed
cross-device sync payloads between explicitly paired devices;
`{ns}/private-review/1.0` delivers private reviews; and
`{ns}/graph-fetch/1.0` serves a node owner's **public skill
graph** on demand. A graph-fetch request carries the `subject_did`
being asked for; a node answers `Ok(PublicSkillGraph)` only if it
owns that DID (matched against the device-local `identity.local_did`
setting), else `NotOwner`. The graph exposes every earned skill the
owner has marked public, flagging the subset they teach. There is no
DID→PeerId registry, so a fetch is broadcast across the requester's
connected peers and the first `Ok` wins; a same-DID call is served
locally (loopback). Handler + payloads: `p2p::graph_fetch`.

`{ns}/content-peer/1.0` lets two connected apps join the same iroh content
discovery topic. When Identify advertises support, a peer can send an empty
request. The response contains the iroh endpoint ID and UDP port when
available. For a direct IPv4 connection the receiver combines that port with
the address it observed. It never uses the circuit relay's address as the
provider's address. Provider announcements carry an endpoint ID and content
hashes. Receivers verify downloaded bytes and signed course documents before
importing a course. Older peers can still exchange catalog messages.

`{ns}/profile-fetch/1.0` serves a node owner's **public
profile** (username, display name, bio, avatar) addressable by DID or
by username. Private profiles answer `Private` by DID and `NotOwner`
by username so the username→DID binding never leaks. Handler:
`p2p::profile_fetch`.

`{ns}/username-reg/1.0` is client→relay only: a node submits
its signed username claim and the relay counters­igns a first-seen
receipt (see [`docs/username-registry.md`](./username-registry.md)).
Username uniqueness itself rides on Kademlia **records** (not a
request-response protocol) under
`SHA256("alexandria:username:v1:" + name)`, with batched Cardano
anchoring under metadata label 1698.

See §14 for the normative VC payload schemas carried by the
`vc-did`, `vc-status`, `vc-presentation`, and `pinboard` topics, and
by the `vc-fetch/1.0` request-response protocol.

#### Guardian Link Protocol

`{ns}/guardian/1.0` carries cross-user CBOR requests between a learner
and each linked adult. Before sending a link or pull request, the adult requires
a matching `SanitizedProtocol` response to its `SanitizedProtocol` probe. An
unsupported probe stops the exchange. The wire names are `NamedGuardianOffer`,
`SanitizedPush` and `SanitizedPull`. Updated peers reject the old `SanitizedLink`, `Link`,
`ActivityPush` and `ActivityPull` variants at decode time. Neither direction
falls back to a full-row snapshot.

**Pairing.** The learner chooses to create a single-use, seven-day invite.
It carries their DID, stake address, peer ID, dial addresses, optional display
name and a fresh 32-byte link key. A relay reservation is carried as the relay's
full circuit address, so a device that is not connected to that relay can dial
it; a relay-relative address in an older code is repaired before sending. The
adult enters the code and confirms on their device. Their device persists a
pending link and sends the invite hash, its identity and an adult-signed
guardian `RoleCredential` naming the learner. The request dials every invite
address as one attempt, which fails only when every address fails.
The learner's device verifies the credential and binds the offer to the adult,
peer, link and credential. Its first reply, `Acknowledged`, contains no notebook
metadata or activity. The account and its sharing permissions stay as they were.

In the learner's profile, the learner reviews the named adult and an example
of future learning updates. Declining consumes the offer. Confirming records
the decision on that device. The adult's next matching request must arrive
before the invite expires. The learner's device rechecks the credential and
atomically consumes the invite, stores the link and credential, activates a
pending account and sets the fresh-start boundary. The boundary records the
UTC link time and the revisions already present at completion. Earlier work,
including work done while the offer was pending, stays outside routine updates.

The sealed `Linked` reply contains the learner's DID, optional display name and
birthdate, and their current cover if saved. The adult opens it and activates
their own link in one transaction. Both sides persist pending state across
disconnects and restarts. Background sync retries the adult's exchange.
If a completion reply is lost, the same active peer, DID, invite hash and link
can retrieve the initial metadata again without moving the boundary. A denied
or expired invite is refused. Upgrading discards outstanding codes issued
before this confirmation protocol and preserves established links.

Each approval is sealed for its guardian link. A model connection (`ai_connection`) binds to
its endpoint. A `record_destination`, `org_grant` or `application` binds to a
digest of the exact request. An `application` request shows the guardian the
opening, the organisation, the answers and each credential, and its digest also
covers the full form and credentials that will be sent, so any change needs a
new request. It expires when the opening closes, if the opening has a closing
time. A grant carries its expiry. Scopes allow up to 64 courses,
grants up to 64 skills, and titles up to 200 characters.

The ward sends the request to every active guardian link. The first answer
matching a pending, unexpired request and its binding settles it. The ward
notifies the other guardians and can cancel a pending request. Any linked
guardian can withdraw an approval. When a guardian's link ends, what they
approved and has not happened yet is withdrawn too, and needs a new request.
The handler is the pure fn `handle_guardian_request(conn, peer_id, req)`
(unit-tested in `tests/guardian_e2e.rs` with real wallets and VC signing).

**Notebook cover.** Each active linked adult can receive the learner's current
`notebook_cover` in a sealed recipient payload. The adult checks that
`source_entity_id` matches the learner DID recorded on that link and keeps the
newest `occurred_at` revision as notebook metadata. A pending link shows the
default cover. Pausing stops cover updates, and resuming makes the current
cover eligible again. The cover data accepts only the following fields.

| Field | Accepted values |
|---|---|
| `cover_preset` | `paper_fox`, `garden`, `stars` |
| `accent_color` | `copper`, `teal`, `violet` |
| `chart_pattern` | `solid`, `striped`, `dotted` |
| `cover_story` | Up to 160 Unicode scalar values |
| `cover_image` | Optional base64 JPEG data URL, up to 44,000 bytes including the prefix |

The editor accepts JPEG, PNG or WebP files up to 12 MiB and crops the selected
image to a 144 × 180 JPEG thumbnail. On receipt, the adult validates the data
URL prefix, base64 encoding and JPEG start and end markers.

**What an adult receives.** The learner projects items separately for each
active link. Routine activity covers enrollments and their course metadata,
completed non-assessment learning elements, and classroom membership summaries.
A membership summary carries the classroom's ID and name (`classroom_name`),
the learner's role and display name there, and when they joined; the adult
shows "Classroom" when the name is missing.
Quiz progress cannot independently disclose a quiz title or score. Assessment
and submission outcomes require a non-practice disclosure locked for that
recipient before answering. The audience can be empty and cannot be widened
retroactively.

| Per-attempt scope | Fields available to that adult |
|---|---|
| `none`, practice or no entry | No outcome item |
| `outcome_only` | Outcome summary, identifiers, times and score or status, including pass/fail on graded assessments |
| `outcome_and_feedback` | Outcome fields plus available feedback and assessed Bloom level on graded assessments |
| `outcome_and_evidence` with learner-selected item counts | Score, topic and, when the grader recorded them, the number of items graded and the number that earned full credit. Only adults selected for this breakdown receive the counts. |
| Existing `outcome_and_evidence` without that selection | Feedback fields plus the credential ID on graded assessments when present |

Routine items exclude raw answers, submission bodies, in-progress retries,
private notes, goals and saved questions. An explicit `ShareItem` sends the
item title and summary, plus any selected learner words, help style or attachment
CID, only to the named links. The learner can select a paused adult. Other
adults receive no share item or notice. Guardian links, outbox entries
and received items stay outside device sync.

**Family planner.** From their own profile the learner selects a named planner
owner and previews a goal or response before sending it. On a remote active link,
the sealed request binds the planner purpose, link ID, fresh nonce and optional
learner choice. The adult checks the active link key and sending peer and applies
the choice to the learner identified by that link. The reply contains that
learner’s roles and goals, sealed with the reply purpose, same link and nonce.
The learner checks these fields and their active link revision before displaying
it. Retrying the same choice ID records the decision once.

On a shared tablet, each locally managed learner and planner owner use a
separate encrypted exchange. The learner opens their own profile, reviews the
adult’s proposal and confirms it. Their profile signs the choice for that
owner and queues it locally. When the adult next opens the planner, their
profile verifies the learner’s signature and records acceptance. A pending
choice can be declined if the proposal has changed. Guardian observations
remain adult-authored, and private learner goals stay in the learner’s profile.

**Delivery.** The learner queues projected items in `guardian_outbox` per link.
Before draining that link, it requires a nonce-bound, sealed
`CheckAccess` / `AccessProof` exchange with the adult and repeats the check
after an acknowledged access notice. Unconfirmed access holds the queue.
For each copy the sender reserves network capacity, then checks current local
authority, seals and dispatches in the same database operation. A pause or
revocation committed while the sender waited therefore applies before dispatch.
An `Unauthorized` reply holds that link's queue pending another access check.
The adult accepts routine pushes only on an active link and deduplicates items
in `guardian_activity_items` by link and idempotency key.

A pull proves possession of the link key with a sealed `pull:<link_id>`
marker. The learner checks its active link and returns a sealed projection for
that adult. The adult records its active link revision at dispatch and applies
the reply only if that revision is still active. Both push and pull payloads
must match the recipient's current `resume_from` value.

**Access changes.** Pausing drops that adult's pending routine copies and sends
a neutral `AccessNotice`. The optional reason stays on the learner's device.
Already delivered items remain with the adult. Creating or resuming a link
records a fresh boundary, including which items already existed within the
same clock second, so automatic updates skip earlier and paused-interval work.

The adult can revoke a link at any time. The learner can revoke on turning 18.
Local revocation discards that link's pending copies and persists
`revoke_pending`. Sync retries the sealed `Revoke` until the peer acknowledges
it. A reconnecting learner can also learn of revocation from the adult's
access proof before draining the queue. Other adults keep their own deliveries.
A minor returns to `pending_guardian` when a received revocation leaves no
other active guardian link.

**Legacy reads.** The guardian dashboard projects only allowlisted enrollment,
course and classroom fields from old `guardian_activity_rows`. It omits legacy
progress and submission rows, which lack the element type or disclosure
audience needed to release an outcome. New activity uses
`guardian_activity_items`. The same stream carries sealed `ApprovalRequest`, `ApprovalUpdate` and
`ApprovalAnswer` messages.

The `OnlineStatus` and `PresenceRules` requests carry online status and a
guardian's rules for it; see Online Status below.

#### Help requests on the guardian protocol

**Who can appoint a contact.** The network profile's
`safety_organisation_domains` lists the domains authorised to appoint independent
contacts. An empty or omitted list grants no appointment authority. The
organisation publishes its signing profile's short-form `did:peer:4` in its domain's
`_alexandria` DNS TXT descriptor. At each profile's next unlock, the app
retires appointments whose domain has been removed, before starting transport.
Reinstating the domain requires a higher signed revision to restore service.

**Provisioning.** The learner copies their profile and device code from **Get
help**, including before handover or activation. The recipient copies theirs
from **Safety contacts**. The organisation uses both codes and the recipient's
name to issue a signed appointment in **Safety contacts**. Issuing installs it
on the signing device. The recipient installs the code in **Safety contacts**.
The learner installs it on **Get help**, which verifies it belongs to that
learner and device. Use the same screens for signed updates and withdrawals.

The signature binds the network, purpose, organisation, recipient name, three
endpoints, revision, expiry and enabled state. The learner, recipient and
authority each need distinct DIDs and peer IDs. Family links, including paused
and revoked links, exclude linked adults from serving as an independent
recipient or authority. Revisions increase per domain and learner. Reinstalling
an identical current revision is idempotent. Issued appointments last 30 days.
Installation accepts an unexpired proof with at most 31 days remaining.
Withdrawal issues a higher, disabled revision. Queued requests remain bound to
their original revision and recipient.

**Reachability.** A linked adult can opt in to family help on an active or
paused link. Independent help requires a current, enabled appointment. A named
recipient becomes selectable for writing only after a successful authenticated
probe within the past 24 hours. The learner can test a selected route even
before activation using a temporary outbound-only transport when the ordinary
network is off. The authority and independent recipient must both be reachable,
using the signed dial addresses or an existing connection. With no tested
recipient, the page offers in-person help and the Child Helpline International
directory before asking for words. Opening the directory passes no profile or
request data. A learner who can reach only a family recipient also sees the
outside-help option.

For each independent probe, send or receipt query, the learner checks the
network domain list and the signer in the domain descriptor, cached for up to
one hour. The online authority seals a permit for that route revision and the
digest of the exact encrypted packet. The permit lasts at most 30 seconds and
expires with the appointment if sooner. The recipient verifies the learner
peer, current appointment, permit and packet before processing the action.

**Receipts.** A queued request starts as `waiting_for_connection`. Family help requests use the pairwise guardian link key. Independent help requests seal outbound packets and challenges per message with X-Wing (`AXW1`) to the recipient's `#key-xwing` key and embed a fresh random 32-byte per-exchange `reply_key`; delivery receipts (`safety receipt`) and authority permit replies (`authorised`) return inside an `AXR1` AES-256-GCM envelope bound to AAD `alexandria:safety:<kind>:v1\0<network_id>\0<route>\0<nonce>` and are accepted only after opening with that exchange's key and verifying the purpose and nonce. The recipient reports `delivered` after storing the words
and `seen` after opening the request. Listing the inbox leaves it unread.
Retries use the same request ID, and the receiving device stores one copy per
route and ID. A stopped or ineligible route shows `recipient_unavailable` for
unconfirmed delivery. A connection failure alone cannot confirm delivery.
Independent-only requests produce no family payload, feed item or guardian
notification. Directly addressed family requests appear in the receiving
guardian's notebook with discreet lock-screen copy.

#### Discussion Events on the Opinions Topic

The `discussion_version: 1` payload is carried inside the signed gossip
envelope (§6.6). Its network-bound JCS payload has its own Ed25519 author signature,
allowing another peer to relay the original event in a fresh outer envelope.
Post/comment creation IDs bind author, network, topic, parent, nonce, timestamp,
and content. Actions include post, comment, edit_post, edit_comment, delete,
vote (-1/0/1), and report. The inner signature must resolve to `actor_did`.

Creation and editing require topic-qualified, actor-subject credentials. Portable
signed credential bytes and optional course policy/binding/endorsement evidence
travel with the event and are independently verified by each receiving node.
Missing dependencies remain invisible in a bounded pending queue. Votes use one
row per item and DID, ordered by revision then event hash; identities are not
proof of unique people. Edits are author-only; deletion is an absorbing tombstone
and does not erase retained event history or other peers' copies. Reports are
signed public signals, not automatic moderation decisions.

A post, comment or edit MAY carry `actor_name`, the author's name snapshot
(`display_name`, and `username` only while the author's profile is public). It is
covered by the author signature, so only the author can set it. A receiver
refuses an event whose snapshot is not already in clean form (trimmed, at most 64
characters, no control characters; a canonical username). Older builds do not
accept events carrying the field.

The active profile relays batches of retained accepted events every 30 seconds.
This provides eventual replay from connected retaining peers, not guaranteed
centralized storage. Field-commentary `OpinionPayload` messages on the same
topic (payloads without `discussion_version`) take a separate handler that
requires a credential satisfying a pinned subject qualification policy (§14.14.4).

#### Online Status

Online status shows whether a person has Alexandria on screen now and, once
they leave, their last seen. Each sender's device decides what leaves it: the
message carries only what the sender's chosen format shows at that moment.

**Status message.** Every channel below carries the same JSON object, version
2. Unknown fields are refused at every level.

```json
{"v": 2, "did": "<sender short-form DID>", "sent_at": <unix seconds>, "state": <state>}
```

| `state.kind` | Fields | Meaning |
|---|---|---|
| `open` | `lapse`: `null`, or `{"format": "recently"}`, `{"format": "exact"}`, `{"format": "roughly", "day_ends", "week_ends"}` | Alexandria is on screen. `lapse` says how the last seen shows if heartbeats stop without a goodbye, taking the last heartbeat as the time the person left; `null` shows none |
| `away` | `seen`: `null` or a bucket | Left. `null` when the last seen is hidden or too old for the format |
| `withdrawn` | none | Forget my status |

A last seen travels as one bucket:

| `seen.bucket` | Fields | Sent for |
|---|---|---|
| `minutes` | `ago` (5 to 55, step 5), `day_ends`, `week_ends` | Roughly, under an hour since a 5-minute step |
| `today` | `day_ends`, `week_ends` | Roughly, earlier in the sender's calendar day |
| `this_week` | `week_ends` | Roughly, earlier in the sender's Monday-to-Sunday week |
| `recently` | none | Just "recently", under a day |
| `exact` | `at` (a whole minute) | Exact time, up to 30 days |

`day_ends` and `week_ends` are the ends of the sender's local day and week,
rounded down to a whole UTC hour. The sender works the bucket out again on
every send as it ages, and stops sending one once the format shows nothing. A
receiver with no newer status only coarsens a held bucket: minutes count up,
then become `today`, `this_week` and nothing at the ends the sender gave.

**Channels.** Who receives a status follows the sender's **Who sees my dot**:

| Choice | Channels |
|---|---|
| Everyone | `{ns}/presence/1.0` and each active guardian link |
| People I share with | Each classroom the sender belongs to, as an `OnlineStatus` meta event sealed under the classroom group key, and each active guardian link |
| Nobody | Nothing. One `withdrawn` goes to each channel reached before |

The presence topic is scoped by the network profile's `protocol_namespace`
like every other topic. Its payload is `{"status": <status>, "did_document":
<sender long-form DID>}` in a signed envelope (§6.6) with an empty stake
address. The envelope key MUST be the `#key-ed25519` of `status.did`, resolved
through the attached document. On a guardian link, the `OnlineStatus` guardian
request carries the status sealed under the link key, bound to the purpose
`guardian-online-status` and the link id. A sender that stops reaching a
channel sends it one `withdrawn`. On its first round after start, a device
treats every channel it could reach as reached before.

**Guardian rules.** For a supervised learner, the learner's own choices do not
apply. Each guardian sends a `PresenceRules` guardian request to the learner's
device, sealed under the link key and bound to the purpose
`guardian-presence-rules`, the link id, the rules and the time they were set.
The rules are an audience (`shared`, `guardian` or `nobody`) and a last seen
(`hidden`, `recently`, `roughly` or `exact`). Only the learner side of an
active link accepts them, and newer rules replace older. The guardian's device
retries undelivered rules every 30 seconds. The learner's device sends under
the narrowest rules across all its guardians (`nobody` < `guardian` <
`shared`; `hidden` < `recently` < `roughly` < `exact`). Until any rules arrive
it uses `guardian` with `hidden`. `guardian` reaches only the learner's own
guardian links. A supervised learner never uses the presence topic.

**Timing.** While on screen a device sends `open` every 45 seconds. A
receiver counts an `open` for 120 seconds after it was sent. Leaving the
screen sends `away` at once. While the app runs off screen it repeats its
last seen every 10 minutes.

**Receiving.** A receiver refuses a status when:

- `v` is not 2;
- `did` is not the channel's sender: the envelope signer on the presence
  topic, the sealing member on a classroom, the peer of the guardian link;
- `sent_at` is more than 5 minutes from the receiver's clock;
- `sent_at` is not newer than the status held for that DID;
- it repeats the held open or away state less than 5 seconds after the last
  one kept;
- the presence-topic payload exceeds 16 KiB.

A last seen no sender could have produced for that `sent_at` is dropped and
the rest of the status kept. A device ignores its own statuses. Statuses are
kept per DID on the receiving device only; they are never synced or included
in guardian payloads. A viewer who hides their own last seen is shown only who
is open now.

### 6.6 Message Envelope

Every signed message on the gossip mesh MUST be wrapped in a `SignedGossipMessage`:

```json
{
    "topic": "/alexandria/preprod/catalog/1.0",
    "payload": "<bytes>",
    "signature": "<bytes:64>",
    "public_key": "<bytes:32>",
    "stake_address": "stake_test1u...",
    "timestamp": 1740000000,
    "encrypted": false,
    "key_id": null
}
```

| Field | Type | Size | Description |
|-------|------|------|-------------|
| `topic` | String | variable | Namespaced GossipSub topic (`{ns}/...`) this was published on |
| `payload` | `Vec<u8>` | variable | JSON-encoded (or ciphertext) topic-specific data |
| `signature` | `Vec<u8>` | 64 bytes | Ed25519 signature over canonical bytes |
| `public_key` | `Vec<u8>` | 32 bytes | Sender's `#key-ed25519` identity signing public key (§3.1) |
| `stake_address` | String | ~60 chars | Sender's Cardano stake address (bech32) |
| `timestamp` | u64 | 8 bytes | Unix timestamp (seconds) of message creation |
| `encrypted` | bool | 1 byte | `true` when `payload` carries encrypted classroom/group bytes |
| `key_id` | `Option<String>` | variable | Optional group key identifier when `encrypted` is `true` |

The signature MUST cover ALL envelope fields (`p2p::signing::canonical_signed_bytes`):

```text
SHA-256(
    topic
    || timestamp_be_bytes
    || stake_address
    || u8::from(encrypted)
    || (0x00 if key_id is None else 0x01 || (key_id.len() as u64)_be || key_id)
    || payload
)
```

The `public_key` is the sender's `#key-ed25519` identity signing key (NOT the per-device libp2p peer key or CIP-1852 payment key) and is bound to `stake_address` on chain via `stake_pubkey_registration` for privileged topics (§3.1).

### 6.7 Validation Pipeline

Every incoming signed gossip message MUST pass through a 6-step validation pipeline. A per-peer token-bucket rate limiter (20 msgs/60s) is applied before the pipeline.

| Step | Check | Rejection Error |
|------|-------|-----------------|
| 1. Signature | Ed25519 verify over canonical bytes | `InvalidSignature` |
| 2. Identity | For privileged topics (taxonomy, governance, Sentinel priors, goal templates, question banks, and the reserved plugin-attestation compatibility topic), `(stake_address, public_key)` MUST appear in `stake_pubkey_registry` within the current validity window. Non-privileged topics skip. This check does not grant domain authority to the reserved topic. See [`docs/stake-pubkey-registry.md`](./stake-pubkey-registry.md). | `IdentityMismatch` |
| 3. Freshness | Timestamp within ±5 minutes of local clock | `TooOld` / `FromFuture` |
| 4. Dedup | Length-prefixed Blake2b-256 hash of `(topic, stake_address, timestamp_be, payload)` not in LRU cache (100,000 entries) | `Duplicate` |
| 5. Schema | Payload is strict JSON within the payload limits (64 KiB, depth 32, 4096 elements, 256 entries, 64 KiB strings) with no duplicate keys, integers outside ±(2^53−1), non-finite numbers or trailing bytes; topic handlers then decode the expected type | `InvalidPayload` |
| 6. Authority | Topic-specific permission checks in `MessageValidator` (non-empty `stake_address` on taxonomy); post-validation domain handlers (`p2p::inbound`) unconditionally reject taxonomy, governance, Sentinel prior, goal-template, and question-bank messages in all builds before any DB access (§6.5) | `Unauthorized` |

Before step 1, the envelope MUST decode as strict JSON within 64 KiB, depth 2, 65,536 array elements (the byte arrays), 16 entries and 1024-byte strings; otherwise it is a protocol violation. Unsigned peer exchange announcements are limited to depth 2, 64 addresses, 8 entries and 1024-byte strings. A receiver uses a peer exchange announcement only when the peer it names is the peer that signed it at the gossip layer, ignores any other (no forwarding, no score penalty for the forwarder), and bounds the dials it makes from one announcement and per minute.

The first failing step rejects the message. Validation outcomes MUST feed gossipsub peer scoring via `report_message_validation_result` — `Reject` on protocol-violation failures (signature, envelope parse, identity binding), `Ignore` on rate-limit drops, identity-check queue overflow, or unbound peer-exchange announcements, and `Accept` on success — so the source's per-topic `invalid_message_deliveries` score moves correctly.

### 6.8 Peer Scoring

#### 6.8.1 Global Parameters

| Parameter | Value | Purpose |
|-----------|-------|---------|
| Topic score cap | 100.0 | Max positive topic contribution |
| IP colocation weight | -10.0 | Anti-Sybil (same IP penalty) |
| IP colocation threshold | 3.0 | Peers on same IP before penalty |
| Behaviour penalty weight | -10.0 | Protocol misbehaviour |
| Decay interval | 1 second | Score decay tick |
| Retain score | 3,600 seconds | Remember scores after disconnect |

#### 6.8.2 Score Thresholds

| Threshold | Value | Effect |
|-----------|-------|--------|
| Gossip | -10.0 | Suppress gossip control messages |
| Publish | -50.0 | Suppress publishing to peer |
| Graylist | -80.0 | Drop all messages from peer |
| Accept PX | 5.0 | Trust for peer exchange |
| Opportunistic graft | 3.0 | Trigger grafting above median |

#### 6.8.3 Per-Topic Parameters

Fifteen of the sixteen signed topics carry per-topic scoring parameters; peer-exchange traffic intentionally bypasses scoring because its payload is unsigned. Five of the privileged-tier topics (taxonomy, Sentinel priors, the reserved plugin-attestation channel, goal templates, question banks) share the strongest `invalid_message_deliveries_weight = -50.0`, while governance carries `-30.0`. Plugin-attestation messages receive transport validation and scoring for compatibility, but the domain layer ignores them and they cannot authorize grading or issuance.

| Topic | Weight | First Delivery | Invalid Penalty | Invalid Decay |
|-------|--------|----------------|-----------------|---------------|
| **Taxonomy** | **1.0** | **5.0** | **-50.0** | **0.3** |
| **Goal Templates / Question Banks** | **1.0** | **5.0** | **-50.0** | **0.3** |
| **Sentinel Priors** | **1.0** | **4.0** | **-50.0** | **0.3** |
| **Plugin Attestations** | **1.0** | **3.0** | **-50.0** | **0.3** |
| Governance | 0.8 | 3.0 | -30.0 | 0.3 |
| VC layer (vc-did, vc-status, vc-presentation, pinboard) | 0.6 | 2.0 | -15.0 | 0.5 |
| Plugins | 0.4 | 1.5 | -15.0 | 0.5 |
| Catalog | 0.5 | 2.0 | -10.0 | 0.5 |
| Opinions | 0.4 | 1.5 | -20.0 | 0.5 |
| Profiles, Presence | 0.3 | 1.0 | -5.0 | 0.5 |
| Peer Exchange | *(no scoring profile — unsigned envelopes)* | | | |

Taxonomy and the active privileged-tier topics share the strongest invalid-message penalty because unauthorized publications on them can corrupt global state. The reserved plugin-attestation topic retains the same score profile until its coordinated protocol retirement. Authoritative values live in `src-tauri/src/p2p/scoring.rs`.

### 6.9 NAT Traversal

When behind NAT: (1) Circuit Relay v2 via relay peers — obtain `/p2p/<relay>/p2p-circuit` addresses, (2) DCUtR hole punching to upgrade relayed connections to direct. AutoNAT probes determine reachability with retry interval of 60 seconds and confidence max of 2.

The relay server serves as the bootstrap node and has no special protocol authority. It provides initial contact for Kademlia DHT bootstrapping and Circuit Relay v2.

---

## 7. Cross-Device Sync

### 7.1 Design

Sync runs over the 1-to-1 `{ns}/sync/1.0` request-response protocol (§6.5). Devices sharing an identity pair explicitly via a short-lived out-of-band `PairingCode` carrying a fresh CSPRNG 32-byte `shared_key` (`crypto::pairing`); payloads are encrypted with AES-256-GCM under that pairing key, and matching `stake_address` acts as a secondary identity guard. Having the same BIP-39 mnemonic alone cannot decrypt sync traffic without pairing.

### 7.2 Syncable Tables

| Table | Merge Strategy | Description |
|-------|---------------|-------------|
| `enrollments` | LWW (with active-status `enrolled_at` tie-break) | Course enrollment status |
| `enrollment_bookmarks` | LWW | Independent lesson bookmarks per enrollment |
| `element_progress` | LWW | Learning progress per element |
| `course_notes` | LWW | User's course notes |
| `app_settings` (`scope = 'sync'`) | LWW | Sync-scoped user preferences |

`SYNCABLE_TABLES` (`domain/sync.rs`) holds the four relational tables above, and `SyncPayload` carries them alongside `sync`-scoped `app_settings` rows, all Last-Writer-Wins. No append-only table ships.

### 7.3 Merge Strategies

**LWW (Last-Writer-Wins)**: Compare `updated_at` timestamps (ISO 8601 string comparison). Remote wins only if `remote.updated_at > local.updated_at` (strictly newer). Ties: local wins. Exception for `enrollments`: when `status == "active"` differs between remote and local, resolution compares `enrolled_at` (`started > local_start`, or `started == local_start && status != "active"`).

**Append-Only Union**: Insert if primary key does not exist. Never update or delete existing records. The merge helper is implemented but unused: no table in `SYNCABLE_TABLES` uses this strategy.

### 7.4 Sync Message Protocol

`{ns}/sync/1.0` uses a single bidirectional CBOR request-response exchange (`p2p::device_sync`):

- **`SyncRequest`**: `{ device_id, stake_address, sealed, pairing: Option<PairingHandshake> }` carrying an AES-256-GCM-sealed `SyncPayload { settings, tables }`.
- **`SyncResponse`**: `Ok { sealed, merged }` (returning the responder's sealed state plus merged row count), `Unauthorized`, or `Error(String)`.

### 7.5 Security

Table names are validated against an allowlist before use in dynamic SQL queries. Any table name not in `SYNCABLE_TABLES` is rejected.

---

## 8. Skill Taxonomy

### 8.1 Structure

Skills are organised in a three-tier hierarchy: Subject Fields → Subjects → Skills. Skills form a directed acyclic graph (DAG) with explicit prerequisite edges stored in `skill_prerequisites` (composite PK: `skill_id`, `prerequisite_id`). Non-prerequisite relationships (e.g., "related to", "builds on") are stored in `skill_relations`.

The DAG MUST be validated for cycles before inserting any prerequisite edge.

### 8.2 Interoperability

External taxonomy mappings (e.g. ESCO, O*NET) are an interoperability goal; the current `skills` schema does not yet carry ESCO or O*NET reference columns.

### 8.3 Taxonomy Governance

Taxonomy updates are committee-gated via the governance system and propagated over the `{ns}/taxonomy/1.0` GossipSub topic. All taxonomy changes are versioned (`taxonomy_versions`), and existing credentials remain valid across taxonomy versions. Backward-compatible parsing is required. The implementation has no local ratification path: the bundled public taxonomy is authoritative, and inbound taxonomy gossip is rejected before any database access (§6.5).

### 8.4 Content Ratification (Goal Templates & Question Banks)

Two further content types are DAO-ratified through the same committee-gated, versioned, gossip-propagated flow as taxonomy:

- **Goal templates** — exam / curriculum / job-role → ideal-skill-graph maps (`goal_templates`, versioned in `goal_template_versions`), propagated on `{ns}/goal-templates/1.0` under the `goal_template_change` governance category.
- **Question banks** — assessment question banks (`question_banks`, whose items live in `assessment_items`), propagated on `{ns}/question-banks/1.0` under the `question_bank_change` category. Answer keys and hidden test cases (`assessment_items.grader_private`) are held locally and **never** published in the ratified document or sent to a client.

Both follow propose → signed-vote → resolve → publish (content CID) → peers fetch + apply, mirroring taxonomy ratification. Bundled templates and banks ship with the app, labelled `taxonomy_version = 'bundled'`, so day-one offline use works.

**Implementation status**: there are no content proposal, ratification or apply commands, and inbound goal-template and question-bank version documents are rejected before any database access (§6.5). Bundled templates and banks are authoritative.

---

## 9. Query and Consumption Model

*Implementation status: §9.2–§9.5 define the target normative query types. The reference implementation currently exposes derived skill states (`get_derived_skill_state`, `list_derived_states`), filtered reputation queries (`get_reputation`), opt-in `TalentIndexRecord` exports (`domain::talent_index`), `{ns}/graph-fetch/1.0`, and `commands::hiring`; composite `SkillQuery` / `CompositeSkillQuery` / `ReputationConstraint` endpoints are not yet implemented.*

### 9.1 Query Principles

Consumers MUST: query by skill (not by identity), use thresholds (not rankings), and respect selective disclosure.

Consumers MUST NOT construct queries that rank individuals globally or that bypass learner disclosure preferences.

### 9.2 Skill Queries

```
SkillQuery {
    skill_id: string
    minimum_proficiency: ProficiencyLevel
    minimum_confidence?: number
}
```

The `minimum_confidence` field is OPTIONAL. When omitted, implementations SHOULD apply a platform-defined default threshold.

### 9.3 Composite Queries

```
CompositeSkillQuery {
    required: SkillQuery[]
    optional?: SkillQuery[]
}
```

A result MUST satisfy all entries in `required`. Entries in `optional` are RECOMMENDED for ranking but MUST NOT be used as exclusion criteria.

### 9.4 Reputation-Aware Queries

```
ReputationConstraint {
    role: instructor | assessor | author
    skill_id: string
    proficiency_level: ProficiencyLevel
    minimum_median_impact?: number
}
```

### 9.5 Query Results

A conforming QueryResult MUST include: `subject_id`, `matched_skills`, and `explanation`. The `explanation` field MUST provide a human-readable justification for the match. Implementations MUST NOT return opaque or unexplained scores.

### 9.6 Anti-Patterns

The following patterns are explicitly non-conforming: global rankings of individuals, hidden or opaque scoring mechanisms, and resume-style keyword inference in lieu of verified credentials.

---

## 10. Governance

### 10.1 Overview

Governance in Alexandria MUST be fully decentralised, meritocratic, and evidence-based. Decision-making authority SHALL derive from demonstrated expertise as measured by scoped reputation. Governance MUST NOT derive authority from seniority, wealth, or title.

### 10.2 DAO Structure

The governance hierarchy mirrors the platform's knowledge taxonomy. When a new Subject Field is created, the system MUST automatically instantiate a corresponding top-level DAO. Each Subject within a Subject Field MUST automatically receive its own Sub-DAO.

#### 10.2.1 Founding Genesis and DAO Identity

An active DAO MUST begin from a public, one-time founding-genesis document accepted by exactly seven independently controlled founding members. Its canonical core MUST contain the human-readable name and scope, protocol and rules versions, all seven member identifiers and their distinct identity, consensus, and governance public keys, five-of-seven receipt and outcome thresholds, the two-thirds proposal-approval fraction, a positive minimum eligible-voter turnout count, the initial qualification policy, and CometBFT activation parameters. The core MUST NOT contain a DAO ID or genesis hash.

Each listed founder MUST prove control of all three declared keys by signing the same domain-separated, JCS-canonical core bytes. Each member identifier MUST equal the short-form `did:peer:4zQm...` derived from that member's `identity_did_document`, whose `#key-ed25519` public key MUST match the member's declared `identity_public_key_hex`. Member identifiers, members, acceptances, issuer identifiers, and assessment-evidence identifiers MUST use their specified canonical ordering, and key material and signatures MUST use canonical lowercase encodings. A conforming verifier MUST reject missing, duplicate, reordered, reused, malformed, or invalid members, keys, and acceptances. Five operational signatures are insufficient to create a founding roster: all seven founding acceptances are required.

Every accepted value MUST have one reviewable spelling. The display name MUST be at most 256 UTF-8 bytes with no leading or trailing space, and MUST NOT contain control or format characters (including bidirectional overrides and zero-width characters), other invisible default-ignorable characters, private-use or noncharacter code points, or any whitespace other than an inner U+0020 space. Scope, version, assessment-evidence, and member identifiers MUST be non-empty printable ASCII without spaces, at most 128 bytes; accepted issuer identifiers follow the same rule with a 256-byte limit; and each qualification-policy list MUST contain at most 64 entries. The CometBFT chain ID MUST be at most 50 bytes of lowercase ASCII letters, digits, `-`, `_`, and `.`, beginning and ending with a letter or digit. Because JCS encodes numbers as IEEE-754 doubles, integers whose magnitude exceeds 2^53−1 MUST be rejected.

The genesis hash and DAO ID MUST both be the lowercase hex BLAKE2b-256 digest of `"alexandria/governance/genesis-core-id/v1" || 0x00 || JCS(core)`. Acceptances are excluded from this digest: Ed25519 signatures over identical bytes can differ, so re-signing an unchanged core MUST NOT produce a second DAO ID. The ID identifies a DAO only after the verifier has verified the complete canonical envelope, including all seven acceptances and their 21 key-control signatures; a claimed ID that does not match the core MUST be rejected. The canonical JSON envelope is the authoritative genesis artifact and MUST NOT exceed 256 KiB. Different cores, including cores with the same display name or scope, derive different DAO identities.

A client MUST explicitly pin the exact verified canonical envelope before treating the DAO or any descendant committee certificate as trusted. Discovery, sync, an application default or update, and optional Cardano anchoring MUST NOT automatically create, replace, or reset that local trust anchor. Pinning identical bytes again is idempotent. A different valid envelope over an already pinned core MUST NOT replace the stored bytes; the implementation accepts it without storing it and reports `newly_pinned: false` with `stored_envelope_differs: true`. Any other envelope under a pinned DAO ID MUST be rejected. An epoch of committee authority is obtainable only from a verified genesis, not from separately stored or deserialized epoch data.

#### 10.2.2 Portable Genesis Locators

A portable genesis locator is discovery metadata, not authority. It MUST NOT embed the founding-genesis envelope or cause automatic retrieval or pinning. Its encoded form MUST NOT exceed 2 KiB and MUST contain only:

- the genesis-derived, lowercase 64-hex DAO ID;
- the lowercase 64-hex BLAKE3 hash of the authoritative canonical JSON bytes; and
- between two and eight content-addressed retrieval locations, each on a distinct origin.

The accepted top-level forms are `alexandria://governance/genesis/<dao-id>` and `https://alexandria.ifftu.dev/governance/genesis/<dao-id>`. They carry one `content=<BLAKE3>` field and repeated `source=<location>` fields. Unknown or duplicate singleton fields, credentials, ports, fragments, whitespace, and non-canonical paths MUST be rejected. A source MUST be either the exact identifier `iroh://<BLAKE3>` or an HTTPS URL with the same expected digest in an unsent `#blake3=<BLAKE3>` fragment. An HTTPS source MUST use the `https` scheme on its default port and MUST NOT contain userinfo, an IP-literal host, a trailing-dot host, or a single-label or special-use/private-use name (such as `localhost`, `.local`, `.internal`, `.home.arpa`, `.onion`, `.test`, or `.example`). Sources are normalized (including host case, the default port, and RFC 3986 percent-encoding of the path and query) and counted by origin: the iroh network, or one HTTPS host. Two sources on the same origin, including different paths or spellings of one host, MUST be rejected, so one party cannot satisfy the two-source minimum alone.

Opening a locator MAY parse, normalize, and display these identifiers, but MUST perform no network access and MUST NOT mutate content or governance trust state. Retrieval requires a separate explicit user action and MUST fetch only the normalized sources of the reviewed locator: a client MUST NOT follow HTTP redirects or fall back to any other location recorded for the same content hash. The retrieved bytes MUST match the declared BLAKE3 digest, satisfy the founding-genesis size and canonicalization rules, verify every founding acceptance, and derive the locator's declared DAO ID. A client MUST then show the complete material trust facts, including all founder identifiers and keys, rules, thresholds, qualification policy, scope, activation data, the full DAO ID and equal core hash, and the BLAKE3 hash of the exact envelope bytes. Pinning requires a third explicit user action confirming the complete DAO ID and MUST persist the exact reviewed canonical bytes. QR codes encode only the normalized locator. Source concurrency, racing, and timeout budgets are implementation policy and remain subject to the performance profile; they do not weaken any verification or consent requirement. The implementation performs no blocking DNS lookup inside those budgets: reviewed hosts are checked without DNS, and its HTTP client's connect-time resolver rejects non-public addresses.

### 10.3 Elections

Top-level DAO elections MUST be held every four (4) years for all seats on the governing committee. Sub-DAO elections MUST be held annually for all roles.

### 10.4 Nominations

Nominations for all DAO committee elections MUST be automatic and reputation-based. Each nominee MUST disclose their full reputation proof history to the DAO membership prior to the election. Nominees MUST explicitly accept or decline through active consent. The system MUST NOT enroll any actor as a candidate without their recorded consent.

### 10.5 Proposals and Voting

Each DAO MUST accept proposals from its members. The proposal lifecycle proceeds through: Draft Stage (any member may submit; draft specifies minimum skill level to vote), Committee Review (committee must approve advancement to published state), Published Stage (all qualified members may cast a vote; skill-level gate enforced at vote time).

DAO membership is any actor who holds the relevant skill levels within the scope of that DAO. Membership MUST be computed dynamically from current credentials and MUST NOT be granted through manual assignment.

To participate in governance (open an election, nominate, accept a nomination, start/finalize voting, submit/approve/vote on proposals), an actor's stake address MUST be bound to its signing public key in the persistent `stake_pubkey_registry`. Peers verify this binding before accepting a gossiped governance action, and the local node refuses to produce one without it. The binding is established by a signed on-chain `stake_pubkey_registration` or a multisig-signed bootstrap snapshot.

The lifecycle above describes the target governance rules. The application has no local DAO, election, nomination, committee, or proposal actions and submits no governance transactions; inbound `{ns}/governance/1.0` events are rejected before any database access until verified committee certificates exist (§6.5). The DAO validators in `cardano/governance/validators/` (`dao_registry`, `dao_minting`, `election`, `proposal`, `vote_minting`) are deployed as preprod reference scripts but are not an authority path.

### 10.6 Spec Stewardship

The Alexandria specification SHOULD be governed by a neutral, public-interest body. The governing body MUST adhere to the following principles: open participation, transparent decision-making, and no proprietary extensions to core schemas.

### 10.7 Spec Evolution and Compatibility

All changes to this specification MUST be versioned. Breaking changes MUST require a major version increment. Existing credentials and ReputationAssertions MUST remain valid across version boundaries.

Implementations MUST: support backward-compatible parsing of all prior schema versions, ignore unknown fields safely, and fail explicitly on incompatible versions.

---

## 11. Decentralisation

### 11.1 Overview

Alexandria MUST avoid dependence on any single provider for content storage, credential verification, or identity management. Decentralisation applies across three domains: content distribution, credential anchoring, and identity.

### 11.2 Content Distribution

All learning content MUST be stored in the iroh content-addressed blob store (`iroh 1.6.0` / `iroh-blobs 0.105`) and addressed by BLAKE3 hash. Published course content MAY also be available via public URLs with local BLAKE3 caching. Content is propagated across the P2P network via the catalog GossipSub topic. Local blob serving is gated by `plugins::sharing::may_serve`.

Once published, content hashes are immutable. Content updates produce a new hash and a new version record.

**Teaching roster.** A signed course document MAY carry `teaching_roster`: the owner (the document's author) first, then the co-instructors from the owner-signed staff list, each with a DID, a role (`owner` or `co_instructor`) and the name snapshot they publish. Teaching assistants are never on it. The owner signs it with the rest of the document. A receiver MUST refuse a roster whose first entry is not the document's author with role `owner`, that names anyone twice or holds a second owner, holds an invalid DID, exceeds one owner plus the staff-list limit, or carries a name not in clean form. A profile marked private contributes its display name but never its username. Peers see a change to the teaching team when the course is next published. *Current transport caveat:* the iroh endpoint currently uses the `N0` preset (third-party relays and DNS discovery, with Cloudflare DNS fallback on iOS); self-hosted iroh relays are tracked separately from the self-hosted libp2p relay stack.

### 11.3 Credential Anchoring

**Blockchain & timestamping**: Cardano (Conway era) via pallas 0.35, local Phase-2 Plutus evaluation (`cardano::evaluate` via `uplc`), keyless multi-endpoint `ChainHttpClient` (`chain_providers` / `cardano.chain_endpoint` / `ALEXANDRIA_CHAIN_ENDPOINT`), and concurrent `pallas-network` Ouroboros N2N submission to `cardano_relays` (`cardano::relay_submit`); plus hash-only OpenTimestamps (`.ots` v1) receipts anchored to Bitcoin block headers (§14.12.3; currently verified and observed on import in `alexandria-verify` and `anchor_queue`, while app-initiated anchoring submits Cardano batches).

Credential integrity is anchored via the W3C-VC integrity-anchoring path (§11.3.1), which timestamps a verifiable hash of the canonical VC without publishing credential content. A credential is never itself a token (the completion witness in §5.1 is a separate mint). Reputation snapshots (§4.7) are `DerivedCredential` VCs and use the same anchor.

#### 11.3.1 VC integrity anchoring

The §14 Verifiable Credentials path anchors credential integrity on Cardano in batches. An issuer's node collects the integrity hashes `H(c)` of the credentials it issued, builds a Merkle tree over them (§14.12.3), and records the root in one transaction under metadata label `1697` (`ALEXANDRIA_ANCHOR_LABEL`), version 2:

```
{ 1697: { "root": <hex>, "leaf_count": <n>, "issuer_did": <did:peer:4zQm…>,
          "anchored_from": <ISO 8601>, "v": 2 } }
```

`anchored_from` is the earliest issuance time in the batch. `H(c)` is `blake3` of the JCS-canonical bytes of the VC with `proofValue` emptied (§14.23.2). The full credential is NOT stored on-chain. Anchoring is an integrity-timestamping mechanism; it neither creates nor transfers a token and does not replace the signature-based verification defined in §14.13. Version-1 records (one hash per transaction) are no longer written or read.

The `#key-ed25519` key committed in the issuer's `did:peer:4` MUST be a required signer of the anchor transaction, however it is funded, so the anchor is attributable to the DID itself. Only the issuer's own node anchors; a credential received from elsewhere is never anchored by its holder. A node flushes a batch once its oldest queued credential was issued six hours ago, or once 256 are queued. A batch is bound to its exact signed bytes before it is sent and is never rebuilt. It is replaced by a new batch only when it failed on chain or can no longer be included (the tip has passed its validity interval by a margin).

Each credential in a confirmed batch gets an **anchor receipt** (§14.12.3), kept beside the credential and exported in credential bundles (§14.20.5). A holder's node keeps the receipts that arrive with a bundle and looks their transactions up on the ledger.

**Funding.** The fee is paid by the **anchor sponsor** when the network profile names one, and by the issuer's wallet otherwise. The sponsor is a Plutus V3 spending validator (`anchor_sponsor`) holding the Alexandria treasury's anchoring funds, split across many UTxOs, so no node needs a treasury key. It is parameterised by a fee cap, a rate-limit window, a maximum validity-interval width (smaller than the window) and an m-of-n reclaim multisig. Its inline datum is `next_allowed` (POSIX ms). Its `Sponsor` redeemer passes only when:

- exactly one input is the script's and exactly one output returns to the script's address;
- the lovelace leaving the script is at most the fee cap and at most the transaction's fee, so it can pay the fee and nothing else, and the output keeps the input's native assets;
- the validity interval is finite, no wider than the maximum width, and starts at or after `next_allowed`;
- the output datum's `next_allowed` is the interval's lower bound plus the window;
- at least one key signed.

The validator never reads the anchor record: Plutus scripts cannot see metadata, and sponsored and self-funded anchors verify the same way. A spender gains nothing from the fee, so the worst a malicious node can do is spend `fee cap × pool UTxOs` per window. `Reclaim` passes with m-of-n reclaim signatures and recovers or moves the funds. A sponsored spend needs collateral from the issuer's own wallet, which the ledger takes only if the script fails. The sponsor's script hash, address, reference-script UTxO, parameters and the network's slot-to-POSIX offset are read from the network profile (`anchor_sponsor`, deployed in the bundled preprod profile); when a profile omits `anchor_sponsor` or no sponsor UTxO is spendable, issuers fund their own anchors. A batch that cannot be built or paid for stays queued with the reason; only a batch that failed on chain or expired counts toward a credential's attempts.

### 11.4 Decentralised Identity

The user's 24-word BIP-39 mnemonic IS their identity. Cardano payment (`m/1852'/1815'/0'/0/0`) and stake (`m/1852'/1815'/0'/2/0`) keys follow CIP-1852 via pallas-wallet, while all four `did:peer:4` identity keys (`#key-ed25519`, `#key-mldsa65`, reserve `#key-slhdsa192s`, and `#key-xwing`) derive independently from the BIP-39 seed via domain-separated HKDF-SHA256 (§3.1, §14.5). `#key-ed25519` serves as the classical credential/message signing key, and `#key-mldsa65` signs post-quantum credential proofs. The libp2p peer identity is derived **per device** by HKDF over the payment key plus a device-local secret (`device_id`), so the same mnemonic loaded onto two devices yields distinct `PeerId`s. The stake key signs `stake_pubkey_registration` transactions that bind the stake address to the gossip-envelope public key for privileged-topic authority (see [`docs/stake-pubkey-registry.md`](./stake-pubkey-registry.md)). There is no email, no OAuth, and no custodial wallet service.

### 11.5 Selective Disclosure

Learners MUST retain full control over which credentials and reputation data are disclosed to third parties. No query result SHALL include data from credentials or proofs that the learner has not explicitly chosen to disclose.

### 11.6 Standards Packages and Learning Records

Spec: [`learning-standards-spec.md`](learning-standards-spec.md).

**Package elements.** A course document element with `element_type` `package` carries one SCORM 1.2, SCORM 2004 or cmi5 package. Its content hash is the BLAKE3 hash of the archive's bytes, so every device computes the same hash. The course document format version is unchanged; a node that does not know the type shows the unknown-element notice. A package element carries no plugin, no plugin configuration and no grading data.

**Activity identifiers.** xAPI activity identifiers are DID URLs under the DID fixed in the course's identity, so they survive a change of owner, staff or visibility. Every segment after the DID is percent-encoded except the RFC 3986 unreserved characters:

```
course       = <creator DID> "/courses/" <course id>
element      = course "/elements/" <element id>
pkg activity = element "/packages/" <package hash> "/activities/" <activity id>
interaction  = pkg activity "/interactions/" <interaction id>
```

Identifiers are capped at 2083 characters; a longer package or interaction identifier falls back to a digest form. Actors are xAPI accounts under a fixed `urn:uuid` home page (`ACCOUNT_HOME_PAGE` in `alexandria_studio::xapi`), with names of at most 50 characters.

**Record scope.** `AccessRequest` and `GrantStatement` (`alexandria-verify` 0.9.0) carry an optional `records` scope: `course_ids` (1 to 64), `kinds` (`completion`, always included, and optionally `interaction`) and `account` (`home_page`, `name`). In a request the account is the organisation's proposal and may be absent; in a grant it is required and is the account the records carry. A grant names skills, records or both. An update MAY narrow the scope and MUST NOT widen it or change the account. The field is omitted when absent, so older statements keep their bytes. Shared vectors: `crates/alexandria-verify/tests/vectors/access/`.

**Record batches.** Under a record share the learner's app sends signed batches of statements to the organisation's hosted service at `POST /api/grants/{id}/records`. A request is `{batch, signature, subject_did_document}`, carrying the learner's long-form `did:peer:4zQm...:z...` document so a stateless verifier resolves `#key-ed25519` offline. The batch carries `format` `alexandria-record-batch/1`, the grant id, the learner's DID as `subject_did`, a fresh `batch_id`, `created` and the statements. The signature is Ed25519 by the learner's key over the ASCII format tag, one zero byte, then the JCS form of the batch, as for grant statements, and `created` must be within the clock skew grant statements allow. The service checks the batch against the grant: the grant is in force and shares records, every statement's actor is the grant's account, and every statement is inside the scope.

**Record export.** The activity log exports as two files: a JSON array of xAPI statements, and a signature file `{format, signer, signer_did_document, sha256, signature}` with `format` `alexandria-record-export/1`, the learner's short-form `did:peer:4zQm...` as `signer`, their long-form `did:peer:4zQm...:z...` document in `signer_did_document`, the statement file's SHA-256, and a base64url Ed25519 signature by `#key-ed25519` over the ASCII format tag, one zero byte, then the statement file's exact bytes. `alexandria_verify::record_export::verify` checks it. Shared vectors: `crates/alexandria-verify/tests/vectors/record-export/`.

---

## 12. Assessment Integrity (Sentinel)

### 12.1 Overview

Sentinel is a client-side anti-cheat system that monitors assessment integrity through multi-signal behavioral fingerprinting, native environment probes, and optional platform attestation. All behavioral processing happens on-device; raw behavioral data MUST NOT leave the client except under a learner-initiated appeal (§12.7).

### 12.2 Design Principles

1. **Privacy-first** — All behavioral data (keystrokes, mouse movements, video frames) is processed entirely on-device. Only numeric scores and categorical flags are stored and broadcast by default; a learner may optionally retain and release evidence from a `review` or `flagged` session to contest it (§12.7).
2. **Non-punitive by default** — Sentinel informs rather than punishes. A single flag sends a session to review; a credential-affecting outcome needs two independent channels over a certified threshold or a failed verification step. Only backend-recorded assistant use suspends.
3. **Measured before it counts** — Every signal is advisory until a reviewed certification admits it with an error rate measured on a labelled corpus. No certification is in force yet.
4. **On-device, no downloads** — All ML models run on-device with no model downloads or remote inference. The keystroke autoencoder, mouse-trajectory CNN, and gaze calibration MLP run in Rust on the `candle` framework; the face embedder is hand-written TypeScript (LBP histograms). Three frozen ONNX models — the paste classifier, YuNet face detector (dynamic frame resolution padded to a multiple of 32), and MiniFASNetV2 liveness detector — run via `tract` (pure Rust ONNX) with weights embedded at compile time (`include_bytes!`) and SHA-256 lockfiles, and no command replaces them at runtime.
5. **Incremental trust** — Behavioral profiles build over time. Consistency scoring activates after 10+ samples.

### 12.3 Signal Taxonomy

| Signal | Source | Type | Weight |
|--------|--------|------|--------|
| `typing_consistency` | Rule | 0-1 | 0.20 |
| `mouse_consistency` | Rule | 0-1 | 0.15 |
| `is_human_likely` | Rule | bool | 0.15 |
| `tab_switches` | Rule | count | 0.15 |
| `paste_events` / `pasted_chars` | Rule | count | 0.10 |
| `face_present` / `face_count` | Rule | bool/int | 0.15 (camera opted in) |
| `ai_keystroke_anomaly` | AI | 0-1 | advisory (0.05 in descriptive composite when enabled) |
| `ai_mouse_human_prob` | AI | 0-1 | advisory (0.05 in descriptive composite when enabled) |
| `ai_face_similarity` | AI | 0-1 | advisory (0.05 in descriptive composite when enabled) |
| `ai_paste_anomaly` | AI | 0-1 | advisory (0.05 in descriptive composite when enabled) |
| `gaze_offscreen_ratio` | AI | 0-1 | advisory |
| `liveness_real_prob` / `liveness_checks` / `liveness_spoof_checks` | AI | 0-1 / int | advisory |
| `app_switch` | Native | event | advisory |
| `display_count` / `external_display` / `split_screen` / `screen_captured` | Native | int / bool | advisory |
| `foreign_accessibility_services` / `adb_enabled` / `obscured_touches` | Native (Android) | int / bool | advisory |
| `hidden_overlays` / `overlay_windows_scanned` | Native (desktop) | int | advisory |
| `watched_processes` / `watched_categories` | Native (desktop) | int / list | advisory |
| `global_hotkeys` / `phantom_hotkeys` | Native (desktop) | int | advisory |
| `camera_device_virtual` | Rule | bool | advisory |

The client submits raw per-window features; the issuing device derives every score and flag from them, and a snapshot carrying any client-computed score or flag (including the retired `devtools_score`) is rejected. The weights build a descriptive composite score: relative coefficients divided by the coefficients actually present (`AI_ADVISORY_WEIGHT = 0.05` per enabled AI signal), so a missing optional signal contributes neither score nor denominator. The composite no longer decides a session's outcome, and AI signals remain advisory for outcomes. Response-process signals (time to first input against a reading floor, uniform relay lag, idle-then-burst, answer change after idle, gaze-down or second voice just before a response) and longitudinal divergence at grading are further advisory signals. Each signal's thresholds, the flag it raises, and that flag's severity are specified in [`docs/sentinel.md`](sentinel.md) (Signal Taxonomy, Flagging Logic); flag severity is authoritative on the issuing device, and an unknown flag counts as info.

### 12.4 ML Models

Four per-user models are trained on-device — three in Rust on the `candle` ML framework (`src-tauri/src/sentinel/keystroke_ae.rs`, `mouse_cnn.rs`, `gaze.rs`) plus the hand-written TypeScript LBP face embedder (`src/utils/sentinel/face-embedder.ts`). Three frozen models (`paste-v1.onnx`, `yunet.onnx`, `minifasnet-v2-80.onnx`) are embedded ONNX run by `tract`, each pinned by a SHA-256 lockfile under `src-tauri/resources/sentinel/`:

- **Keystroke Autoencoder** (4→8→4→8→4) — Digraph timing features, anomaly detection via reconstruction error. Requires 20+ samples. Threshold: 0.65.
- **Mouse Trajectory CNN** (Conv1D(3→8)→Conv1D(8→16)→Dense→Sigmoid) — 50-point segments with dx/dy/dt channels. Human threshold: 0.50. Conv layers use reservoir computing (random feature extractors).
- **Gaze Calibration MLP** (5→16→2, `candle`) — Per-user head-pose-to-screen gaze mapping.
- **Face Embedder** (LBP histograms, 4×4 spatial binning, 944-dimensional) — Cosine similarity for continuous identity verification. Match threshold: 0.70. Uses YCbCr skin-color segmentation.

### 12.5 Session Outcomes

Signals are grouped into independent evidence channels. Each window a signal fires adds its certified log-likelihood ratio to its channel; a signal without a certified ratio adds zero and is advisory. A session's status follows, in order:

- **Suspended**: assistant use recorded by the backend during an attempt (`in_app_assistant_during_attempt`, `mcp_call_during_attempt`). An interview-purpose session is `flagged` instead.
- **Flagged**: a failed verification step, or two channels over the trust profile's threshold.
- **Review**: any warning or critical flag, or one channel over threshold.
- **Completed**: anything else, once the session ends.

Status only moves up. Flag severity is authoritative on the issuing device, and an unknown flag counts as info in a channel of its own.

### 12.6 Trust Profiles, Assurance Levels, and Verification Rungs

At session start the issuing device locks the session to one trust profile: `core`, `attested` (core + device attestation), `camera` (core + camera) or `full` (core + both), the highest the device's attestation, capabilities, a camera benchmark, per-capability consent and the sponsor's policy floor permit. When a companion phone pairs with consent (over iroh ALPN `{protocol_namespace}/sentinel-companion/1`), `companion|...` is the first link of the commitment chain and `trust_profile|...` is folded on top of it; otherwise the trust-profile selection is the first link. A signal lost afterwards is recorded as degraded, never renegotiated, and a signal the profile does not include is recorded as not run.

Assurance levels form a three-rung device axis (`local` < `companion_attested` < `device_attested`; §14.9.5). `device_attested` requires platform attestation from the device running the attempt (iOS App Attest or Android Play Integrity; desktop cannot self-attest). `companion_attested` covers a desktop session backed by a paired attested phone; it never credits the `device_attestation` signal for `attested`/`full` trust profiles and never raises self-issued aggregation weight above `SelfAssertion`.

For assessment sessions, the verification rung records positive evidence independent of the device as a strict ladder: `none` → `process` (response-process signals observed over every served item, from the backend's draw) → `probed` (every follow-up probe on the learner's own answers satisfied, at least one of them asking a question the learner had not already answered) → `consistent` (the outcome agrees with the learner's own history on the skill) → `live` (a live segment in an interview held in Alexandria). Interview-purpose sessions bypass the ladder — their rung is `live` if a live segment was satisfied and `none` otherwise — and produce no coverage statement. Missing or skipped evidence leaves a session a rung lower and never counts against the learner; a failed probe flags the session.

Probe rules. A same-item probe (`reseed`: the item again with a new seed) still runs, and a failed one still flags the session, but it never earns `probed`: only an authored follow-up or variant, a plugin's own probe or a generated probe does. A probe's time limit is fixed by the item, never by the attempt's pace: the limit its author set, or else the response-process reading floor over its prompt and option text at its difficulty, times 4, plus 20 seconds, clamped to 15 seconds–5 minutes. Plugin probes keep the grader's time box; a generated probe gets the reading-floor default from its own text and the item's difficulty. In a hosted attempt (§14.9.7) a probe is another item on the same skill the candidate was never sent, drawn, timed and graded by the issuer; one answered after its limit fails.

A session reaches the credential through the `integrity` attestation block (§14.9.5), with the terminal status, the composite score, the profile, the rung and the coverage statement digest. Coverage statements and the measurement behind certified rates are specified in [`docs/sentinel.md`](sentinel.md) (Trust profiles, Verification rungs, Integrity Assurance).

### 12.7 Privacy Guarantees

These guarantees are architectural — they are enforced by the code structure, not by policy.

- Raw keystrokes never stored: Only anonymized timing features (dwell/flight in ms).
- Raw mouse coordinates never transmitted: Only deltas used for CNN features.
- Video frames and appeal evidence leave the device only on a learner-initiated appeal: LBP face embedding runs on a canvas element while frames cross in-process IPC to Rust for YuNet, MiniFASNetV2, and gaze in memory and are never written to disk by default. A `review` or `flagged` session's evidence (`camera_frame`, `keystroke`, `mouse`, `gaze`) may be retained on-device for 14 days at the learner's explicit choice, and released by them to contest the flag — see `sentinel.md` §Review and adjudication.
- AI model weights are not biometric data: Weights encode statistical patterns, not recoverable input data.
- Profile keyed to device: Profiles are device-specific.
- On-device behavioral processing: All behavioral processing happens on-device; only derived integrity assertions, attestation evidence (on hosted attempt close), or organisation interview check summaries leave the device when the learner explicitly submits them.
- Native environment checks return matches, not inventories: process and window enumerations stay in the backend (only watchlist matches and suspicious windows' owner and reason cross IPC, never titles); the shortcut monitor records only modifier combos and refuses text-entry chords; a camera's device label is never persisted.
- Device attestation carries no identity: the platform key is per-app, per-install, and the stored blobs bind a nonce and an app id, not a person. (When a companion phone pairs, its signed companion binding explicitly binds the learner's DID and the phone's iroh endpoint ID.)
- Consent is per capability: camera, microphone and companion phone are separate choices recorded on the session; none is enabled because the device has it.
- Voice checks in interviews are never recorded, transcribed or stored: only voice onset times and whether a second voice was present are used.
- Under a sponsor's `llm` probe policy, the skill and the text of the learner's chosen options leave the device for the sponsor's model connection, only with the learner's consent at attempt start; the item's prompt, other options and key never do.
- Monitoring cannot see a second person or a second device, and every coverage statement says so.

---

## 13. Threat Model

### 13.1 Reputation Gaming

**Threat**: Actors attempt to inflate reputation via low-signal instruction, collusion, or selective assessment.

**Mitigations**: Reputation inputs are credentials that verify now, are not revoked, and whose signed subject, skill and id match their row; stored rows are recomputed when those inputs change. Signature validity alone grants no privilege. Reputation (`evidence::reputation`) remains skill- and proficiency-scoped with distribution statistics and distinct-counterparty confidence, while §14.14 derived skill states additionally apply provenance/type weights, independence discounting, cluster caps, and issuer-inflation penalties.

### 13.2 Assessment Inflation

**Threat**: Instructors or assessors inflate scores to boost downstream reputation.

**Mitigations**: Assessment definitions are independent of the instructor. Sentinel integrity state (excluding issuer-signed or `device_attested` suspended/flagged sessions), §14.14 provenance/type weighting, §14.15.3 issuer-inflation z-score penalties, distribution variance visibility, distinct-counterparty confidence, exact bundled-grader byte binding, and issuer policy determine whether an outcome contributes trust or a privilege. Proficiency-derived privileges additionally require an accepted issuer under a pinned subject qualification policy (§14.14.4).

### 13.3 Sybil Attacks

**Threat**: Creation of multiple fake identities to manipulate attribution or governance.

**Mitigations**: Instructor reputation grows only from verified issuer-signed credentials over other subjects' claims (§4.5); self-issued and self-witnessed claims credit no instructor. IP colocation scoring in P2P layer (-10.0 weight above 3 peers threshold). Optional identity verification layers. Graph-based anomaly detection supported by data model.

### 13.4 Message Forgery

**Threat**: Forged or tampered gossip messages.

**Mitigations**: Ed25519 signatures on all 14 signed gossip topics (`peer-exchange` intentionally carries unsigned peer-info bundles verified at the gossip layer), covering all envelope fields (`topic`, `timestamp`, `stake_address`, `encrypted`, `key_id`, `payload`). 6-step validation pipeline with per-peer rate limiting.

### 13.5 Taxonomy Corruption

**Threat**: Unauthorized modification of the global skill graph.

**Mitigations**: Highest topic weight (1.0) and strongest invalid penalty (-50.0) in peer scoring. Privileged-topic identity binding at the validation layer (§6.7). Until handlers consume verified committee outcome certificates, every inbound taxonomy, governance, goal-template, and question-bank message is rejected before any database access (§6.5), so no single signer and no gossiped committee event can change local state.

### 13.6 Content Tampering & Post-Quantum Adversaries

**Threat**: Modification of course content or credential metadata, or harvest-now-decrypt-later / future quantum forgery against long-lived credentials and sealed payloads.

**Mitigations**: BLAKE3 content addressing (iroh) with immutable published hashes. Dual classical + post-quantum credential proof sets (`eddsa-jcs-2022` + `mldsa65-jcs-2024`, §14.12a), `#key-slhdsa192s` stateless reserve key in `did:peer:4` (§14.5.1), X-Wing (`ML-KEM-768 + X25519`) hybrid public-key sealing (`AXW1`, §6.2), post-quantum TLS key exchange (`rustls` `prefer-post-quantum`), hybrid `SLH-DSA-SHA2-192s` desktop update signatures (§15.1), and hash-only Cardano/OpenTimestamps anchors (§11.3).

### 13.7 Replay Attacks

**Threat**: Re-broadcasting valid but expired messages.

**Mitigations**: ±5 minute freshness window. Blake2b-256 dedup cache (100,000 entries, LRU eviction).

### 13.8 Assessment Fraud

**Threat**: Someone else taking assessments on behalf of the learner, or use of automated tools.

**Mitigations**: Sentinel behavioral fingerprinting (keystroke, mouse, face, gaze, liveness), client-side ML models, native environment signals (displays, overlays, watched processes, hotkeys, Android environment checks), response-process signals, follow-up probes, longitudinal consistency, live interview segments, platform device attestation (`device_attested` / `companion_attested`), hosted attempts with issuer answer custody (§14.9.7), and integrity-gated issuance (§14.9.5) carrying the session outcome and coverage statement inside the signed credential.

### 13.9 Key Theft

**Threat**: Compromise of wallet keys or mnemonic.

**Mitigations**: Per-profile encrypted vault — Stronghold (desktop) or AES-256-GCM + Argon2id (mobile), one vault per profile. 12-character minimum password for standard profiles (child/family profiles wrap a random 32-byte internal vault password with Argon2id under `AgeAppropriatePin` or `AdultAssisted` unlock). Vault files are private to the owning account on Unix desktops and stay out of phone backups. Wallet struct implements Drop with zeroization; Clone removed. Biometric session password auto-clears after 15 minutes. A stolen device exposes only the data of profiles whose passwords are also compromised; other profiles on the same device remain encrypted.

### 13.10 Credential Issuer Compromise

**Threat**: Theft of an issuer's signing key enables the attacker to mint arbitrary VCs in the issuer's name.

**Mitigations**: A `did:peer:4` cannot rotate (§14.5.3). A learner whose key is compromised starts a new identity; identity recovery is unspecified. An organisation removes the compromised key from its domain descriptor, which withdraws organisation backing from every credential that key signed while their signatures still verify. The compromised issuer SHOULD revoke affected credentials via the §14.11.2 status list while it still controls the key. §14.14.4 permits verifiers to downgrade the issuer weight for an issuer with a history of compromise or bad-faith revocation.

### 13.11 Status List Poisoning

**Threat**: An adversarial or compromised issuer flips valid credentials to revoked in the status list, de-platforming legitimate subjects.

**Mitigations**: Status lists MUST be issuer-signed (with all required suites) and monotonically ordered by signed `validFrom` timestamp (§14.11.2), so a reader can detect forgery and rollback. Subjects MAY retain pre-revocation evidence of good standing by caching signed status-list snapshots locally. Verifiers MAY downgrade issuer trust weight (§14.14.4) when observing statistically anomalous revocation rates from a given issuer.

### 13.12 Aggregation Gaming

**Threat**: An adversarial issuer floods the network with self-attestations, duplicate credentials, or inflated assessment scores to game the §14.14 trust score.

**Mitigations**: §14.15 anti-gaming controls — cluster-based Sybil cap (`κ_cluster`, §14.15.1), self-attestation type-weight floor (§14.15.2), same-DID independence discounting (§14.14.8), and issuer inflation z-score penalty (`p_I`, §14.15.3) — are enforced in aggregation (calculation version `1.6`). Multi-DID cluster inference (`aggregation::independence::cluster_issuers` is currently 1:1 per DID) and automatic re-issuance spam discounting (§14.15.4) remain follow-up work beyond explicit supersession (§14.11.4).

---

## 14. Verifiable Credentials Protocol

*This section defines the credentialing, attestation, verification, revocation, aggregation, and survivability model for Alexandria. It is normative.*

### 14.1 Purpose

The protocol is designed to satisfy the following properties:

1. Credentials MUST remain verifiable without Alexandria-controlled infrastructure.
2. Credentials MUST be non-transferable at the semantic layer.
3. Each credential MUST have exactly one primary issuer.
4. Multiple issuers MAY independently attest to the same skill, competency, or achievement.
5. System-level trust MUST be computed through aggregation, not assumed from any single credential.
6. The protocol MUST degrade gracefully if Alexandria ceases to exist.
7. The protocol SHOULD support privacy-preserving disclosure and future zero-knowledge extensions.

### 14.2 Design Position

#### 14.2.1 Why not NFTs as primary credentials

Primary credentials MUST NOT be modeled as freely transferable NFTs because transferability destroys the semantic meaning of educational attainment.

Let `C` be a credential and `O(C, t)` be the owner of `C` at time `t`. For an educational credential to be meaningful, the following invariant is required:

```
∀t: O(C, t) = S
```

where `S` is the credential subject. If transfer is allowed, then there exist times `t_1, t_2` such that `O(C, t_1) ≠ O(C, t_2)`. This violates identity-binding and invalidates the credential as proof of personal achievement.

Therefore, transferable NFTs MUST NOT be the source of truth for educational or skill credentials.

#### 14.2.2 Why not pure SBTs as the entire model

Pure soulbound-token systems are directionally useful but insufficient as a complete architecture because they typically fail one or more of: revocation flexibility, correction workflows, selective disclosure, portability across wallets and DID methods, and long-term resilience across infrastructure changes.

A credentialing protocol for Alexandria MUST support: issuance, verification, expiration, revocation, selective presentation, organisation key replacement (§14.5.3), and issuer continuity (or graceful issuer death).

Therefore, Alexandria adopts a VC-first architecture, optionally with SBT-like semantics at the presentation layer, but NOT as the canonical data model.

### 14.3 System Overview

The protocol consists of six layers:

1. **Identity Layer** — DID-based identifiers for issuers and subjects (§14.5).
2. **Credential Layer** — W3C-style Verifiable Credentials representing claims (§14.6, §14.7).
3. **Status Layer** — Expiration, revocation, suspension, supersession (§14.11).
4. **Anchoring Layer** — Optional public integrity anchors for timestamping and tamper evidence (§14.12.3).
5. **Aggregation Layer** — Deterministic reputation and confidence computation across multiple credentials and attestations (§14.14).
6. **Presentation Layer** — Wallet exports, recruiter APIs, selective disclosure (§14.18).

### 14.4 Core Entities

#### 14.4.1 Subject

The **Subject** is the entity about whom a claim is made. A Subject MUST be identified by a DID or DID-compatible identifier.

```json
{ "id": "did:peer:4zQmSubject..." }
```

#### 14.4.2 Primary Issuer

A **Primary Issuer** is the single authority that originates and signs a credential. Each credential MUST have exactly one primary issuer:

```
|PrimaryIssuer(c)| = 1
```

#### 14.4.3 Co-Signer

A **Co-Signer** is a reserved concept for an optional secondary signer endorsing a credential payload (`|CoSigners(c)| ≥ 0`). Co-signers MUST NOT replace or obscure the primary issuer. *Implementation status:* co-signer proofs are not yet implemented; the current `alexandria-verify` proof-set verifier rejects duplicate cryptosuites and rejects any recognized proof whose `verificationMethod` controller differs from `credential.issuer`.

#### 14.4.4 Verifier

A **Verifier** is any system or agent that evaluates a credential or derived skill state. A Verifier MUST be able to perform validation without dependence on Alexandria-controlled endpoints.

#### 14.4.5 Attestor

An **Attestor** is an issuer of lightweight attestations such as peer validation, instructor endorsement, employer feedback, or DAO endorsement. Attestations MUST be represented distinctly from formal credentials.

### 14.5 Identity Model

#### 14.5.1 DID Support

Alexandria uses four-key [DIF `did:peer:4`](https://identity.foundation/peer-did-method-spec/#method-4-short-form-and-long-form) as its sole DID method ([ADR 0010](./adr/0010-did-peer-4-four-key-identity.md)). Parsers and verifiers MUST reject legacy `did:key` and all other unrecognised DID methods outright.

Every identity builds a canonical JCS-encoded DIF `did:peer:4` Input Document (`@context`: `["https://www.w3.org/ns/did/v1", "https://w3id.org/security/multikey/v1"]`, max 32 KiB decoded) committing to four `Multikey` verification methods:

- `#key-ed25519` (`authentication`, `assertionMethod`): multicodec `0xed` (`0xed 0x01`), 32 B, multibase `z` (base58btc)
- `#key-mldsa65` (`assertionMethod`): multicodec `0x1211` (`0x91 0x24`), 1,952 B, multibase `u` (base64url-nopad)
- `#key-slhdsa192s` (`verificationMethod` only — reserve key; rejected for routine proofs): multicodec `0x1224` (`0xa4 0x24`), 48 B, multibase `u`
- `#key-xwing` (`keyAgreement`): multicodec `0x120e` (`0x8e 0x24`), 1,216 B (`1,184 B` ML-KEM-768 `||` `32 B` X25519), multibase `u`

Encoding follows DIF `did:peer:4`:

```text
encoded_doc = "z" + base58btc([0x80, 0x04] || compact_json_utf8)
hash        = "z" + base58btc([0x12, 0x20] || SHA2-256(encoded_doc.as_bytes()))
short_did   = "did:peer:4" + hash                       // 57 chars: did:peer:4zQm...
long_did    = "did:peer:4" + hash + ":" + encoded_doc
```

#### 14.5.2 Subject Binding

All credentials MUST be bound to a subject identifier. For credential `c` with subject `s`:

```
Subject(c) = s
```

This binding MUST NOT be alterable after issuance except through explicit supersession by a newly issued credential (§14.11.4).

#### 14.5.3 Issuer Keys

A `did:peer:4` short identifier is the SHA2-256 multihash commitment over its exact four-key document, always. There is no personal key rotation: no registry entry, gossip announcement or bundle can change which keys a `did:peer:4` resolves to. Verifiers resolve an issuer in strict order: (1) long-form `did:peer:4` in `issuer` directly (hash-checked), (2) short-form `issuer` with an attached `issuerDidDocument` (hash-verified against `issuer`; a tampered attachment rejects immediately without falling back to any store), or (3) short-form `issuer` via `VerificationStore::did_document` (fed by a bundle's `did_documents` or the local `key_registry (did, long_did)` cache, always hash-recomputed against `issuer`).

An organisation is identified by its domain: a DNS TXT descriptor (`alexandria-org/1`) lists one to eight short-form `did:peer:4zQm...` identifiers allowed to sign for it. The credential's issuer MAY be an object whose `id` is the signing key's DID and which carries the organisation's `name` and `domain`, covered by the proof. Organisation backing is checked against the descriptor, which the verifier resolves and supplies: `verified` (with the descriptor's name and domain), `key_not_listed`, `wrong_domain`, `invalid_descriptor` or `descriptor_not_supplied`. Backing never changes the verification result. An organisation rotates by editing its key list; removing a key withdraws backing from everything that key signed, while the signatures still verify as plain keys. See [ADR 0010](./adr/0010-did-peer-4-four-key-identity.md) (superseding [ADR 0007](./adr/0007-did-key-never-rotates.md)).

**Organisations named by listings.** A listing's `organisationIdentity` names a domain and the short-form `did:peer:4` the organisation signs with; anything else is ignored. The app binds the two only when that domain's descriptor lists the DID. Interview feedback counts as the organisation's only when its proof verifies against the descriptor of the opening's domain and its signer is the DID the listing named; a signer the domain lists that the listing did not name is shown as signed, signer not confirmed.

**Holder-signed requests to the hosted service.** Every request the app makes to Alexandria Cloud as the holder of a DID (the `/for/{did}` reads, evidence release and withdrawal, push device registration, hosted attempts, the interview room ticket) carries `x-alexandria-timestamp`, a fresh `x-alexandria-nonce`, `x-alexandria-proof` (the unpadded base64url Ed25519 signature by `#key-ed25519` over `METHOD\npath\ntimestamp\nnonce`) and `x-alexandria-did-document`, the holder's long-form `did:peer:4`. The service hash-checks the long form against the short DID the request is for and reads the key from it, so nothing about the holder is registered or stored. Signed bodies carry the long form the same way: `signer_did_document` on interview responses, offer responses and interview integrity results, and `subject_did_document` on record batches and talent-index presentations.

### 14.6 Credential Taxonomy

The system defines the following credential classes.

#### 14.6.1 FormalCredential

High-weight claim representing successful completion, competency demonstration, or institutionally recognised achievement. Examples: course completion, skill certification, competency badge, research-contribution validation.

#### 14.6.2 AssessmentCredential

Credential issued based on measurable evaluation. SHOULD include score, rubric version, and assessment method.

#### 14.6.3 AttestationCredential

Lightweight claim issued by peers, instructors, employers, or DAOs. MUST be weighted lower than formal credentials by default.

#### 14.6.4 RoleCredential

Credential asserting a governance role, teaching role, maintainer role, reviewer role, or evaluator role.

#### 14.6.5 DerivedCredential

A computed artifact representing system-level aggregation or reputation. A DerivedCredential MUST NOT be confused with source-issued credentials — it is a computation over source evidence, not a replacement for it (default aggregation type weight `0.00`).

#### 14.6.6 SelfAssertion

A learner-originated self-claim (e.g. from local completion or resume bootstrap). Receives the low `SelfAssertion` type weight (`0.25`, or `0.30` if `device_attested`) and never increments `uniqueIssuerClusters` (§14.14.5, §14.15.2).

#### 14.6.7 EntitlementCredential

A commercial Enterprise Edition license artifact. Carries no capability claim, is excluded from `VerificationPolicy::default().allowed_types`, and is pinned to type weight `0.00` so it can never influence skill aggregation.

### 14.7 Canonical Credential Structure

Each credential MUST conform to the following logical structure (note that skill claim properties are inlined directly on `credentialSubject` per W3C VC Data Model 2.0):

```json
{
  "@context": ["https://www.w3.org/ns/credentials/v2"],
  "id": "urn:alexandria:vc:<hex>",
  "type": ["VerifiableCredential", "FormalCredential"],
  "issuer": "did:peer:4zQmIssuer...",
  "issuerDidDocument": "did:peer:4zQmIssuer...:z...",
  "validFrom": "2026-04-13T00:00:00Z",
  "validUntil": "2028-04-13T00:00:00Z",
  "credentialSubject": {
    "id": "did:peer:4zQmSubject...",
    "skillId": "skill:logistics.network_optimization",
    "level": 4,
    "score": 0.87,
    "evidenceRefs": ["urn:uuid:evidence-1", "urn:uuid:evidence-2"]
  },
  "credentialStatus": [
    {
      "id": "https://cloud.example/status-lists/did:peer:4zQmIssuer.../3#270",
      "type": "BitstringStatusListEntry",
      "statusPurpose": "revocation",
      "statusListIndex": "270",
      "statusListCredential": "https://cloud.example/status-lists/did:peer:4zQmIssuer.../3"
    },
    {
      "id": "https://cloud.example/status-lists/did:peer:4zQmIssuer.../3#271",
      "type": "BitstringStatusListEntry",
      "statusPurpose": "suspension",
      "statusListIndex": "271",
      "statusListCredential": "https://cloud.example/status-lists/did:peer:4zQmIssuer.../3"
    }
  ],
  "termsOfUse": {
    "policyVersion": "1.0",
    "usage": "verification-permitted"
  },
  "integrity": {
    "sessionId": "isess_...",
    "status": "completed",
    "integrityScore": 0.91,
    "criticalCount": 0,
    "warningCount": 1,
    "assuranceLevel": "local",
    "answerCustody": "device",
    "generatedAt": "2026-04-13T00:00:00Z",
    "trustProfile": "camera",
    "verificationRung": "probed",
    "coverageStatementDigest": "blake3:...",
    "signalsRun": ["core", "camera"],
    "signalsDegraded": ["camera"],
    "signalsNotRun": ["device_attestation"],
    "cameraCoverage": 0.95,
    "probe": { "outcome": "satisfied", "policies": ["authored"], "satisfied": 2, "failed": 0, "skipped": 0 }
  },
  "relatedResource": [
    {
      "id": "https://cloud.example/coverage-statements/blake3:...",
      "digestSRI": "sha256-...",
      "mediaType": "application/json"
    }
  ],
  "proof": [
    {
      "type": "DataIntegrityProof",
      "cryptosuite": "eddsa-jcs-2022",
      "created": "2026-04-13T00:00:00Z",
      "verificationMethod": "did:peer:4zQmIssuer...#key-ed25519",
      "proofPurpose": "assertionMethod",
      "proofValue": "z..."
    },
    {
      "@context": ["https://www.w3.org/ns/credentials/v2"],
      "type": "DataIntegrityProof",
      "cryptosuite": "mldsa65-jcs-2024",
      "created": "2026-04-13T00:00:00Z",
      "verificationMethod": "did:peer:4zQmIssuer...#key-mldsa65",
      "proofPurpose": "assertionMethod",
      "proofValue": "u..."
    }
  ]
}
```

The envelope is a W3C Verifiable Credentials Data Model 2.0 credential. It
declares only the W3C v2 context; Alexandria's own terms (`skillId`, `level`,
`score`, `evidenceRefs`, `integrity`, `witness`, `issuerDidDocument`, the credential classes) resolve
through that context's issuer-dependent default vocabulary, so a JSON-LD
processor expands the document without fetching anything that is not a W3C
document. The `proof` field is a W3C Data Integrity proof set carrying both
`eddsa-jcs-2022` and `mldsa65-jcs-2024` (§14.12a). `credentialStatus` is one Bitstring Status List entry or a list;
Alexandria issues a revocation entry and a suspension entry at adjacent indexes in the same list
(§14.11). `issuer` is the DID string, or an object with the DID as `id` (§14.5.3).

`relatedResource` names the coverage statement again, at
`{status host}/coverage-statements/{digest}` (or
`urn:alexandria:coverage-statement:{digest}` without a status host), with a
`digestSRI` over the statement's bytes. A verifier MUST reject a credential
whose `relatedResource` names a statement other than the assertion's
`coverageStatementDigest` (`coverageStatementMismatch`). Every statement text
ever published stays resolvable offline from the verifier library's registry.

`evidence` (VC Data Model 2.0) carries at most one `DeviceAttestationEvidence`
entry when the session ran on an attested device or was backed by a companion
phone (§14.9.5). A role credential carries an `AssessedCredentialEvidence`
entry naming the credential it was issued on (§14.9.6), or, when it was issued
from a hosted attempt, a `HostedAttemptEvidence` entry naming the attempt
(§14.9.7). The example above, from a desktop without a companion phone,
carries none.

The optional `integrity` block is the **Sentinel integrity attestation** (§14.9.5). When present it is part of the signed envelope — the proof covers it, so the issuer attests to the figures and a verifier reads how the credential was earned, not merely that it was issued. Absent on credentials not backed by a monitored assessment session.

### 14.8 Required Credential Fields

Each locally issued credential MUST include: `id`, `type`, `issuer`, `validFrom`, `credentialSubject.id`, `proof`. (External W3C VC Data Model 2.0 credentials without `id` are accepted by `alexandria-verify` during standalone verification, though local storage and receipt require an envelope `id`.)

Formal and assessment credentials SHOULD include: `validUntil`, `credentialStatus`, claim metadata, evidence references, and rubric or evaluation metadata where relevant.

### 14.9 Issuance Rules

#### 14.9.1 Single Primary Issuer Rule

A credential MUST have exactly one primary issuer:

```
∀c: |Issuer(c)| = 1
```

This is required to preserve revocation clarity, provenance, and accountability.

#### 14.9.2 Same Skill, Multiple Independent Issuers

The same underlying skill or competency MAY be attested by multiple issuers. For a skill `k`, subject `s`, and issuer set `I`, there exist credentials `c_1, c_2, …, c_n` such that:

```
Skill(c_i) = k,  Subject(c_i) = s,  Issuer(c_i) ≠ Issuer(c_j) for i ≠ j
```

These credentials are independent attestations, not duplicates of a jointly owned truth.

#### 14.9.3 Co-Signed Credentials

Co-signed credentials are a reserved future extension. When supported:

- the primary issuer MUST remain explicit
- each co-signer MUST supply its own proof
- verifiers MAY consider co-signers in trust scoring

*(Current `alexandria-verify` rejects proofs whose `verificationMethod` controller differs from `credential.issuer`.)*

#### 14.9.4 Issuance Preconditions

Before issuance, the issuer MUST verify:

1. subject DID validity
2. claim schema validity
3. evaluation completion if assessment-based
4. evidence integrity
5. policy compatibility
6. issuer authorization to issue that credential type

#### 14.9.5 Integrity-gated issuance (Integrity→VC bridge)

A credential MAY be bound to a Sentinel integrity session at issuance. The request (`IssueCredentialRequest`) carries:

- `integrity_session_id` — the `integrity_sessions.id` whose terminal state backs the assessment.
- `integrity_policy` (optional) — an issuance gate evaluated against that session.

When a session is bound, the issuer summarises its terminal state into the `integrity` attestation block (§14.7) and embeds it in the signed envelope. Every field is re-derived from the session at issuance, never copied from stored client text. The block carries:

| Field | Meaning |
|---|---|
| `sessionId` | The bound `integrity_sessions.id` |
| `status` | Terminal session status: `completed`, `review`, `flagged` or `suspended` (§12.5) |
| `integrityScore` | Descriptive composite score in `[0,1]`, when the session recorded one |
| `criticalCount`, `warningCount` | Flag counts by severity |
| `assuranceLevel` | The device axis, below |
| `answerCustody` | Who held the answers during the attempt: `device` (the candidate's device) or `issuer` (the answers never left the issuer). The device always writes `device`; only an issuer writes `issuer`, for a hosted attempt (§14.9.7). Absent reads as `device` |
| `commitmentRoot` | Terminal root of the session's commitment chain |
| `generatedAt` | Issuance time |
| `trustProfile` | The profile the session was locked to: `core`, `attested`, `camera` or `full`. Absent when the session never selected one |
| `verificationRung` | The verification axis: `none`, `process`, `probed`, `consistent` or `live` (§12.6) |
| `coverageStatementDigest` | `blake3:` digest of the coverage statement for this profile and rung: what was checked, what was not, platform ceilings and certified error rates. Every statement states that monitoring cannot see a second person or a second device |
| `signalsRun` | Signal sets the profile ran: `core`, plus `device_attestation` and `camera` where included |
| `signalsDegraded` | Signals the profile ran that were lost: `camera` when camera coverage was incomplete, `device_attestation` when the stored attestation no longer verifies |
| `signalsNotRun` | Signal sets the profile does not include |
| `cameraCoverage` | Fraction of committed windows that carried camera checks, in `[0,1]`; `0` with no windows. Present only when the profile includes the camera, and absent from assertions issued before the field existed |
| `probe` | When a probe step ran: `outcome` (`failed` if any failed, else `satisfied` if any, else `skipped`), the `policies` used, and `satisfied` / `failed` / `skipped` counts |

The profile, rung, digest, signal lists, camera coverage, probe summary and answer custody are optional and omitted when empty. A verifier that re-serialises the typed credential to check its proof must know these fields, or it drops them and the proof fails (see the trust-profiles spec Notes on the `alexandria-verify` release).

`assuranceLevel` is one of:

- `"local"` — privacy-first default. Figures are device-reported; under this level a determined attacker could suppress flags, so verifiers SHOULD weight `local` attestations accordingly.
Levels form a ladder, `local` < `companion_attested` < `device_attested`:

- `"companion_attested"` — a desktop session backed by the learner's own attested phone, joined as a companion. A genuine app on the learner's phone was present and attested during the session; nothing is claimed about the desktop or what it showed.
- `"device_attested"` — the attempt ran in the attested app on the attested device: the issuing device's statement that it re-verified, at issuance, a platform attestation bound to the session: Apple App Attest (an attestation object chaining to Apple's App Attestation Root CA over the session nonce, plus an assertion by the attested key over the terminal `commitmentRoot`) or Google Play Integrity (a classic token for the session nonce, decrypted and verified with the developer's response keys, requiring `PLAY_RECOGNIZED` and `MEETS_DEVICE_INTEGRITY`). The platform vouches that an unmodified build of the app on a genuine device produced the session; it does not vouch for the person. A desktop cannot attest itself (App Attest reports unsupported on every Mac) and never reaches this level.
- `"anchored"` and `"high_assurance"` — reserved for a snapshot-commitment root anchored with a timestamp and immutability proof, and for an independently witnessed session. The implementation has no verified path to either, and a policy requiring a reserved level refuses issuance.

The session nonce is `SHA-256("alexandria-device-attest-v1" ‖ 0x00 ‖ session_id ‖ 0x00 ‖ started_at)`. A stored level is never copied into a credential: the issuer recomputes the nonce and re-verifies the stored attestation, and embeds `"local"` when it does not verify. A companion phone's attestation is credited, as `companion_attested`, only when its binding names the issuing profile's own learner DID.

`assuranceLevel` is the issuing device's word. What a verifier relies on is the **verified assurance level** it establishes from the credential's `DeviceAttestationEvidence` entry, with trust inputs it supplies (Apple root, app identifiers, Play Integrity response keys). The entry is *credential-bound* when the platform signed the credential's binding digest, `SHA-256(JCS({tag: "alexandria-attestation-binding-v1", commitmentRoot, subject, claim, integrity}))` (an App Attest assertion by the session's key, or a Play Integrity token with the digest as nonce), and *session-bound* when it carries only the session's own attestation. The issuer obtains credential-bound evidence at issuance, asking a companion phone over the link when one backs the session, and falls back to session-bound when it cannot. The verifier reports `attestation` as `not_supplied`, `verified_credential_bound`, `verified_session_bound`, `unverifiable` (no trust inputs for that platform) or `invalid` with a reason code; invalid evidence rejects the credential. A verified outcome carries `companion: true` (omitted while false) when the entry has a companion binding. `verifiedAssuranceLevel` is `companion_attested` for verified credential-bound evidence with a companion binding, `device_attested` for verified credential-bound evidence without one, and `local` otherwise. See [ADR 0006](./adr/0006-checkable-integrity-evidence.md).

The `integrityPolicy` (`IssuancePolicy`, snake_case fields) bounds are each optional:

| Bound | Refuses issuance when | Code |
|---|---|---|
| `required_answer_custody` | The credited answer custody is below it (`device` < `issuer`). `issuer` is credited only on a role credential from a hosted attempt, an assertion stating `issuer` beside a `HostedAttemptEvidence` entry that says the issuer held the answers and graded (`evaluate_hosted`); `evaluate` and `evaluate_assessed` credit `device` whatever the assertion states, since anyone, a candidate with a second key among them, can sign an assertion stating `issuer` | `custody_below_required` |
| `pass_mark` | The assessed score is below the minimum fraction in [0,1] (default 0.7 when omitted), or the score is missing or invalid. The evaluator reads the skill claim, hosted attempt or assessed credential evidence for the corresponding issuance path. | `score_below_pass`, `no_score` |
| `require_clean` | The status is not `completed` | `not_clean` |
| `min_integrity` | The composite score is below it, or absent | `integrity_below_minimum`, `no_integrity_score` |
| `max_critical`, `max_warning` | A flag count exceeds it | `too_many_critical`, `too_many_warnings` |
| `required_assurance_level` | The verified assurance level is below it on the ladder. A minimum: `local` is met by every credential, `companion_attested` by verified credential-bound evidence with or without a companion binding, `device_attested` only by verified credential-bound evidence without one, reserved levels never | `assurance_below_required` |
| `min_trust_profile` | The session's profile does not include every signal set the floor names (`camera` does not meet an `attested` floor). A signal counts when it is in `signalsRun` and not in `signalsNotRun` or `signalsDegraded`, with two refinements: a degraded camera still counts when `cameraCoverage` is from 0.9 to 1, and device attestation also needs evidence that verifies, credential- or session-bound, from the device the attempt ran on (companion evidence never credits it) | `trust_profile_below_floor` |
| `min_verification_rung` (the required rung) | The credited rung is below it. A stated `probed`, `consistent` or `live` is credited only beside a probe step whose outcome is `satisfied` with `satisfied > 0`, `failed = 0` and `skipped = 0`; otherwise the rule credits `process`, and the refusal names the credited rung | `rung_below_minimum` |
| `probe_policy` | A policy other than `none` did not run, or a probe failed. A skipped probe is accepted; require a satisfied one with `min_verification_rung: probed` | `probe_policy_not_run`, `probe_failed` |

The rule is judged over verifier-visible facts only (the policy, the integrity assertion and the attestation outcome) by one function, `alexandria_verify::policy::evaluate`, in the table's order (custody, pass mark, status, integrity score, flags, assurance, floor, rung, probes; custody first, since no retake of the same kind of attempt can meet it), so an issuing device, a hosted service and a candidate's picker reach the same answer. The issuing device additionally judges the floor when the attempt starts and refuses unless the two judgements agree. `probe_connection_id` names the model connection that writes generated probes under the `llm` policy; it is not judged at issuance. The camera coverage bound of earlier revisions (`minCameraCoverage`) is removed: coverage is now a property of the `camera` and `full` profiles. If **any** set bound is violated, issuance MUST be refused (no credential is minted); the issuer returns the first violated bound. A policy without a bound session is a request error. A bound session without a policy embeds the attestation but gates on nothing.

This makes a "trusted" credential one that was only minted when the assessment behind it satisfied the sponsor's integrity rules, with the evidence travelling inside the signed credential for any verifier to check.

#### 14.9.6 Role assessments (enterprise sponsorship)

An **organization** (sponsor) defines **role assessments** that map a job description to a backing assessment plus an issuance gate, so completing the assessment yields a trusted, role-specific credential:

- `Organization` — `{ id, name, owner_address, did? }`. The sponsor's admin identity (stake address) owns the org.
- `RoleAssessment` — `{ org_id, role_title, job_description, course_id?, skill_ids[], issuance_policy, required_assurance_level }`. The `issuance_policy` is the §14.9.5 `IssuancePolicy`; `required_assurance_level` is folded into it at issuance.
- `AssessmentAttempt.role_assessment_id?` — the published role a learner chose to assess for, fixed at the first start and reported back on resume. Learners list candidate roles with `assessment_open_roles(skill_id)`; sponsors list a role's attempts with `list_role_attempts(role_assessment_id)` and issue from one.

`issue_role_credential(role_assessment_id, subject, integrity_session_id)` is the keystone: it loads the role's policy, folds in the required assurance level, and issues a `RoleCredential` (claim `{ role: role_title, scope: org_name }`) through the §14.9.5 gated pipeline — so the role credential is refused unless the bound integrity session satisfies the sponsor's rules, and carries the integrity attestation for verifiers. Issuance first requires that the session belongs to a graded, passed attempt for that role made by the named subject. When that attempt has its own `AssessmentCredential`, the role credential carries an `AssessedCredentialEvidence` entry naming it by id and integrity hash, with the attestation outcome and verified assurance level found for it, and the policy is judged from that entry (`policy::evaluate_assessed`). Candidates' devices hold the answers on this path, so every role made on a sponsor's device stores `required_answer_custody: device` and refuses `issuer`. A role requiring the `live` rung cannot yet issue here from a real interview: the candidate's live segment is recorded only in the interview's own check, never in the role attempt's session.

**Organisation-issued credentials from the hosted service.** A remote candidate answers an organisation's credential request (§14.18.4) from their own device. The hosted service verifies the share, including its attestation evidence, judges the role's policy with the same rule, and issues a `RoleCredential` signed with the organisation's hosted key under its domain-listed `did:peer:4`, with an issuer object naming the organisation, the candidate's integrity assertion unchanged and an `AssessedCredentialEvidence` entry. It carries revocation and suspension entries in lists the service hosts for that key. This share path stays for roles that accept `device` custody; a role requiring `issuer` custody (the hosted service's default for a new role, with the `probed` rung) refuses it with `custody_below_required` and is taken as a hosted attempt (§14.9.7). The candidate's app collects it with the signed `GET /api/credentials/for/{did}`, verifies it and stores it like any received credential. See [ADR 0008](./adr/0008-hosted-organisation-issued-credentials.md).

**The policy in the request.** A credential request MAY carry the organisation's `issuance_policy` (§14.18.4). Before an attempt answering it starts, `exchange_prepare_assessment` fetches the request, checks the organisation's proof, and stores the request as verified; `exchange_start_assessment` does so again, judges the request's floor before any item, and stores the policy on the attempt. Trust profile selection takes the floor from the stored request named by `ProfileRequest.exchange_request_id` (never together with a role). `integrity_device_support` reports whether this device can attest a session or pair a phone, so the request view can say up front when a floor is out of reach. `exchange_credentials` marks each shareable credential with `meets_policy`, `refusal_code` and `refusal`, judged by the shared rule; a refused credential stays shareable, but the organisation will not issue its own credential for it. Backing IPCs: `create_organization`, `list_organizations`, `create_role_assessment`, `list_role_assessments`, `get_role_assessment`, `set_role_assessment_status`, `issue_role_credential`, `assessment_open_roles`, `list_role_attempts`, `list_role_session_reviews`. (Top-level `create_role_assessment` accepts `"local"` or `"device_attested"` for `required_assurance_level`.)

#### 14.9.7 Hosted attempts (issuer-held answers)

An organisation MAY hold a role's items and answers in its hosted service (a hosted item bank) and run the attempt itself. The service draws the items, sends one at a time, stamps its own clock on send and receipt, grades and probes; the candidate's device shows the items and contributes integrity evidence only. A score or timing the device reports decides nothing. See [ADR 0009](./adr/0009-hosted-attempts-issuer-holds-answers.md); the candidate API is specified in the Cloud repository's hosted attempts document.

- **Items on the wire.** A choice item carries `kind: "choice"`, the question, the options in this attempt's shuffled order and `select` (`one` or `many`). A plugin item carries `kind: "plugin"`, `plugin: {id, min_version, starter}` (with legacy `cid` fallback) naming a plugin the app bundles, the prompt as `question`, no options and `select: "submission"`; the device answers with `submission`, and the issuer grades it with the exact bundled grader over hidden test cases the device never receives, full marks counting as correct. A device MUST refuse an item naming a plugin it does not bundle. Item text MUST stay in memory and out of storage and logs on the device.
- **Close.** The device sends its integrity assertion and, on an attested phone, a credential-bound `DeviceAttestationEvidence` whose binding proof covers the close digest `SHA-256("alexandria-hosted-attempt-close-v1" ‖ 0x00 ‖ commitmentRoot ‖ 0x00 ‖ did ‖ 0x00 ‖ attempt id)` (attempt id lowercase hyphenated) instead of a credential's binding digest: an App Attest assertion over it, or a Play Integrity token with it as nonce. Evidence from a companion phone verifies as `companion_attested`. The issuer checks the evidence's certificates at its own clock when the attempt closes, never at the assertion's `generatedAt`. On an attested role the close request itself carries an assertion from the registered key over its body, which holds the evidence.
- **Attested requests.** When the role requires `device_attested`, the open request registers an App Attest key (challenge `SHA-256("alexandria-hosted-attempt-key-v1" ‖ 0x00 ‖ did ‖ 0x00 ‖ invite id ‖ 0x00 ‖ nonce)`), and every answer and the close carry an assertion from it over the request's signed challenge, a newline and the hex SHA-256 of the body, with the counter advancing. A request without a valid assertion is refused.
- **Credential.** When the policy is met (judged by `alexandria_verify::policy::evaluate_hosted`), the issuer signs a `RoleCredential` whose assertion it writes: the device's session facts with `answerCustody: "issuer"`, the issuer's rung, probe step and verified level, and the coverage statement for that profile and rung. Its one evidence entry is a `HostedAttemptEvidence`:

```json
{
  "type": "HostedAttemptEvidence",
  "attemptId": "…",
  "answerCustody": "issuer",
  "gradedBy": "issuer",
  "score": 0.75,
  "probe": { "outcome": "satisfied", "policies": ["authored"], "satisfied": 1, "failed": 0, "skipped": 0 },
  "attestation": { "outcome": "verified_credential_bound", "platform": "ios" },
  "verifiedAssuranceLevel": "device_attested"
}
```

`score` is the fraction of drawn items the issuer graded correct, in [0,1] (omitted when it states none). `probe` is omitted when no probe step ran. The policy rule takes the verified level, the floor's device attestation and the probe step (for the probe policy and the rung) from this entry, and status, score, flags, profile and rung from the assertion; the assertion's custody counts only beside an entry that says the issuer held the answers and graded. The entry's level counts only as far as its own `attestation` verifies it. The entry is valid only on an issuer-signed credential whose assertion states `issuer` custody (§14.13.1). When the policy is not met the issuer records the first unmet requirement and issues nothing; a role requiring `live` is held until an interview for the candidate and role, conducted by the panel after the attempt closed, holds a `live` result. The issuer's grade must reach its pass mark whatever the policy asks, so a hosted attempt is never held to less than a shared credential, which exists only once its assessment passed. The rung is the issuer's own finding, never the device's: `process` from its own timing of every item it drew, `probed` from its own probe step, `live` from the panel; never `consistent`, which needs the learner's history on the device.
- **Probes state their limit first.** A probe is not sent with the answer that earns it: the reply carries the probe's time limit, and the probe's text is sent, and its clock started, only when the device asks for it after the candidate has seen the limit.

### 14.10 Non-Transferability Semantics

The protocol enforces semantic non-transferability, regardless of storage or wrapper format.

For any credential `c` bound to subject `s`, a verifier MUST reject any presentation where presenter identity `p` does not satisfy:

```
p = s   OR   p cryptographically controls s
```

If a credential is merely copied, wrapped, mirrored, or tokenized but cannot be bound to the presenting subject, it MUST NOT be accepted as valid proof of personal achievement.

### 14.11 Expiration, Revocation, Suspension, and Supersession

#### 14.11.1 Expiration

A credential MAY include an expiration date. For verification time `t_v` and expiration time `t_e`:

```
Expired(c, t_v) = 1  if t_v > t_e
                = 0  otherwise
```

If a credential is expired, the verifier MUST either reject it or downgrade its weight according to verifier policy.

Default protocol behavior: expired formal credentials SHOULD be treated as inactive unless explicitly allowed by policy.

#### 14.11.2 Revocation

Each revocable credential MUST provide a resolvable status reference. A credential is revoked if `Revoked(c) = 1`. Revoked credentials MUST NOT contribute positive weight to the active trust score.

The status reference is a Bitstring Status List entry: `statusListIndex` is a
bit position in the issuer's list, counted from the most significant bit of
each byte, and `statusListCredential` names the list. An Alexandria credential
carries two entries into the issuer's list number 3: an even index for
`revocation` and the next index for `suspension` (§14.11.3). Its signed
`credentialSubject.statusPurpose` declares both purposes. Credentials issued
against the earlier single-purpose lists 1 and 2 keep their signed references
and continue to use those lists. Lists are at least 131,072 bits. A list travels in one signed form everywhere: the issuer's
`BitstringStatusListCredential`, which is dated by its `validFrom`. A status
host serves it, gossip carries it, and a credential bundle (§14.20.5) carries it
for every list its credentials name. Only the credential issuer may publish or
apply a status change for that credential. The implementation checks that the caller-derived DID matches both
the credential issuer and status-list issuer before changing the bitmap or
denormalized row.

**Dereferenceable lists.** When the issuer has a status host configured, the
list is named by the URL the host serves it at:

```
{origin}/status-lists/{issuer DID}/{list number}
```

`GET` on that URL returns the current `BitstringStatusListCredential`
(`Content-Type: application/vc`, public, cacheable for a minute, readable
cross-origin), whose `id` is the same URL and whose issuer is the DID in the
path. The issuer publishes with `PUT` of the signed document to the same URL
whenever a bit changes; the host accepts it only if the document's `id` is that
URL, its issuer is the path's DID, its proof verifies against the key that DID
resolves to, and its `validFrom` is not older than the version already served
(a rollback is refused with 409). There is no account and no session: the
signature is the authorisation, so any party may relay an issuer's list and no
party may forge one. A verifier that fetches a list MUST apply the same checks
to what it receives before reading a bit; a list that fails them is not
evidence about the credential. A credential whose reference is a `urn:` names a
list that travels only between nodes, by gossip and in credential bundles. Both
forms verify offline from a bundle; only the URL form verifies from the
credential alone.

**Gossip and received copies.** The payload gossiped on `vc-status` is the
issuer's signed `BitstringStatusListCredential` itself. The issuing node signs a
list's document when it creates the list and again after any of its bits
change, once per change, keeps it, and gossips it. Each signing of a list is
dated after the one before, a second later if both fall in the same second,
because a list's signed `validFrom` is the only ordering between its copies.

A node applies a list document, whether gossiped or fetched, only when all of
these hold: its `id` names the issuer that signed it (URL or URN form), its
proof verifies against that issuer's key, its subject declares `revocation`,
`suspension` or both, its decoded bitmap is at most 1 MiB, and its `validFrom` is
later than the copy already held. It never replaces a list held under another
issuer, and never replaces from the network a list its own profile issues. It
keeps the document verbatim beside the decoded bits, so the proof survives for
export. The detached signature over `(list_id, issuer, purpose, version, bits)`
that earlier builds gossiped is retired; those builds and this one do not read
each other's payloads.

#### 14.11.3 Suspension

Suspension is temporary invalidation through the bit named by the credential’s suspension entry. Suspend sets that bit and reinstate clears it; a timed suspension is lifted by the issuer's node when its time comes. A verifier reads only the bit: a set bit is `suspended`, and a missing or unreachable suspension list is pending (`suspension_list_missing`, `suspension_list_unavailable`), never "not suspended". The issuer's local reason and end time are its own bookkeeping and are not consulted by verification. Suspended credentials MUST be excluded from positive active computations during suspension.

#### 14.11.4 Supersession

A newer credential MAY supersede an older one. For credentials `c_old` and `c_new`, if all four hold — same subject, same claim kind, same issuer, explicit supersession reference — then `c_new` supersedes `c_old`.

Superseded credentials MAY remain historically visible but SHOULD NOT be treated as the current active state.

### 14.12 Storage Model

#### 14.12.1 Subject-Controlled Storage

Credentials MUST be delivered to a subject-controlled wallet or storage agent. Alexandria-controlled storage MAY exist for convenience but MUST NOT be the sole source required for future verification.

#### 14.12.2 Durability Model

Implementations SHOULD support one or more of: local encrypted wallet storage, exportable JSON-LD packages, content-addressed backup, decentralised archival networks, user-controlled cloud backup.

#### 14.12.3 Integrity Anchoring

Credential hashes SHOULD be anchored in a public integrity layer. Let `H(c)` be the canonical hash of credential `c`. An anchor MAY commit to many credentials at once through a Merkle root `R` over their hashes. If anchored, the anchor record MUST store:

```
A = (R, n, t_i, issuer_ref)        with H(c) a leaf of the tree whose root is R
```

where `n` is the number of leaves and `t_i` the earliest issuance time among them. A batch of one is valid.

The tree is the RFC 6962 / RFC 9162 Merkle tree with BLAKE3 and domain separation. Leaves are the 32-byte `H(c)` values in batch order:

```
leaf(d)    = BLAKE3(0x00 || d)
node(l, r) = BLAKE3(0x01 || l || r)
MTH({d})   = leaf(d)
MTH(D[n])  = node(MTH(D[0:k]), MTH(D[k:n]))    k = largest power of two < n
```

An **anchor receipt** (`RECEIPT_VERSION = 2`) proves one credential's place in an anchored batch together with the self-contained proof bytes for its anchor `kind` (`"cardano"` or `"opentimestamps"`):

**Cardano (`kind: "cardano"`):**

```json
{
  "v": 2,
  "leaf_index": 0,
  "leaf_count": 1,
  "path": ["<hex>", "..."],
  "root": "<hex>",
  "issuer_did": "did:peer:4zQm...",
  "kind": "cardano",
  "network": "preprod",
  "tx_hash": "<blake2b-256 hex>",
  "signed_tx_cbor": "<exact signed tx CBOR hex>",
  "anchored_at": "2026-12-12T00:00:00Z",
  "block_height": 123456,
  "slot": 78901234
}
```

`anchored_at`, `block_height`, and `slot` are optional confirmation metadata. Because `signed_tx_cbor` carries the exact signed Cardano transaction bytes, `alexandria-verify` (`vc::anchor::cardano`) verifies the transaction completely offline with zero chain API: `Blake2b-256(body) == tx_hash`, `auxiliary_data_hash` binding, label-1697 version-2 metadata (`root`, `leaf_count`, `issuer_did`, optional `anchored_from`), `network_id` agreement with `network`, `required_signers`, and the Ed25519 witness signatures over `tx_hash`.

**OpenTimestamps (`kind: "opentimestamps"`):**

```json
{
  "v": 2,
  "leaf_index": 0,
  "leaf_count": 1,
  "path": ["<hex>", "..."],
  "root": "<hex>",
  "issuer_did": "did:peer:4zQm...",
  "kind": "opentimestamps",
  "network": "bitcoin-mainnet",
  "ots_proof": "<detached .ots v1 bytes hex>",
  "bitcoin_block_height": 870000,
  "anchored_at": "2026-12-12T00:00:00Z"
}
```

`bitcoin_block_height` and `anchored_at` are optional once upgraded from a pending calendar attestation. `alexandria-verify` (`vc::anchor::ots`) runs a minimal bounded pure-Rust OTS v1 verifier supporting `SHA256`, `Append`, `Prepend`, `Reverse`, `Hexlify`, `Fork`, `BitcoinBlockHeaderAttestation`, and `PendingAttestation`, and verifies 80-byte Bitcoin block headers (Merkle-root match and compact proof-of-work target) offline. Because OpenTimestamps depends only on SHA-256 and Bitcoin headers, a credential timestamped before a signature break remains provable afterward.

`path` is the RFC 9162 audit path for leaf `i`, ordered from the leaf up. A receipt is a sidecar: it is never embedded in the credential, so the credential's signature is unaffected. A verifier folds `H(c)` up the path with the RFC 9162 §2.1.3.2 algorithm and accepts the receipt only if it reaches `root`. The reference implementation (`alexandria_verify::vc::anchor`, also exposed to browsers as `alexandria_verify_wasm::verify_anchor`) carries worked examples for 1, 2, 3 and 5 leaves.

The full credential SHOULD NOT be stored on-chain unless explicitly required and privacy-compatible.

### 14.12a Proof sets: `eddsa-jcs-2022` and `mldsa65-jcs-2024`

Stated explicitly because an implementer will otherwise assume the wrong
canonicalization or single-proof shape and build a verifier that disagrees with
every other one.

`VerifiableCredential.proof` is a W3C Data Integrity **proof set** (a JSON
array of `DataIntegrityProof` objects) resolved through an extensible
`SuiteRegistry`. Alexandria-issued credentials carry two proofs in the set:

1. **`eddsa-jcs-2022`** (W3C VC Data Integrity 1.0; VC-DI-EdDSA 1.0 §3.3):
   ```text
   proofConfig = proof without proofValue (with credential @context injected/checked)
   hashData    = SHA-256(JCS(proofConfig)) || SHA-256(JCS(credential without proof))  # 64 bytes
   proofValue  = multibase-base58btc('z', Ed25519-sign(hashData))
   ```
2. **`mldsa65-jcs-2024`** (W3C Quantum-Resistant Cryptosuites Editor's Draft):
   ```text
   proofConfig = proof without proofValue (JCS with injectContext / hoistContext)
   hashData    = SHA-384(JCS(proofConfig)) || SHA-384(JCS(credential without proof))  # 96 bytes
   proofValue  = multibase-base64url-nopad('u', ML-DSA-65-sign(hashData, ctx=""))
   ```
   Pure FIPS 204 ML-DSA-65 with an empty context string; public keys carry
   multicodec `0x1211` (varint `0x91 0x24`, 1,952-byte key). Each wallet
   derives its credential ML-DSA-65 signing key deterministically from the
   BIP-39 mnemonic seed via domain-separated HKDF-SHA256, keeping credential
   signing separate from transport and wallet keys.

`VerificationPolicy.required_suites` names the cryptosuites that MUST be
present and verify in the proof set. Alexandria's default policy requires both
`eddsa-jcs-2022` and `mldsa65-jcs-2024`; a credential missing a required suite
is rejected with `missingRequiredSuites` populated and the distinct
`missing_required_suite` trust invalid reason (`TRUST_CALCULATION_VERSION = 7`).
Callers verifying external single-suite issuers MAY configure
`VerificationPolicy.required_suites`.

Canonicalization for both suites is **JCS (RFC 8785)**, not JSON-LD
canonicalization (URDNA2015 / RDF Dataset Canonicalization). No JSON-LD
expansion, no context resolution, and no network fetch happens at any point in
signing or verification. `verificationMethod` MUST be
`<issuer DID>#key-ed25519` for `eddsa-jcs-2022` and `<issuer DID>#key-mldsa65`
for `mldsa65-jcs-2024`, resolving to the corresponding `assertionMethod` key in
the issuer's hash-verified `did:peer:4` document; a verifier MUST reject
`#key-slhdsa192s`, `#key-xwing`, unknown fragments, or keys outside the
issuer's document.

`@context` is therefore declarative: it states which vocabulary the terms come
from, and it is covered by the signature like any other field, but nothing
processes it. A verifier needs JCS, SHA-256, Ed25519, SHA-384, and FIPS 204
ML-DSA-65 — which is also why `crates/alexandria-verify/tests/vectors/independent-verifier.mjs`
verifies all 35 conformance vectors using only Node's built-in OpenSSL crypto.

Two consequences worth being plain about. The context value must still be
correct, because a consumer that *does* process JSON-LD will act on it — and a
context that fails to define `validUntil` means a strict processor drops the
expiry and reads an expired credential as one that never expires. And a verifier
written against this section needs no JSON-LD tooling at all, which is most of
why an independent implementation is a few hundred lines rather than a project.

### 14.12b What a bare credential cannot tell you

A credential is self-verifying in the common case: `issuerDidDocument` (or a
long-form `did:peer:4` `issuer`) carries the hash-verified four-key document
directly, so no lookup is needed and no service is consulted.

Two facts are not in the credential, and an implementer should know before
meeting them in production rather than after.

**Revocation and suspension.** A credential says where its status lists live,
not what they say. A verifier without a list cannot know. It MUST return a
pending outcome that identifies the missing list; it MUST NOT accept the
credential or label it revoked or suspended. An unavailable lookup and a
confirmed missing list are distinct pending reasons.

**An organisation's backing.** The signature names a key, not an organisation.
Whether an organisation stands behind the key needs its domain descriptor
(§14.5.3), which the verifier resolves itself.

A credential bundle (§14.20.5) carries the status lists alongside the
credentials, so it verifies entirely offline. The bundle comes from the person
presenting it, so a list in it counts for a credential only as a document that
credential's issuer signed; anything else leaves the credential pending, as if
the list were not there. A bare credential can still have
its signature and signed claims checked, but a status-bearing credential
remains pending until its lists are supplied. Neither fact requires contacting
Alexandria: the lists come from the bundle or the issuer's status host, and the
descriptor from the organisation's own domain.

### 14.12c Showing a verification result

A verifier returns codes (§14.13.1); a person acts on the headline a surface
shows them. A surface that dresses an unknown status as acceptance has the
person rely on a credential its issuer may have revoked, so the headline is
bound to the decision:

A surface that shows a verification result MUST derive its headline from the
acceptance decision (§14.13.3). A pending outcome MUST NOT use the wording,
symbol or colour that surface uses for acceptance, and it MUST name what could
not be read.

This constrains presentation only. The verification procedure (§14.13.2) and
the acceptance predicate (§14.13.3) are unchanged.

**Wording.** A surface where someone checks another person's credential (the
reference implementation's verify page, CLI, share preview and hosted console)
SHOULD use the wording below, localised as the surface already localises, so
that the same credential reads the same everywhere. Reason codes and
per-check results sit under the surface's details, not in the headline.

| Verdict | Shown when the decision is | Carries |
|---|---|---|
| Valid | `accept` | who stands behind it; the status date (`statusValidFrom`), or that the credential names no status list and so cannot be revoked |
| Not valid | `reject` | one reason sentence, worst first: signature, issuer, revoked, suspended, expired, then the rest |
| Can't confirm yet | `pending` | what is missing in plain words, and one next step |

Who stands behind the credential, one of:

| Case | Line |
|---|---|
| Names an organisation and its domain lists the signing key (§14.5.3) | Issued by {name} ({domain}) |
| Names an organisation and its domain does not list the key | Signed by {key}. {name} does not list this key, so it does not stand behind this credential |
| Names an organisation and the domain could not be checked | Signed by {key}. It names {name}; that could not be checked |
| Names no organisation, and the issuer is not the holder | Signed by {key} |
| The issuer is the holder | Self-reported. Nothing outside the holder's device checked these figures |

The self-reported line is shown in the surface's caution colour; it does not
change the verdict line.

The next step for each pending reason:

| Pending reason | Sentence and step |
|---|---|
| `status_list_missing`, `suspension_list_missing` | Status information is missing. Ask the holder for a new share link |
| `status_list_unavailable`, `suspension_list_unavailable` | The status information supplied is not provably the issuer's. Ask the holder for a new share link |
| `issuer_key_missing`, `issuer_key_unavailable` | This tool cannot identify the issuer. Check the credential with the Alexandria app |
| any other | The plain name of what is missing. Check the credential with the Alexandria app |

A tool that reads files may say share file or bundle where the table says share
link. The details hold the per-check results, the reason codes, where the
status came from (supplied with the credential by whoever shared it), that the
tool cannot tell who holds the credential, and what the tool did not check.

A view of the holder's own credentials may word a pending result differently,
since the holder's device fetches a missing list by itself and the holder has
nothing to do; the reference app says "Waiting for evidence". The rule above
still binds it.

### 14.13 Verification Algorithm

#### 14.13.1 Verification Result Structure

The verifier MUST output a structured result:

```json
{
  "credentialId": "urn:uuid:credential-id",
  "validSignature": true,
  "issuerResolved": true,
  "revoked": false,
  "statusValid": true,
  "expired": false,
  "subjectBound": true,
  "integrityAnchored": true,
  "suspended": false,
  "superseded": false,
  "verificationTime": "2026-04-13T00:00:00Z",
  "statusValidFrom": "2026-04-12T09:30:00Z",
  "pendingReasons": [],
  "attestation": { "outcome": "verified_credential_bound", "platform": "ios" },
  "verifiedAssuranceLevel": "device_attested",
  "acceptanceDecision": "accept"
}
```

`acceptanceDecision` is one of `accept`, `pending`, or `reject`.
`pendingReasons` contains stable snake-case reason codes:
`issuer_key_missing`, `issuer_key_unavailable`, `status_list_missing`,
`status_list_unavailable`, `suspension_list_missing`,
`suspension_list_unavailable`, `supersession_state_unavailable`, and
`integrity_anchor_unavailable`. `attestation` and `verifiedAssuranceLevel` are
described in §14.9.5; `coverageStatementMismatch` (§14.7) appears only when
true. `custodyDefects` (omitted while empty) lists what is wrong with the
credential's answer custody, read from its own content; any one rejects:
`issuer_custody_self_issued` (a self-issued credential, issuer DID equal to
subject DID, states `issuer`), `issuer_custody_unproven` (a credential that is
not self-issued states `issuer` with no `HostedAttemptEvidence` entry: only a
hosted attempt shows the issuer held the answers, and a candidate's second key
is not self-issued by the DID test), `hosted_attempt_self_issued` (a self-issued
credential carries `HostedAttemptEvidence`), `hosted_attempt_invalid` (a
duplicate or unparsable entry, one not stating `issuer` custody and grader,
or one stating a score outside [0,1])
and `hosted_attempt_custody_mismatch` (the entry beside an assertion not
stating `issuer`). `missingRequiredSuites` (omitted while empty) lists every
cryptosuite required by `VerificationPolicy.required_suites` that was absent
from the credential's proof set; any entry rejects with the distinct
`missing_required_suite` trust invalid reason. Trust classification
(`alexandria_verify::trust`, calculation version 7) recomputes them and calls
a result that disagrees inconsistent. `statusValid` is false when a present status
reference is malformed or its bit index lies outside the supplied list.
`statusValidFrom` is the earliest `validFrom` among the signed status lists
read for the credential: how current its revocation and suspension state is.
It is omitted when no list was read or none carried a date. A signed list
proves the status when it was signed and nothing later.
`integrity_anchor_unavailable` is reported only when the policy requires an
integrity anchor and the anchor lookup failed.

The shared verifier reads no chain. For Cardano anchors (`kind: "cardano"`),
the version-2 receipt (§14.12.3) embeds `network` and `signed_tx_cbor`, so the
verifier can check the Merkle path, transaction hash, metadata binding,
`network_id`, `required_signers`, and Ed25519 witness signatures completely
offline; confirming ledger inclusion pairs the receipt with the caller's
`IntegrityAnchor::Cardano` observation. For OpenTimestamps anchors
(`kind: "opentimestamps"`), the verifier evaluates the `.ots` v1 proof offline
and pairs it with an `IntegrityAnchor::Opentimestamps` 80-byte Bitcoin block
header to check Merkle-root inclusion and proof of work. A missing receipt
leaves `integrityAnchored` false, which rejects under a policy that requires
it; a receipt whose ledger inclusion has not been observed is pending under
such a policy. The application supplies receipts for credentials its node
anchored and for those that arrived with a bundle once confirmed. A bundle
verified offline carries receipts (verifiable for cryptographic self-consistency
via `verify_anchor`), but without a ledger observation it never claims confirmed
ledger inclusion.

#### 14.13.2 Verification Procedure

For credential `c` at verification time `t_v`, the verifier MUST perform these
checks. An implementation MAY reorder independent checks if it returns the same
facts and final classification:

1. validate the credential envelope and bounded field shapes
2. validate subject binding and applicable time fields
3. resolve each referenced status-list bit (revocation and suspension)
4. consult supersession state
5. resolve the issuer's four-key `did:peer:4` document: directly when `issuer`
   is long-form, from `issuerDidDocument` (hash-verified against `issuer`; a
   tampered attachment rejects immediately), or via `VerificationStore::did_document`
   (hash-verified against `issuer`; missing/unavailable returns pending).
   Reject legacy `did:key` and non-`did:peer:4` issuers outright.
6. verify every recognized proof in the credential's proof set via
   `SuiteRegistry` (`eddsa-jcs-2022`, `mldsa65-jcs-2024`, etc.) and check that
   every suite in `policy.required_suites` is present and verified
7. evaluate credential type, expiry, lifecycle, and integrity-anchor policy,
   the coverage statement cross-check (§14.7) and any attestation evidence
   (§14.9.5)
8. emit all check facts, pending reason codes, and the decision

A malformed key, proof, status index, or other completed mandatory check is a
rejection. Missing or unavailable data needed to finish a check is pending.
Database or service failure MUST NOT be converted to a missing row or a clean
active status.

#### 14.13.3 Acceptance Predicate

Define the boolean components:

- `S(c)` ∈ {0,1} — signature valid
- `D(c)` ∈ {0,1} — issuer DID resolvable
- `B(c)` ∈ {0,1} — subject binding valid
- `R(c)` ∈ {0,1} — revoked flag (1 means revoked)
- `E(c)` ∈ {0,1} — expired flag (1 means expired)
- `U(c)` ∈ {0,1} — suspended flag (1 means suspended)
- `Q(c)` ∈ {0,1} — superseded flag (1 means superseded)
- `X(c)` ∈ {0,1} — a present status reference is structurally valid
- `P(c)` ∈ {0,1} — all completed policy checks pass
- `C(c)` ∈ {0,1} — every required issuer, status, suspension, and supersession
  lookup is conclusive

Baseline classification:

```
ValidKnown(c) = S(c)=1 ∧ D(c)=1 ∧ B(c)=1 ∧ R(c)=0 ∧ X(c)=1 ∧ P(c)=1

Accept(c)  if ValidKnown(c) ∧ C(c)=1
Pending(c) if no completed mandatory check failed ∧ C(c)=0
Reject(c)  if any completed mandatory check failed
```

When issuer-key evidence is missing, signature verification is unperformed
rather than failed; this can therefore produce `pending` with
`validSignature=false` and `issuerResolved=false`. A known issuer key followed
by a bad signature is a rejection. Pending credentials MUST NOT enter active
aggregation or privilege evaluation.

Expiration, suspension, supersession, allowed credential classes, and required
integrity anchoring MAY be policy-specific. The strict default rejects expired,
suspended, and superseded credentials:

```
AcceptStrict(c) = 1  if Accept(c)=1 ∧ E(c)=0 ∧ U(c)=0 ∧ Q(c)=0
                = 0  otherwise
```

### 14.14 Trust Aggregation Model

#### 14.14.1 Objective

The aggregation layer computes a **Derived Skill State** from a set of valid credentials and attestations. The protocol's central premise is:

> issuance is local; trust is aggregated.

#### 14.14.2 Inputs

For a subject `s` and skill `k`, let the evidence set be:

```
E_{s,k} = { e_1, e_2, …, e_n }
```

Each evidence item `e_i` has: issuer `I_i`, raw score `q_i ∈ [0,1]`, credential type `τ_i`, issuance time `t_i`, expiration time `t_{e,i}` (if applicable), revocation status, confidence metadata, evidence quality metadata.

Only accepted evidence (per §14.13) enters aggregation.

#### 14.14.3 Evidence Weight

Each accepted evidence item receives an effective weight:

```
w_i = w_issuer,i × w_type,i × w_fresh,i × w_quality,i × w_independence,i
```

Each factor is defined in §14.14.4–§14.14.8.

#### 14.14.4 Issuer Weight

Each issuer has a trust prior:

```
w_issuer,i ∈ [0,1]
```

This is a protocol- or verifier-configurable prior based on issuer credibility, governance legitimacy, auditability, historical accuracy, or role. Examples: a recognized institution carries a higher prior; a new peer attestor carries a lower one.

The protocol MUST keep issuer weighting transparent and explainable.

Authenticity and privilege are separate decisions. A valid credential from an
issuer outside the applicable subject/DAO qualification policy remains visible
and may receive a low verifier-defined trust weight, but MUST NOT satisfy a
proficiency-derived privilege such as field-opinion posting. A privilege check
MUST require an accepted issuer (or another route explicitly named by that
policy), the required skill and proficiency, and active status. This closes the
self-issued-course/two-identity route to privileges. Field-opinion posting
enforces this through subject qualification policies
(`alexandria_verify::qualification`): immutable documents identified by the
SHA-256 digest of their canonical bytes, accepted only when the network profile
pins that digest. A policy names its accepted issuers, minimum level, and
routes (accepted issuer, accepted course endorsement).

#### 14.14.5 Type Weight

Credential class default weights SHOULD follow:

| Type | Weight |
|------|-------:|
| FormalCredential | 1.00 |
| AssessmentCredential | 0.90 |
| RoleCredential | 0.60 |
| AttestationCredential | 0.35 |
| SelfAssertion | 0.25 |

Weight follows verified provenance, not the declared type. A self-issued
credential (issuer = subject) takes the `SelfAssertion` weight whatever type
it declares, or an attested weight (0.30 in the reference implementation) when
its attestation evidence verified `device_attested` (a `companion_attested`
credential takes the `SelfAssertion` weight); only an issuer-signed
credential takes its declared type's weight. A `suspended` or `flagged`
session status removes a credential from aggregation only where the status is
reliable (issuer-signed, or `device_attested` evidence); elsewhere it is
ignored.

Implementations MAY tune these but MUST expose the chosen values.

#### 14.14.6 Freshness Weight

Evidence SHOULD decay over time for fast-changing skills. Let `t_v` be the verification time, `t_i` the issuance time, `Δt_i = t_v - t_i`, and `λ_k` the decay constant for skill `k`. Then:

```
w_fresh,i = exp(-λ_k × Δt_i)
```

A smaller `λ_k` means slow decay; a larger `λ_k` means fast decay. Foundational mathematics: low decay. Fast-moving software framework: higher decay.

If explicit expiration exists and `t_v > t_{e,i}`, the credential SHOULD be treated as inactive unless policy says otherwise.

#### 14.14.7 Quality Weight

Evidence quality weight captures assessment rigor and evidence richness. Let:

- rubric completeness `r_i ∈ [0,1]`
- proctoring or anti-cheat reliability `a_i ∈ [0,1]`
- evidence traceability `x_i ∈ [0,1]`

Then:

```
w_quality,i = α_r × r_i + α_a × a_i + α_x × x_i,   subject to   α_r + α_a + α_x = 1
```

Recommended defaults: `α_r = 0.4, α_a = 0.3, α_x = 0.3` (see §14.25.3).

#### 14.14.8 Independence Weight

Multiple credentials from highly correlated issuers SHOULD NOT scale trust linearly. Let `ρ_ij ∈ [0,1]` be the dependence estimate between evidence items `e_i` and `e_j`, where 0 is independent and 1 is fully dependent (same origin in disguise). A practical independence discount for item `i` is:

```
w_independence,i = 1 / (1 + Σ_{j≠i} ρ_ij)
```

This reduces overweighting of repeated endorsements from the same trust cluster.

#### 14.14.9 Raw Evidence Score

Each evidence item has a normalised score `q_i ∈ [0,1]`. Examples:

- percentage score: `q_i = percent / 100`
- rubric level `L ∈ {1,2,3,4,5}`: `q_i = (L - 1) / 4`
- pass/fail: `1` or `0`

#### 14.14.10 Aggregated Skill Score

The system computes the weighted mean:

```
Q_{s,k} = Σ(w_i × q_i) / Σ(w_i)
```

where `Q_{s,k} ∈ [0,1]`. If `Σ w_i = 0`, no active score exists.

#### 14.14.11 Evidence Mass

The total evidence mass is:

```
M_{s,k} = Σ w_i
```

This is not the same as score — it measures how much weighted evidence exists.

#### 14.14.12 Confidence Function

Confidence SHOULD increase with weighted evidence mass and issuer diversity. Let `M_{s,k}` be the evidence mass, `U_{s,k}` the number of unique effective issuer clusters, `β > 0` the mass-saturation parameter, and `γ > 0` the issuer-diversity parameter. Then:

```
C_{s,k} = (1 - exp(-β × M_{s,k})) × (1 - exp(-γ × U_{s,k}))
```

with `C_{s,k} ∈ [0,1]`. More evidence increases confidence; more diverse issuers increase confidence; confidence saturates rather than growing unbounded.

#### 14.14.13 Final Skill Trust Score

The final trust score combines quality and confidence:

```
T_{s,k} = Q_{s,k} × C_{s,k}
```

`Q_{s,k}` answers "how strong is the evidence?"; `C_{s,k}` answers "how sure are we?".

#### 14.14.14 Level Mapping

Continuous score MAY be mapped to discrete levels. Recommended 5-level mapping:

| Q range | Level |
|---|:---:|
| 0.00 ≤ Q < 0.20 | 1 |
| 0.20 ≤ Q < 0.40 | 2 |
| 0.40 ≤ Q < 0.60 | 3 |
| 0.60 ≤ Q < 0.80 | 4 |
| 0.80 ≤ Q ≤ 1.00 | 5 |

Implementations MAY use alternative thresholds but MUST publish them.

### 14.15 Anti-Gaming Controls

#### 14.15.1 Sybil Resistance for Attestations

Attestation-based trust MUST NOT scale linearly with raw count. If multiple attestations originate from identities with low independence, the system MUST discount them.

A simple cluster-based cap is:

```
W_cluster = min(Σ_{i ∈ cluster} w_i,  κ_cluster)
```

where `κ_cluster` is a maximum influence cap.

#### 14.15.2 Self-Attestation Limits

Self-assertions MAY exist for discovery or portfolio use but MUST have low default type weight (see §14.14.5) and MUST NOT alone generate high-confidence derived states.

#### 14.15.3 Assessment Inflation Control

Issuers with abnormally high pass rates or score inflation SHOULD be downweighted. Let `μ_I` be the issuer average awarded score, `μ_G` the global benchmark average for comparable assessment type, and `σ_G` the benchmark standard deviation. Define the inflation z-score:

```
z_I = (μ_I - μ_G) / σ_G
```

Then optional penalty:

```
p_I = 1                             if z_I ≤ z_max
    = exp(-η × (z_I - z_max))       if z_I > z_max
```

Adjusted issuer weight: `w'_issuer,I = w_issuer,I × p_I`.

#### 14.15.4 Repeated Re-Issuance Spam Control

If the same issuer repeatedly issues nearly identical credentials for the same claim without materially new evidence, implementations MAY count only the most recent or highest-quality active credential, or MAY strongly discount earlier ones.

*v1 implementation note: the reference implementation does not yet enforce a re-issuance discount at the aggregation layer. The §14.11.4 supersession mechanism is the current means for an issuer to explicitly replace a prior credential; duplicate re-issuances without a supersession reference contribute independently to the evidence set and are bounded only by the §14.14.8 independence-weight discount when they share an issuer cluster.*

### 14.16 Derived Skill State Output

The aggregation layer MUST produce an explainable object (serialized in `snake_case` by `aggregation::DerivedSkillState`):

```json
{
  "subject": "did:peer:4zQmSubject...",
  "skill_id": "skill:logistics.network_optimization",
  "raw_score": 0.81,
  "confidence": 0.74,
  "trust_score": 0.5994,
  "level": 5,
  "evidence_mass": 3.92,
  "unique_issuer_clusters": 3,
  "active_evidence_count": 5,
  "calculation_version": "1.6",
  "sources": [
    "urn:alexandria:vc:credential-1",
    "urn:alexandria:vc:credential-2",
    "urn:alexandria:vc:credential-3"
  ],
  "computed_at": "2026-12-14T00:00:00Z"
}
```

### 14.17 Recruiter / Consumer Query Semantics

External consumers often do not want raw credentials. They want answers to questions like: Does this person demonstrably possess skill `k`? At what level? With what confidence? Backed by whom? Based on how much evidence?

Therefore the protocol SHOULD support query responses of the form:

```
Response(s, k) = (L_{s,k}, Q_{s,k}, C_{s,k}, T_{s,k}, M_{s,k}, U_{s,k})
```

A consumer MAY define acceptance criteria such as `Q_{s,k} ≥ q_min ∧ C_{s,k} ≥ c_min`. Example hiring threshold: `Q_{s,k} ≥ 0.75 ∧ C_{s,k} ≥ 0.65`.

### 14.18 Privacy and Selective Disclosure

#### 14.18.1 Minimum Requirement

The system SHOULD support partial presentation of credentials. For example, a subject SHOULD be able to prove possession of a qualifying credential, achievement above a threshold, or current non-revoked status — without revealing unnecessary fields.

#### 14.18.2 Presentation Policies

A presentation MAY reveal: credential existence only, issuer only, score only, level only, derived trust state only, or the full credential. Consumers SHOULD request the minimum data needed.

#### 14.18.3 Future ZK Compatibility

Schemas SHOULD be designed so that claim structures can later support zero-knowledge predicates such as `Q_{s,k} ≥ 0.8` or `L_{s,k} ≥ 4` without exposing raw underlying evidence.

#### 14.18.4 Verifiable Presentations

A holder hands credentials to a verifier as a W3C Verifiable Presentation
(VC Data Model 2.0 §4.13): `type` includes `VerifiablePresentation`,
`holder` is the subject's DID (accompanied by `holderDidDocument`, the
long-form `did:peer:4`, so short-form holder DIDs verify offline), and
`verifiableCredential` carries the credentials — complete, or redacted under
§14.18.2. The presentation is secured with a holder `DataIntegrityProof`
(`eddsa-jcs-2022`) whose `proofPurpose` is `authentication`, whose `challenge`
is the nonce the verifier issued and whose `domain` is the verifier's audience,
with `created` (allowing up to 30 seconds forward clock skew) and `expires` at
most five minutes apart. A verifier MUST check all four
bindings and the holder's signature before reading anything the presentation
carries, and MUST record `(domain, challenge)` so the same presentation is
accepted once.

The credential exchange (§14.21) is one such presentation carrying exactly one
credential plus `request` (the organisation's request, under the holder's
signature) and, when the holder is also the issuer, `issuerState`. A request
MAY carry `issuance_policy`, the policy the organisation will judge the answer
against before issuing its own credential (§14.9.6). Being part of the request,
it is covered by the organisation's request proof and the holder's signature.
A request MUST NOT carry `probe_connection_id`; one that does is refused.

### 14.19 NFT Wrapper Rules

No NFT wrapper is implemented; credentials are not minted as NFTs. A presentation wrapper, if one is ever added, MUST NOT be the canonical credential record, MUST reference the canonical credential hash, and MUST NOT let a verifier skip subject binding (§14.10) or validation of the underlying credential; transfer of a wrapper MUST NOT imply transfer of achievement.

### 14.20 Failure Mode: Alexandria Ceases to Exist

#### 14.20.1 Required Survivability Property

The protocol MUST remain minimally functional if Alexandria-controlled systems disappear. Let `A = 0` denote Alexandria service death. Then for existing credentials `c`, the protocol aims to preserve:

```
Verify(c | A = 0) = 1
```

provided that: subject still possesses the credential, issuer DID remains resolvable or historically resolvable, signature suite remains supported, and status mechanism remains publicly available (if needed).

#### 14.20.2 What Must Survive

The following MUST survive Alexandria shutdown if the protocol is correctly implemented: credential possession by subjects, signature verification, subject-binding verification, optional integrity-anchor checking, historical evidence portability.

#### 14.20.3 What May Degrade

The following MAY degrade if Alexandria disappears: convenience APIs, hosted dashboards, centralised analytics, reputation recomputation services operated only by Alexandria, any revocation path that was improperly centralised.

Therefore, revocation and aggregation SHOULD be designed to be reproducible by third parties.

#### 14.20.4 Strong Survivability Rule

No credential issued under this protocol SHALL require Alexandria-controlled infrastructure as the sole means of later verification.

#### 14.20.5 Credential Bundles

A credential bundle is one JCS-canonical JSON document that carries
credentials together with what a verifier needs to check them with nothing else
to hand. Format `alexandria-credential-bundle/2.0` carries `format_version`
plus five payload fields:
`credentials`, `status_list_credentials` (the signed
`BitstringStatusListCredential` of every status list the credentials name and
the exporter holds), `anchor_receipts` (§14.12.3), `coverage_statements`
(§14.7), and `did_documents` (hash-verified long-form `did:peer:4zQm...:z...`
documents for issuers in the bundle so short-form issuer DIDs verify offline
even if a credential omits `issuerDidDocument`).

Each issuer's document appears once, in `did_documents`. A credential or list
document signed with its issuer's document attached carries, in a bundle, its
issuer's short DID in `issuerDidDocument` instead: a reference to that one
copy. A reader restores the document from `did_documents` before verifying, so
each credential and list is checked as the exact document its issuer signed.
Only an entry's own issuer DID is read as a reference; one whose document the
bundle does not carry leaves the issuer's key missing (`issuer_key_missing`).

An export takes a set of credentials; "export all" is every credential the
node holds. A list the exporting profile issues is signed again at export time,
so the copy carries the export date. Any other list goes as the document its
issuer signed, kept verbatim when it arrived (§14.11.2). A list the node does
not hold, or holds without its document, is left out and never synthesised; a
verifier then reports its credentials pending.

The bundle comes from the person presenting it, who is the party with a motive
to hide a revocation. A verifier therefore counts a list in it for a credential
only when all of these hold:

1. the list document's proof set verifies for every required suite
   (`DEFAULT_REQUIRED_SUITES`: both `eddsa-jcs-2022` against `#key-ed25519` and
   `mldsa65-jcs-2024` against `#key-mldsa65`) committed in its issuer's
   hash-verified `did:peer:4` document;
2. its issuer is the credential's issuer;
3. its `id` is the list the credential's status entry names;
4. its `statusPurpose` is the entry's purpose.

A list document that is present under the named `id` but fails any of these is
left out, and the credential is pending with `status_list_unavailable` (or
`suspension_list_unavailable`). A list that is absent is pending with
`status_list_missing` (or `suspension_list_missing`). Neither is an error: one
bad list does not hide the results of credentials that do not depend on it, and
a reject, such as a set revocation bit on a good list, still outranks a pending
reason (§14.13.3). When two good copies of one list are present, the later
`validFrom` counts.

The earlier format, `alexandria-credential-bundle/1.0`, still opens and its
credentials still verify, but its unsigned `status_lists` rows are never read:
a list it carries only as a row is absent. Signed documents in it count like any
other. A bundle is refused as a whole only when it is not a bundle, exceeds the
structural limits of `alexandria_verify::bundle`, carries a credential over the
single-credential limits, holds a credential entry that does not decode, or
declares a format version the verifier does not know. An optional field of the
wrong shape is read as absent, and a list document that does not decode is left
out, so the credentials that need it are pending rather than the bundle
refused. The reference implementation is `alexandria_verify::bundle::open`;
`crates/alexandria-verify/tests/vectors/bundles/` holds the conformance
vectors.

A bundle of one credential is the form a holder shares (a share file). It
carries no signature by the holder, so it shows that the credential is genuine
and what its status was, not who holds it. A share link carries a share file in
the part of an address after `#`: the verify page's address (the network
profile's `verify_page_https_url`), `#`, the version tag `v1.`, then the share
file compressed as raw DEFLATE (RFC 1951) and encoded as base64url without
padding (RFC 4648 §5). A browser inflates it with
`DecompressionStream('deflate-raw')`. A decoder refuses any other tag, padding
or characters outside that alphabet, bytes after the end of the compressed
stream, and output over the bundle size limit, so a short link cannot exhaust
its memory. The decoded bytes are then opened as any other bundle. The
reference implementation is `alexandria_verify::share_link`.

A bundle proves each status as of when its issuer signed it, and nothing later.
A presenter can still hand over an older, genuinely signed copy made before a
revocation; `statusValidFrom` (§14.13.1) shows its date, and a list URL
(§14.11.2) lets a verifier fetch the current copy from a source the presenter
does not control.

### 14.21 System Interfaces

#### 14.21.1 Issue Credential

**Input**: issuer auth context, subject DID, claim payload, evidence refs, expiration policy, status configuration.

**Output**: signed credential, integrity hash, optional anchor receipt.

#### 14.21.2 Verify Credential

**Input**: credential or presentation, verification time, verifier policy.

**Output**: verification result structure (§14.13.1).

#### 14.21.3 Aggregate Skill State

**Input**: subject DID, skill ID, accepted evidence set, weighting configuration, aggregation version.

**Output**: derived skill state (§14.16).

### 14.22 Recommended Pseudocode

#### 14.22.1 Verify Credential

```text
function verifyCredential(c, t_v, policy):
    require schemaValid(c)
    if !subjectBindingValid(c):
        return reject("bad_subject_binding")

    issuerDoc = resolveDID(c.issuer, c.issuerDidDocument, store)
    if issuerDoc == tampered:
        return reject("issuer_did_mismatch")
    if issuerDoc == null:
        pending.add("issuer_key_missing")
    else:
        if !verifyProofSet(c, issuerDoc, policy.requiredSuites):
            return reject("bad_signature_or_missing_suite")

    checkStatusLists(c, t_v, store, policy)        // reject on revoked/suspended; pending if list missing
    checkExpirationAndSupersession(c, t_v, policy) // reject if expired/superseded
    checkAttestationAndCustody(c, policy)          // reject on invalid attestation, custody defect, or coverage mismatch

    if !policyCompatible(c, policy):
        return reject("policy_incompatible")

    if anyReject:  return reject(reasons)
    if anyPending: return pending(pendingReasons)
    return accept(metadata)
```

#### 14.22.2 Aggregate Skill State

```text
function aggregateSkillState(subject, skill, evidenceSet, t_v, config):
    accepted = []
    for e in evidenceSet:
        if verifyCredential(e, t_v, config.policy).accepted:
            accepted.append(e)

    if len(accepted) == 0:
        return noEvidenceState(subject, skill)

    weightedScores = []
    weights = []

    for e in accepted:
        q = normalizeScore(e)
        wIssuer = issuerWeight(e.issuer, config)
        wType = typeWeight(e.type, config)
        wFresh = freshnessWeight(e, skill, t_v, config)
        wQuality = qualityWeight(e, config)
        wInd = independenceWeight(e, accepted, config)
        w = wIssuer * wType * wFresh * wQuality * wInd

        weightedScores.append(w * q)
        weights.append(w)

    Q = sum(weightedScores) / sum(weights)
    M = sum(weights)
    U = effectiveIssuerClusters(accepted, config)
    C = (1 - exp(-config.beta * M)) * (1 - exp(-config.gamma * U))
    T = Q * C
    L = mapLevel(Q, config)

    return {
        subject, skill,
        rawScore: Q, confidence: C, trustScore: T,
        level: L, evidenceMass: M, uniqueIssuerClusters: U
    }
```

### 14.23 Security Requirements

#### 14.23.1 Private Key Safety

Issuer private keys MUST NOT be exposed to application clients or untrusted agents.

#### 14.23.2 Canonicalization Safety

All signing and verification flows MUST use deterministic canonicalization (e.g., RFC 8785 JCS) to prevent signature mismatch.

#### 14.23.3 Replay Resistance

Credential IDs MUST be unique. Issuance time and proof creation time SHOULD be recorded. Where presentation tokens are used, they SHOULD include nonce and audience binding.

#### 14.23.4 Auditability

Issuers SHOULD log issuance metadata, rubric versions, and evidence references in auditable but privacy-compatible form.

### 14.24 Minimal Implementation Profile

A minimal viable Alexandria-compliant implementation MUST support:

1. DID-backed subject identifiers
2. exactly one primary issuer per credential
3. signed VC issuance
4. status checking
5. expiration handling
6. local verification without Alexandria dependency
7. deterministic aggregation over multiple issuers for the same skill
8. explainable output of score, confidence, and level

### 14.25 Recommended Default Parameters

These defaults are suggested for v1.

#### 14.25.1 Type Weights

| Type | Weight |
|------|-------:|
| FormalCredential | 1.00 |
| AssessmentCredential | 0.90 |
| RoleCredential | 0.60 |
| AttestationCredential | 0.35 |
| SelfAssertion | 0.25 |

#### 14.25.2 Freshness

Recommended decay constants per year-equivalent unit:

| Skill domain | λ |
|---|---:|
| Foundational knowledge | 0.02 |
| Operational practices | 0.08 |
| Technical tools / frameworks | 0.15 |

Implementations MAY seed these values in an `AggregationConfig`-style per-skill table. The reference implementation ships a single global default of `λ = 0.08` with per-skill overrides available through an opt-in `skill_decay` map; governance or per-taxonomy seeding of the three reference values above is an anticipated v1.1 extension.

#### 14.25.3 Confidence

Recommended: `β = 0.6`, `γ = 0.7`. Quality-weight component coefficients: `α_r = 0.4`, `α_a = 0.3`, `α_x = 0.3`.

#### 14.25.4 Inflation Penalty & Cluster Cap

Recommended threshold: `z_max = 1.5`, `η = 0.5`, cluster cap `κ_cluster = 3.0`, default unknown-issuer prior `default_issuer_weight = 0.8`.

### 14.26 Example Worked Computation

Assume subject `s` and skill `k` have three accepted evidence items.

**Evidence 1** — formal credential, `q_1 = 0.90`:

```
w_1 = w_issuer,1 × w_type,1 × w_fresh,1 × w_quality,1 × w_independence,1
    = 0.95 × 1.00 × 0.90 × 0.92 × 1.00
    = 0.7866
```

**Evidence 2** — assessment credential, `q_2 = 0.78`:

```
w_2 = 0.85 × 0.90 × 0.95 × 0.88 × 0.85 = 0.543609
```

**Evidence 3** — attestation, `q_3 = 0.80`:

```
w_3 = 0.70 × 0.35 × 0.98 × 0.70 × 0.80 = 0.134456
```

**Raw Score**:

```
Q_{s,k} = (w_1 q_1 + w_2 q_2 + w_3 q_3) / (w_1 + w_2 + w_3)
        = (0.7866·0.90 + 0.543609·0.78 + 0.134456·0.80) / 1.464665
        = 1.240 / 1.464665
        ≈ 0.846
```

**Evidence Mass**: `M_{s,k} = 1.464665`. Assume `U_{s,k} = 3`, `β = 0.6`, `γ = 0.7`.

**Confidence**:

```
C_{s,k} = (1 - exp(-0.6 × 1.464665)) × (1 - exp(-0.7 × 3))
        = (1 - exp(-0.878799)) × (1 - exp(-2.1))
        ≈ (1 - 0.415) × (1 - 0.122)
        ≈ 0.585 × 0.878
        ≈ 0.514
```

**Trust Score**: `T_{s,k} = Q_{s,k} × C_{s,k} ≈ 0.846 × 0.514 ≈ 0.435`.

**Level**: Using the §14.14.14 mapping, `Q_{s,k} ≈ 0.846 ⇒ L_{s,k} = 5`.

This yields strong underlying evidence quality, moderate confidence due to still-limited total evidence mass, and an elite provisional level with room for confidence growth. `src-tauri/tests/e2e_vc/aggregation.rs` verifies this three-credential shape under `AggregationConfig::default()` (uniform default issuer prior `0.8`, fresh, `±0.05` tolerance around `Q ≈ 0.846` and `C ≈ 0.514`, `L = 5`).

### 14.27 Summary of Normative Conclusions

1. Primary credentials MUST be VC-first, not NFT-first.
2. The same credential MUST NOT be issued by multiple primary issuers.
3. The same skill MAY be independently attested by multiple issuers.
4. Trust MUST be aggregated from multiple accepted pieces of evidence.
5. Aggregation MUST be deterministic, explainable, and non-destructive to source credentials.
6. Credentials MUST remain verifiable without Alexandria-controlled infrastructure.
7. NFTs MAY exist only as optional presentation wrappers and MUST NOT redefine credential ownership semantics.
8. Attestations MUST be weighted lower than rigorous credentials by default.
9. Freshness, issuer trust, evidence quality, and issuer independence SHOULD all affect aggregation.
10. The system MUST be survivable, portable, and auditable.
11. A surface that shows a verification result MUST derive its headline from the acceptance decision, and MUST NOT show a pending outcome as acceptance (§14.12c).

---

## 15. Reference Implementation

*This section is informative. It documents the architecture of the reference implementation to aid contributors and adopters. It does not define conformance requirements for the protocol.*

### 15.1 Architecture

The reference implementation is a Tauri v2 application — a single binary that bundles a Rust backend with a Vue 3 frontend. It runs on macOS, Linux, Windows, iOS, and Android.

| Component | Technology | Purpose |
|-----------|------------|---------|
| Backend | Rust (tokio) | Business logic, wallet, P2P, database, evidence, Sentinel, plugins, AI chat, learning standards |
| Frontend | Vue 3, TypeScript, Tailwind CSS v4 | Pages (93 views), reusable components, and singleton composables (79 composables) |
| Database | SQLite via SQLCipher (`rusqlite` `bundled-sqlcipher`) | Local encrypted store, 81 migrations (210 live tables) |
| Content | iroh 1.6.0 / iroh-blobs 0.105 | BLAKE3 content-addressed blob store (`aws-lc-rs` TLS, `N0` relay/DNS preset) |
| P2P | libp2p 0.57.1 | Connection limits, Kademlia, GossipSub, Relay, DCUtR, request-response/CBOR for `vc-fetch`, `sync`, `private-review`, `graph-fetch`, `profile-fetch`, `username-reg`, `guardian`, `content-peer` — all 30 wire protocol IDs scoped under `{protocol_namespace}` |
| Wallet | pallas 0.35, Stronghold / AES-256-GCM | Conway era transactions, encrypted key storage, X-Wing (`AXW1`) hybrid sealing |
| Cardano | pallas 0.35, `uplc` 1.1.24, `ChainHttpClient`, `pallas-network` 0.35.1 | Keyless multi-endpoint HTTP failover, local Phase-2 Plutus evaluation, concurrent N2N relay submission; VC integrity anchoring (label 1697, v2 receipts + OpenTimestamps verification), completion-witness minting, stake-key registration, username anchoring (label 1698) |
| Updater | Tauri updater + `alexandria-update-sign` (`fips205`) | Hybrid desktop update verification (`check_desktop_update` / `install_desktop_update`): requires both Tauri minisign (Ed25519) in `latest.json` and two detached `SLH-DSA-SHA2-192s` signatures, over the file (`<artifact_url>.slhdsa.sig`) and over its version, platform and SHA-512 (`<artifact_url>.release.slhdsa.sig`), verified against `PINNED_UPDATE_PUBLIC_KEY` before install |
| Integrity | Rust (`candle`, `tract-onnx`) + TypeScript | Per-user keystroke AE, mouse CNN, gaze MLP (`candle`) & LBP face embedder (TS); frozen paste classifier, dynamic-resolution YuNet, MiniFASNetV2 (`tract`); native environment/interview probes, App Attest / Play Integrity, iroh companion phone |
| Tutoring | `live` (+ `iroh-moq`, `moq-media`) | Video + audio on desktop and mobile; screenshare desktop-only; opt-in on-device caption text over encrypted room gossip |
| Sandboxed grading | `wasmtime` 36.0.24 | Deterministic WASM plugin graders (Pulley interpreter on iOS) |
| CLI | Rust, clap 4 | Developer tooling (`alexandria`) |
| **VC sign/verify** | `crates/alexandria-verify/src/vc/*` (re-exported by `domain::vc`) + `src-tauri/src/credentials/*` | Data Integrity proof sets (`eddsa-jcs-2022` + `mldsa65-jcs-2024` via `SuiteRegistry`) over RFC 8785 JCS, Bitstring Status List, v2 Cardano/OTS anchor receipts, §14.7 / §14.13 |
| **Trust aggregation** | `aggregation::{mod,weights,level,independence,antigaming,config,store}` | §14.14 engine + §14.15 cluster cap & inflation penalty (`calculation_version = "1.6"`) |
| **VC P2P layer** | `p2p::{vc_did,vc_status,vc_fetch,presentation,pinboard,archive}` | Wire layer for §14.5, §14.11.2, §14.18, §14.12.2 |
| **VC storage** | `commands::{credentials,import,exchange,holder_pull,holder_release,role_assessment,hosted_attempt,presentation,pinning,aggregation}` | Issuance, receipt, verification, revocation, suspension, allowlist, presentation envelopes, PinBoard commitments |

### 15.2 Database

**Engine**: SQLite encrypted at rest via SQLCipher (`rusqlite` `bundled-sqlcipher`). **Migrations**: 81 — a baseline (migration 1) plus migrations 2–81, listed in `db::schema::MIGRATIONS` (210 live tables; representative core domains below, full schema in [`database-schema.md`](./database-schema.md)).

| Domain | Representative Tables |
|--------|-----------------------|
| Identity | `local_identity` |
| Taxonomy | `subject_fields`, `subjects`, `skills`, `skill_prerequisites`, `skill_relations`, `taxonomy_versions` |
| Courses & Studio | `courses`, `course_chapters`, `course_elements`, `element_skill_tags`, `studio_documents`, `course_tutor_policies` |
| Learning & Standards | `enrollments`, `enrollment_bookmarks`, `element_progress`, `course_notes`, `packages`, `package_attempts`, `cmi5_sessions`, `cmi5_statements`, `xapi_documents`, `learning_records`, `record_destinations` |
| Assessments & Plugins | `assessment_items`, `assessment_attempts`, `attempt_items`, `assessment_probes`, `hosted_attempt_keys`, `role_assessments`, `plugin_catalog`, `plugin_installed`, `plugin_irl_submissions` |
| Credentials | `credentials`, `credential_status_lists`, `key_registry`, `credential_allowlist`, `credential_anchors`, `anchor_batches`, `anchor_receipts`, `anchor_observations`, `derived_skill_states`, `derived_skill_state_history`, `credentials_pending_verification` |
| Reputation | `reputation_assertions` (derived from `credentials`), `reputation_snapshots`, `reputation_snapshot_inputs` |
| Integrity | `integrity_sessions`, `integrity_snapshots`, `integrity_evidence`, `sentinel_user_models` |
| P2P & Discussions | `peers`, `pins`, `sync_log`, `catalog`, `opinions`, `discussion_items`, `discussion_events`, `username_claims`, `stake_pubkey_registry` |
| Guardian & Safety | `guardian_links`, `guardian_approval_requests`, `family_activities`, `safety_help_requests` |
| Organisations & Notifications | `organizations`, `org_descriptors`, `org_grants`, `exchange_requests`, `notifications`, `push_registrations` |
| Governance | `governance_genesis_trust_anchors` |
| Content | `content_mappings` |
| Sync | `devices`, `sync_state`, `sync_queue` |
| Completion | `completion_claims`, `course_completion_endorsements`, `completion_observations`, `completion_witness_requests`; exact policy/CID snapshots are stored on `enrollments` |
| Tutoring | `tutoring_sessions`, `tutoring_presence` |
| Interviews | `interview_sessions`, `interview_participants`, `interview_criteria`, `interview_transcript_segments`, `interview_notes`, `interview_followups` (local-only; not a global gossip or device-sync domain) |
| Classrooms | `classrooms`, `classroom_members`, `classroom_join_requests`, `classroom_channels`, `classroom_messages`, `classroom_calls`, `classroom_group_keys` |
| AI Chat & Search | `chat_threads`, `chat_messages`, `chat_runs`, `chat_message_search`, `keyword_search_fts`, `meaning_vectors`, `search_history` |
| Settings | `app_settings` |

Key design decisions: deterministic IDs via `hex(blake2b_256(parts.join("|")))`, singleton identity table with `CHECK (id = 1)`, content stored externally in iroh blobs.

### 15.3 Test Suite

The workspace has unit and integration coverage across `src-tauri` (including `crypto`, `db`, `p2p`, `evidence`, `cardano`, `domain`, `aggregation`, `credentials`, `sentinel`, `plugins`, `assessment`, `packages`, `learning_records`, `record_sending`, `ai_chat`, `tutoring`, `notifications`, `commands`, `content_store`), workspace crates (`alexandria-verify`, `alexandria-verify-wasm`, `alexandria-update-sign`, `alexandria-studio`, `alexandria-ai`, `alexandria-mcp`, `cli`, `moq-media`, `tauri-plugin-mobile-push`), and integration binaries (`e2e_vc`, `guardian_e2e`, `settings_sync_e2e`, `wire_protocol_scoping`, `key_exchange_probe`, `instructor_submissions_e2e`), plus frontend Vitest and Playwright suites. `src-tauri/tests/e2e_vc/aggregation.rs` covers the §14.26 three-credential aggregation shape.

`p2p/stress.rs` is a stub: there is no live P2P stress coverage. VC gossip
stress and credential-sync merge races are tracked there as follow-ups.

---

## 16. References

### Normative References

- **[RFC 2119]** Bradner, S., "Key words for use in RFCs to Indicate Requirement Levels", BCP 14, RFC 2119, March 1997. https://www.rfc-editor.org/rfc/rfc2119
- **[RFC 1951]** Deutsch, P., "DEFLATE Compressed Data Format Specification version 1.3", RFC 1951, May 1996 — raw DEFLATE compression for share links in §14.20.5. https://www.rfc-editor.org/rfc/rfc1951
- **[RFC 4648]** Josefsson, S., "The Base16, Base32, and Base64 Data Encodings", RFC 4648, October 2006 — base64url without padding in §14.5.1, §14.12a, §14.20.5. https://www.rfc-editor.org/rfc/rfc4648
- **[RFC 5869]** Krawczyk, H., Eronen, P., "HMAC-based Extract-and-Expand Key Derivation Function (HKDF)", RFC 5869, May 2010 — key derivation in §3.1 and §14.12a. https://www.rfc-editor.org/rfc/rfc5869
- **[RFC 8785]** Rundgren, A., Jordan, B., Erdtman, S., "JSON Canonicalization Scheme (JCS)", RFC 8785, June 2020 — used as the canonicalisation algorithm feeding signing and anchoring in §14.7, §14.12.3, §14.23.2. https://www.rfc-editor.org/rfc/rfc8785
- **[RFC 9162]** Laurie, B., Messeri, E., Stradling, R., "Certificate Transparency Version 2.0", RFC 9162, December 2021 — Merkle tree and audit-path folding in §11.3.1, §14.12.3. https://www.rfc-editor.org/rfc/rfc9162
- **[W3C VC-DATA-MODEL]** Sporny, M., Jones, T., Longley, D., et al., "Verifiable Credentials Data Model v2.0", W3C Recommendation, May 2025 — model underlying §14.6–§14.8. https://www.w3.org/TR/vc-data-model-2.0/
- **[W3C VC-DATA-INTEGRITY]** Sporny, M., Longley, D., Allen, G., et al., "Verifiable Credential Data Integrity 1.0", W3C Recommendation, May 2025 — proof envelope in §14.7. https://www.w3.org/TR/vc-data-integrity/
- **[W3C VC-DI-EDDSA]** Sporny, M., Longley, D., et al., "Data Integrity EdDSA Cryptosuites v1.0", W3C Recommendation, May 2025 — the `eddsa-jcs-2022` cryptosuite in §14.12a. https://www.w3.org/TR/vc-di-eddsa/
- **[W3C VC-DI-POST-QUANTUM]** W3C Credentials Community Group, "Post-Quantum Data Integrity Cryptosuites" (Editor's Draft) — the `mldsa65-jcs-2024` cryptosuite in §14.12a. https://w3c.github.io/vc-di-post-quantum/
- **[FIPS 204]** NIST, "Module-Lattice-Based Digital Signature Standard (ML-DSA)", FIPS 204, August 2024 — underlying primitive for `mldsa65-jcs-2024` in §14.12a. https://csrc.nist.gov/pubs/fips/204/final
- **[FIPS 205]** NIST, "Stateless Hash-Based Digital Signature Standard (SLH-DSA)", FIPS 205, August 2024 — `SLH-DSA-SHA2-192s` detached desktop update signatures in §15.1. https://csrc.nist.gov/pubs/fips/205/final
- **[X-Wing]** Barbosa, M., Connolly, D., Duarte, J. D., Kaiser, A., Schwabe, P., Varner, K., Westerbaan, B., "X-Wing: The Hybrid KEM You've Been Looking For", IETF Internet-Draft (`draft-connolly-cfrg-xwing-kem`) — `#key-xwing` hybrid sealing in §6.2, §14.5.1. https://datatracker.ietf.org/doc/draft-connolly-cfrg-xwing-kem/
- **[BLAKE3]** O'Connor, J., Aumasson, J.-P., Neves, S., Wilcox-O'Hearn, Z., "BLAKE3: one function, fast everywhere", 2020 — content addressing, integrity hashes, Merkle trees, and coverage statement digests. https://github.com/BLAKE3-team/BLAKE3-specs
- **[OpenTimestamps]** Todd, P., "OpenTimestamps Protocol", v1 — `.ots` v1 proof verification in §11.3, §14.12.3. https://opentimestamps.org
- **[did:peer:4]** Decentralized Identity Foundation, "Peer DID Method Specification — Method 4: Short-Form and Long-Form", DIF Specification — four-key DID method used in §14.5.1. https://identity.foundation/peer-did-method-spec/#method-4-short-form-and-long-form
- **[W3C BITSTRING-STATUS-LIST]** Sporny, M., Longley, D., et al., "Bitstring Status List v1.0", W3C Recommendation, May 2025 — revocation model in §14.11.2. https://www.w3.org/TR/vc-bitstring-status-list/
- **[BIP-39]** Palatinus, M., Rusnak, P., Voisine, A., Bowe, S., "Mnemonic code for generating deterministic keys", Bitcoin Improvement Proposal 39, 2013. https://github.com/bitcoin/bips/blob/master/bip-0039.mediawiki
- **[CIP-30]** Cardano Improvement Proposal 30, "Cardano dApp-Wallet Web Bridge", 2021. https://cips.cardano.org/cip/CIP-0030
- **[CIP-1852]** Cardano Improvement Proposal 1852, "HD Wallets for Cardano", 2019. https://cips.cardano.org/cip/CIP-1852
- **[JSON Schema]** Wright, A., Andrews, H., Hutton, B., Dennis, G., "JSON Schema: A Media Type for Describing JSON Documents", Internet-Draft, 2020. https://json-schema.org/draft/2020-12/schema

### Informative References

- **[Bloom's Taxonomy]** Anderson, L.W., Krathwohl, D.R. (Eds.), "A Taxonomy for Learning, Teaching, and Assessing", Longman, 2001.
- **[ESCO]** European Commission, "European Skills, Competences, Qualifications and Occupations". https://esco.ec.europa.eu
- **[O*NET]** U.S. Department of Labor, "O*NET OnLine". https://www.onetonline.org
- **[iroh]** number0, "iroh — Content-addressed data distribution". https://iroh.computer
- **[libp2p]** Protocol Labs, "libp2p — Modular peer-to-peer networking framework". https://libp2p.io
- **[Cardano]** Hoskinson, C., "Cardano", IOHK. https://cardano.org
- **[Tauri]** Tauri Contributors, "Tauri — Build desktop and mobile apps with web frontend". https://tauri.app
- **[pallas]** TxPipe, "Pallas — Cardano primitives in Rust". https://github.com/txpipe/pallas
- **[BBS+]** Decentralized Identity Foundation, "BBS+ Signatures v2023" — referenced from §14.18.3 for future zero-knowledge presentation compatibility. https://identity.foundation/bbs-signature/
