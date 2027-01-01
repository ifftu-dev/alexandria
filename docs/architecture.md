# Alexandria — Architecture

Status: live
Updated: 2027-01-01

> Offline-first, trustless, multi-platform.

Credentials are W3C Verifiable Credentials ([ADR 0001](adr/0001-vc-first-credentials.md)). A completion credential is self-issued locally at claim time from the learner's persisted graded submissions; a Cardano completion witness is optional. Reputation is computed from verified credentials, and a course author may require exact course-version endorsements. Status changes are issuer-bound; there is no challenge or escrow path ([ADR 0003](adr/0003-credential-authority.md)). Cardano is used only for VC integrity anchoring, the optional completion witness and DAO governance.

---

## Table of Contents

1. [Design Philosophy](#1-design-philosophy)
2. [System Overview](#2-system-overview)
3. [Per-Profile Identity & Wallet](#3-per-profile-identity--wallet)
4. [Database](#4-database)
5. [Content Storage (iroh)](#5-content-storage-iroh)
6. [P2P Networking](#6-p2p-networking)
7. [Cardano Integration](#7-cardano-integration)
8. [Credential Pipeline](#8-credential-pipeline)
9. [Governance](#9-governance)
10. [Frontend](#10-frontend)
11. [IPC Boundary](#11-ipc-boundary)
12. [Security Model](#12-security-model)
13. [Verifiable Credentials Layer](#13-verifiable-credentials-layer)
14. [Standards Packages and Learning Records](#14-standards-packages-and-learning-records)

---

## 1. Design Philosophy

Alexandria eliminates all servers. Every user runs a full node — a native
application (desktop or mobile) that contains the entire platform:
database, content store, P2P networking, wallet, and UI. There is no
central API, no hosted database, and no Docker infrastructure.

**Core principles**:

- **Offline-first**: Every operation works without network access. Sync
  is opportunistic, not required.
- **Self-sovereign identity**: Your 24-word mnemonic IS your account.
  No email, no password recovery service, no OAuth provider.
- **Trustless verification**: Credentials can be verified locally and
  offline today. Optional Cardano anchoring and validator-backed
  enforcement exist in the design, but some deployment paths remain
  incomplete.
- **Privacy by architecture**: Raw behavioral data (Sentinel) never
  leaves the device. Signed evidence travels over P2P, but only
  derived scores — never biometrics.

---

## 2. System Overview

```
+-------------------------------------------------------+
|                    Tauri v2 Shell                      |
|                                                       |
|  +----------------+         +----------------------+  |
|  |   Vue 3 UI     |--IPC--->|    Rust Backend      |  |
|  |   (WebView)    |  IPC    |                      |  |
|  |                | cmds    |  +----------------+  |  |
|  |  Vue pages     |         |  |   SQLite DB    |  |  |
|  |  + components |         |  |  local schema  |  |  |
|  |  + composables|         |  |   82 migrations|  |  |
|  +----------------+         |  +----------------+  |  |
|                             |                      |  |
|                             |  +----------------+  |  |
|                             |  |  iroh store    |  |  |
|                             |  |  BLAKE3 blobs  |  |  |
|                             |  +----------------+  |  |
|                             |                      |  |
|                             |  +----------------+  |  |
|                             |  | Encrypted Vault|  |  |
|                             |  | (Stronghold or |  |  |
|                             |  |  portable)     |  |  |
|                             |  +----------------+  |  |
|                             |                      |  |
|                             |  +----------------+  |  |
|                             |  | libp2p swarm   |--+-->  P2P Network
|                             |  +----------------+  |  |
|                             |                      |  |
|                             |  +----------------+  |  |
|                             |  | ChainHttpClient|--+-->  Cardano (preprod)
|                             |  | + N2N relays   |  |
|                             |  +----------------+  |  |
|                             +----------------------+  |
+-------------------------------------------------------+
```

All state lives on the user's machine, organised **per profile** so a single device can host multiple isolated learners (see [`multi-user-profiles.md`](multi-user-profiles.md)):

| Store | Path (relative to app data dir) | Purpose |
|-------|--------------------------------|---------|
| Profile index | `profiles_index.json` | **Public** sidecar — display names, avatars, colors, timestamps. Rendered by the picker before any vault is unlocked. Holds no keys, DIDs, or stake addresses. |
| SQLite | `profiles/<uuid>/alexandria.db` | Relational data (courses, skills, evidence, governance) — per profile |
| Vault (desktop) | `profiles/<uuid>/vault/alexandria.stronghold` | IOTA Stronghold encrypted wallet keys and mnemonic — per profile |
| Vault (mobile) | `profiles/<uuid>/vault/vault.bin` | AES-256-GCM + Argon2id encrypted wallet keys and mnemonic — per profile |
| iroh | `profiles/<uuid>/iroh/` | Content-addressed blobs (course HTML, profiles) + per-profile node secret |
| Plugins | `profiles/<uuid>/plugins/` | Installed plugin bundles — per profile |
| Video cache | `profiles/<uuid>/videocache/` | Transient plaintext media for the asset protocol — per profile and purged during successful lock cleanup |

Default data directory: `~/Library/Application Support/org.alexandria.node/` (macOS).

The pre-profile single-vault layout is unsupported: it is detected, reported and left untouched, and the app onboards a fresh profile (see `src-tauri/src/profile/legacy_layout.rs`).

---

## 3. Per-Profile Identity & Wallet

Each user profile owns an independent identity. Switching profiles tears down all per-profile services (vault, DB, iroh, libp2p) and rebuilds them for the newly-unlocked profile — see `AppState::start_active_profile` / `stop_active_profile` in `src-tauri/src/lib.rs`. Two profiles on the same device are network-indistinguishable from two devices on the same LAN.

### Key Derivation

```
24-word BIP-39 mnemonic
    |
    v
BIP32-Ed25519 master key (Icarus / CIP-1852 via pallas-wallet)
    |
    +-- m/1852'/1815'/0'/0/0 --> payment key (signing + verification)
    |                              +-- bech32: addr_test1...
    |                              +-- libp2p Ed25519 keypair
    |                                    +-- PeerId: 12D3KooW...
    |
    +-- m/1852'/1815'/0'/2/0 --> stake key
                                   +-- bech32: stake_test1...
```

The payment key (m/1852'/1815'/0'/0/0) serves as:
1. Cardano payment signing key
2. GossipSub message signing key (envelope signature in `SignedGossipMessage`)
3. Content/profile document signing key
4. DID-key signing material for the VC layer

The libp2p peer identity is derived **per device** via `HKDF(payment_key, device_id)` so the same mnemonic on two devices produces distinct `PeerId`s. The stake key (m/1852'/1815'/0'/2/0) is used to sign `stake_pubkey_registration` transactions that bind a stake address to a gossip-envelope public key — see [`docs/stake-pubkey-registry.md`](./stake-pubkey-registry.md).

### Vault Storage

Keys are stored in an encrypted vault. The implementation varies by platform:

**Desktop (IOTA Stronghold)**:
- Password → Argon2id (64 MB, 3 iterations, 4 lanes) with random salt → derived key
- Mnemonic stored encrypted at a fixed vault path
- Vault file: `profiles/<uuid>/vault/alexandria.stronghold` (binary, encrypted at rest)

**Mobile (Portable AES-256-GCM + Argon2id)**:
- Password → Argon2id (64 MB, 3 iterations, 4 lanes) with random salt → 256-bit key
- Mnemonic encrypted with AES-256-GCM (random 96-bit nonce)
- Vault file: `profiles/<uuid>/vault/vault.bin` (nonce + ciphertext)

`vault_salt.bin` beside either vault holds the salt. A password is checked
only by decrypting the vault. Missing or misshapen vault files are
reported as damaged, not as a wrong password.

App data is private to the owning account on Unix desktops and stays out of
phone backups and device transfers (`src-tauri/src/profile/at_rest.rs`, and the
Android manifest).

Both share the same lock/unlock cycle: lock clears in-memory keys, unlock re-derives from mnemonic. Locking the active profile also tears down its iroh node and libp2p swarm; unlocking a different profile rebuilds them rooted at the new profile's directory.

### Lifecycle ownership and cleanup limits

The frontend hides private content immediately when locking starts and displays
`Locking…`. It finishes required frontend cleanup, including Sentinel's final
session write with the original profile token, before requesting backend lock.
A cleanup failure leaves the lock screen visible with retry; another unlock is
not admitted until cleanup succeeds. Late activation responses cannot restore
the hidden profile. Hiding content is not proof that backend resources have
already stopped.

Backend profile transitions are serialized. Sensitive commands and background
passes hold generation-bound operation leases (`profile::scope`); backend lock
closes admission and drains those leases before replacing profile resources.
The periodic Cardano/device-sync/guardian worker opts into
`ProfileLease::run_until_closed`: closing admission drops its cancellable pass
future before the lease is released. This applies to the audited provider/P2P
awaits and owned local work in that pass, not arbitrary detached native jobs or
`spawn_blocking` tasks. Ordinary admitted IPC calls retain their leases until
they finish. Synchronous work cannot be interrupted while it is executing.
After tutoring releases its native media handles, backend cleanup purges the
active profile's materialized plaintext video-cache contents. A purge failure is
a lock failure and keeps new unlocks disabled; the cache directory itself is
retained for reuse. The asset-protocol scope is not expanded to PDFs or images.

Journal-integrated Cardano submissions persist the exact signed bytes, hash,
operation identity, and recovery context before the POST. Cancellation or a lost
response does not prove rejection: the durable operation remains outcome unknown
and is reconciled as the same transaction when that profile is next available.
A signed operation is never automatically rebuilt as a replacement. Unsigned
completion intents keep their frozen evidence and persisted retry schedule.

Verification includes a loopback provider stalled during submission, production
lock cleanup using temporary encrypted profile databases/vaults, switching to a
second profile before the late response, and reopening the original profile to
reconcile the same transaction. It is not real-camera, mobile-device, live-chain,
or end-to-end teardown latency acceptance. The approved 10-second connection and
30-second total provider limits are not yet globally enabled; remaining raw
submission paths and native teardown still need review. Clearing frontend private
references is not guaranteed memory zeroization, and legacy behavioral/face
calibration in localStorage has not been migrated to encrypted storage.

### Workspaces, Roles & Guardianship

**Workspaces** (Learn, Teach, Family and Hiring) decide what is on screen: the
menu, the highlight, the phone tabs and the start page. They are built in and
listed in `src/workspaces/registry.ts`. A workspace never grants a right, and
no command reads which ones are added
([ADR 0011](adr/0011-workspaces-are-views.md)). Each route names its workspace
or `core`, and the type check fails without it. Opening a screen moves the app
to its workspace (`useWorkspace`).

**Roles** sit underneath. Every profile is a learner; adding Teach adds the
`instructor` role and adding Family adds `parent`. Removing the workspace
leaves the role. The set lives in `local_identity.account_roles` (JSON array;
always contains `learner`), and `domain::identity::normalize_roles` is the one
place it is validated: it re-inserts `learner` whatever a caller sends.

A supervised profile needs guardian approval for a remote model connection, a
record destination and each organisation grant, including a skills-only grant.
A guardian can withdraw approval. Narrowing a share, stopping sync and
revoking access take effect immediately. Approval queues stay on the devices
that exchanged the request.

- **Route rights.** A route that needs something says so in `meta.right`:
  `author`, `teach` or `family` (`src/router/routeRights.ts`). `teach` also
  admits somebody who helps on another person's course without the role. Without
  the right, the person sees an explanation in place of the screen. This is
  only for display; the command behind the screen makes the real check.
- **Age gating.** Everybody provides a `birthdate` (ISO-8601, kept on-device and
  excluded from the public `SignedProfile`). Age is **recomputed** via
  `domain::identity::is_minor(birthdate, today)` on every unlock — never stored —
  so turning 18 resolves automatically. A self-asserted birthdate VC is issued
  so "store in records" is satisfied VC-first.
- **Activation.** A minor learner starts `activation_state = pending_guardian`
  and is funnelled to a holding screen (`GuardianGate.vue`) by the router guard.
  The profile flips to `active` — unblocking the app — only once a guardian link
  is established over `{protocol_namespace}/guardian/1.0` (see
  [`protocol-specification.md`](protocol-specification.md#guardian-link-protocol)).
  This is deliberately **cross-device and cross-user**: the parent is a separate
  identity on their own device, so oversight can never be forged locally.
  Any profile that waits for a guardian, including one whose last guardian link
  ended, can use only the commands listed in `profile/scope.rs`: the guardian
  link, help requests, and the first setup steps that stay on the device. The
  activation value is kept in memory (`db/activation.rs`) and follows every
  database change to it, so commands and background work read it without
  waiting for the database. Accepting a guardian invitation needs an active
  adult profile with the parent role.
- **What a profile may send.** `outbound.rs` decides in one place whether a
  profile may contact an outside party, from its activation, the holder's age
  and what a guardian approved. Every Alexandria Cloud request needs the
  `Permit` it returns, and a profile that cannot be read gets none. A
  supervised learner presents credentials, or starts an organisation's
  assessment, only after a guardian has approved access for that organisation.
  Taking something back (withdrawing an application, ending a share, revoking a
  grant) is allowed at every age and while a profile waits.
- **Authoring & oversight.** Instructors get a unified course/tutorial
  **composer** (`/instructor/composer`, superseding the old
  `CourseNew`/`CourseEdit`/`TutorialNew` pages) plus a dashboard (per-course
  learner progress) and a submissions **inbox**. Parents get a guardian
  dashboard listing each linked child and their synced activity.

Privacy: guardianship VCs, birthdates, and `guardian_*` tables never enter
device-sync (`SYNCABLE_TABLES`) or gossip — an invariant covered by unit tests.

---

## 4. Database

**Engine**: SQLCipher (rusqlite 0.38, `bundled-sqlcipher`) — per-profile DBs are encrypted, opened with `PRAGMA key`

The [database schema reference](database-schema.md) lists the migrations in `src-tauri/src/db/schema.rs` and the full table inventory.

| Domain | Tables |
|--------|--------|
| Identity | `local_identity`, `peer_profiles`, `username_claims` |
| Taxonomy | `subject_fields`, `subjects`, `skills`, `skill_prerequisites`, `skill_relations`, `taxonomy_versions` |
| Courses | `courses`, `course_chapters`, `course_elements`, `element_skill_tags` |
| Learning | `enrollments`, `element_progress`, `course_notes`, `video_bucket_signals` |
| Credentials | `credentials`, `credential_status_lists`, `key_registry` |
| Reputation | `reputation_assertions`, `derived_skill_states`, `derived_skill_state_history`, `reputation_snapshots`; skill states and reputation rows record input fingerprints |
| Completion persistence (local-only) | `completion_claims`, `completion_witness_requests`, `course_completion_endorsements`; enrollments and claims freeze exact course-document identity/policy |
| Integrity | `integrity_sessions`, `integrity_snapshots` |
| Interviews | `interview_sessions`, `interview_participants`, `interview_criteria`, `interview_transcript_segments`, `interview_notes`, `interview_followups` |
| P2P | `peers`, `pins`, `sync_log`, `catalog` |
| Governance | `governance_genesis_trust_anchors` |
| Content | `content_mappings` |
| Sync | `devices`, `sync_state`, `sync_queue` |
| Tutoring | `tutoring_sessions` |
| Classrooms | `classrooms`, `classroom_members`, `classroom_join_requests`, `classroom_channels`, `classroom_messages`, `classroom_calls`, `classroom_group_keys` |
| Settings | `app_settings` |

Migration 93 adds notebook anchors for courses, lessons, lesson sections and
video timestamps. Learners can explicitly attach a note or a notebook to an AI
chat and review that context before sending it. Playback and note timeline
signals are bucketed in the active profile's local database. The app keeps
those signals on the device.

### Key Design Decisions

- **Deterministic IDs**: `hex(blake2b_256(parts.join("|")))` instead of server-generated UUIDs
- **Singleton identity**: `local_identity` has `CHECK (id = 1)` — exactly one row, the active profile's owner. Because each profile has its own SQLCipher database, "singleton" is scoped per profile, not per device.
- **No server tables**: No `refresh_tokens`, `oauth_accounts`, or session management
- **Content stored externally**: Course HTML and profiles live in iroh blobs, referenced by BLAKE3 hash
- **Settings live in `app_settings`**: One unified per-profile key-value table with a `scope` discriminator (`'sync'` propagates to the user's other devices; `'device'` stays here). The Rust-side typed registry (`settings::registry::keys`) is the source of truth for valid keys + defaults — the table only stores user-overridden values. See [Settings](settings.md).

### Network identity and configuration

The app embeds `src-tauri/resources/networks/preprod.json` and validates it
before opening the profile manager. The strict version-1 profile owns the
network ID, Cardano network and magic, relay PeerIds and DNS names, public
fallback IPs, HTTPS registry origins, receipt issuers, stake-registry founder
keys, the signed bootstrap-registry SHA-256 identity, optional service
identities, and the intended protocol namespace. The profile is parsed with the
verifier's bounded strict JSON parser. Structural limits, unknown fields,
duplicate JSON keys, unsafe numbers, placeholders, malformed trust roots, inconsistent optional-service
settings, and a bootstrap-registry digest mismatch prevent application setup.

`profiles_index.json` is format version 2 and records an immutable `network_id`
for every profile. The manager rejects a version-1 index, a future index format,
or any profile whose network differs from the embedded profile. New-profile and
mnemonic-restore IPC requests must name the expected network.

The profile supplies relay discovery, relay receipt trust, bootstrap
founder keys, HTTPS relay-registry origins, optional `chain_providers` and
`cardano_relays`, the optional governance anchor, DHT provider-record key
namespacing, and the `protocol_namespace` (`{protocol_namespace}/...`) used for
all 28 wire protocol IDs (`p2p::protocols::WireProtocols`).

See [Database Schema](database-schema.md) for the full DDL.

### Profile-fenced database executor

Interactive commands already migrated from direct SQLite locking submit work to
one bounded executor thread that owns access to the existing single connection.
Synchronous SQL therefore does not block a Tokio runtime worker. Every production
job carries the active profile lease: work still waiting when profile admission
closes is rejected before it can acquire the database, while a transaction that
has started retains its lease and finishes before lock cleanup may reuse the
shared slot. Network, provider, and vault operations are kept outside executor
closures. A job that panics while holding the connection is caught inside the
guard: any transaction it left open is rolled back and the caller receives an
error, so the shared database mutex is not poisoned and later jobs still run.

The waiting queues reserve 16 learner, 8 instructor, and 8 background slots.
Filling one lane cannot consume another lane's reservation. A full lane rejects
new work immediately with a retryable busy error instead of allocating an
unbounded backlog. When all lanes remain backlogged, dispatch follows an exact
8 learner : 4 instructor : 1 background schedule; empty lanes are skipped so
the connection does not idle. Warnings report queue time, shared-slot lock wait,
and SQL/closure execution separately against 250 ms learner, 500 ms instructor,
and 2 s background diagnostic thresholds.

This is a staged cutover, not a claim that every database caller has migrated or
that the thresholds are device SLAs. Lifecycle/startup code and command modules
with more complex external-I/O boundaries still use direct exclusive access.
The executor has no read pool, and representative mobile measurements, lock
latency, battery cost, backlog recovery, and end-to-end user-facing overload
handling remain release acceptance work.

### Shared migrations and scoring inputs

The app and CLI use `db::run_migrations_on_connection`: applied `(version, name)` records must be a supported schema prefix, and each migration's DDL/data changes and tracking record commit together. A failed migration rolls back before retry. Migration 1 is a baseline that replaced the earlier chain; a database from that chain is refused with an actionable message, not upgraded.

Scoring reads `credentials` directly, re-verifies each input, and records a fingerprint of the credential, status-list, issuer-key, supersession and endorsement state behind every derived skill state and reputation row. Readers compare fingerprints before presenting a cached value, so a revoked, altered or removed input forces recomputation, and a failed recomputation rolls back without reinstating a stale score. Workload latency and memory budgets still require the planned device benchmarks.

---

## 5. Content Storage (iroh)

**Engine**: iroh 1.6.0 / iroh-blobs 0.105 with `fs-store` backend (`aws-lc-rs` TLS provider)

iroh provides a BLAKE3 content-addressed blob store. Content is
identified by its hash, ensuring integrity and deduplication.

### Two transports, and which does what

Alexandria runs **two independent networking stacks**. They are not redundant
and neither can currently do the other's job:

| | libp2p (§6) | iroh (this section) |
|---|---|---|
| Carries | mesh: discovery, gossip, sync, pairing, guardian, username receipts | content blobs, tutoring media (MoQ), room presence, room chat/captions |
| Relays | Circuit Relay v2 + DCUtR, self-hosted | iroh relays |
| Discovery | private Kademlia DHT | DNS / pkarr |
| Identity | libp2p `PeerId` | iroh `EndpointId` |

Each device therefore holds **two Ed25519 identities**, generated and persisted
independently, and there are **two gossip implementations** in the binary
(`libp2p::gossipsub` in `p2p/network.rs`, `iroh_gossip` in
`content_store/node.rs`).

### Relay and discovery dependency

`ContentNode::start` builds its endpoint with
`Endpoint::builder(iroh::endpoint::presets::N0)`, which is iroh's default
preset: **n0's public relay servers and n0's DNS discovery**.

This matters and is easy to miss. The libp2p relays are self-hosted, are
listed in an on-chain registry, and anyone can run one. The iroh side is not
equivalent — when a direct connection cannot be established, blob transfer and
tutoring media fall back to relays operated by a third party (N0, INC), and
node discovery resolves through their DNS. Traffic stays end-to-end encrypted,
so a relay cannot read content, but it does observe connection metadata: which
endpoints talk to each other, when, and how much.

Self-hosting iroh relays and pointing the endpoint at a custom `RelayMap`
removes the dependency. Until that happens, "no central server" is true of
the libp2p mesh and of application state, but not of iroh's fallback path.

### MoQ is registered unconditionally, and open only to a call's members

The router accepts three ALPNs — `iroh_blobs`, `iroh_gossip`, and `live::ALPN`
(Media over QUIC). The MoQ handler is **not** gated behind the
`tutoring-video*` features or any `cfg`. The feature flags gate only the codec
layer (ffmpeg, VideoToolbox, Opus), not the protocol registration.

A media connection belongs to one call. The room ticket carries a secret beside
the gossip topic, and both ends prove they hold it before any MoQ traffic: a
keyed BLAKE3 value over both endpoint ids and a fresh random value from each
side (`crates/iroh-moq/src/membership.rs`). A connection that does not prove
membership of a call this device is in is closed, so with no call open every
media connection is closed. Each call has its own broadcasts and sessions, and
leaving it closes them. The ticket admits its holder, so it travels only to the
people invited to the call.

### Live rooms, captions, and interview records

Tutoring owns the live-room lifecycle, media, invitations, chat, and
participant-controlled captions. Caption speech recognition is exposed only
when the WebView supports the explicit `processLocally` control. Final text
segments are sent over the encrypted iroh room gossip channel with the internal
`ALXTR1` prefix; this is not a libp2p global gossip topic. Tutoring retains the
caption list in memory and clears it when the room is left.

Each participant announces its room display name over the same channel, with a
`host` flag set by the device that opened the room. The session row keeps the
host's DID and name (a hosting device records its own) and up to eight guest
names, so past sessions can say who hosted and who came.

The interview assistant reuses that transport but persists a separate record in
the active profile's SQLCipher database. A remote caption becomes an interview
transcript segment only after it is matched to a participant who consented to
transcription. Interview tables never enter cross-device sync or global gossip,
and their configured expiry is enforced by the interview list/purge command.
An organisation can also hold an interview in Alexandria: a panelist's join
link from Alexandria Cloud opens an interview session as a panel seat, the
first panelist in opens the tutoring room and posts its ticket to Cloud, and
the candidate fetches it with a request signed by their own key. Only the
scorecard a panelist sends leaves the device.
See [Interview Assistant](interview-assistant.md).

### Operations

| Operation | Description |
|-----------|-------------|
| `add_bytes(data)` → hash | Store content, get BLAKE3 hash |
| `get_bytes(hash)` → data | Retrieve by hash |
| `has(hash)` → bool | Check existence |

### Resolution Chain

When resolving content by CID or hash:

1. **Local iroh store** — instant, offline
2. **iroh peer fetch** — pull from PinBoard pinners over the P2P network.
   Every peer fetch carries a byte limit: the size the course states for the
   content, or the 1 GiB imported-package ceiling (`UNSTATED_SIZE_MAX_BYTES`)
   when it states none. The blob's verified size is read before the rest is
   requested; a blob over the limit is stopped, nothing of it is kept, and the
   next provider is tried
3. **Public URL fallback** — fetch from the mapped public URL origin over HTTP, then cache into the iroh store

### Content Types

- **Course documents**: Signed JSON with chapters, elements, content hashes and the teaching roster (owner, then co-instructors)
- **User profiles**: Signed JSON with display name, bio, avatar CID, skills
- **Standards package archives**: one SCORM or cmi5 archive per package element, addressed by the BLAKE3 hash of its bytes. A published course's archives are fetched by hash like its other content.

Documents use Ed25519 signatures for authenticity verification; an archive is checked by its hash.

### Per-profile lifecycle

The iroh node is a per-device **singleton** (`AppState::content_node:
Arc<ContentNode>`) but is repointed at the active profile's blob
directory on every unlock via `ContentNode::set_data_dir`. Lock
(`stop_active_profile`) calls both `Router::shutdown` AND
`Store::shutdown` — the latter is required so the blob-store actor
exits its private tokio runtime and releases the redb file lock.
Without `Store::shutdown`, a follow-up `FsStore::load` on the same
path within the same process hangs indefinitely.

---

## 6. P2P Networking

**Stack**: libp2p 0.56 via rust-libp2p

### Protocols

All 28 wire protocol identifiers (Identify, Kademlia, 7 request-response protocols, 15 static GossipSub topics, 2 dynamic classroom templates, and 2 Alexandria-owned iroh overlay identifiers) are derived from the active network profile's `protocol_namespace` (`{ns}` below, e.g. `/alexandria/preprod`) via `p2p::protocols::WireProtocols`.

| Protocol | Purpose |
|----------|---------|
| GossipSub v1.1 | Topic-based pub/sub with peer scoring |
| Kademlia | Private DHT (`{ns}/kad/1.0`) — peer discovery via relay bootstrap |
| Identify | Peer info exchange, agent version (`{ns}/id/1.0`) |
| AutoNAT | NAT reachability detection |
| Relay Server | Circuit Relay v2 server (for nodes that can serve as relays) |
| Relay Client | Circuit Relay v2 client (NAT traversal via relay) |
| DCUtR | Direct connection upgrade (hole punching) |

### Topics

| Topic | Path | Content |
|-------|------|---------|
| Catalog | `{ns}/catalog/1.0` | Course announcements |
| Taxonomy | `{ns}/taxonomy/1.0` | Retired; subscribed until coordinated removal, and every inbound message is rejected |
| Governance | `{ns}/governance/1.0` | Proposals, elections, committee updates |
| Profiles | `{ns}/profiles/1.0` | User profile announcements |
| Opinions | `{ns}/opinions/1.0` | Subjective ratings on courses, peers |
| Peer Exchange | `{ns}/peer-exchange/1.0` | Known peer address propagation |
| VC DID | `{ns}/vc-did/1.0` | `did:peer:4` document announcements; peers hash-verify the long-form document and envelope signer before caching in `key_registry` and promoting pending credentials (rotation fields are ignored) |
| VC Status | `{ns}/vc-status/1.0` | The issuer's signed status list documents |
| VC Presentation | `{ns}/vc-presentation/1.0` | Opt-in selective-disclosure presentation envelopes |
| PinBoard | `{ns}/pinboard/1.0` | PinBoard pinning commitment observations |
| Plugins | `{ns}/plugins/1.0` | Community plugin announcements |
| Plugin Attestations | `{ns}/plugin-attestations/1.0` | Reserved compatibility topic; subscribed and scored, but grants no authority and has no inbound persistence handler |
| Sentinel Priors | `{ns}/sentinel-priors/1.0` | Retired; subscribed until coordinated removal, and every inbound message is rejected |
| Goal Templates | `{ns}/goal-templates/1.0` | Retired; subscribed until coordinated removal, and every inbound message is rejected |
| Question Banks | `{ns}/question-banks/1.0` | Retired; subscribed until coordinated removal, and every inbound message is rejected |

The taxonomy, governance, Sentinel prior, goal-template, and question-bank topics are still subscribed and validated, but release builds reject every inbound message on them before any database read or write (no rows, sync-log entry, or UI event) until handlers consume verified committee outcome certificates. Their apply paths are deleted; the handlers only reject.

Seven request-response protocols (libp2p `request-response` + CBOR
codec) run alongside the gossip mesh and are not part of the
gossip-topic set: `{ns}/vc-fetch/1.0` handles
authority-respecting credential pull, `{ns}/sync/1.0`
carries AES-256-GCM-sealed cross-device sync payloads between paired
devices, `{ns}/private-review/1.0` carries private review delivery, and
`{ns}/guardian/1.0`, `{ns}/graph-fetch/1.0`,
`{ns}/profile-fetch/1.0`, and `{ns}/username-reg/1.0` carry
the guardian link, public skill-graph, public profile, and username-receipt
exchanges.

### Message Flow

1. Serialize domain payload to JSON
2. Sign with Cardano Ed25519 key
3. Wrap in `SignedGossipMessage` envelope (payload + signature + public_key + stake_address + timestamp)
4. Publish to GossipSub topic

### Validation Pipeline (6 steps)

1. **Signature** — Ed25519 verify (covers all envelope fields: topic, timestamp, stake_address, payload)
2. **Identity Binding** — for privileged topics (taxonomy, governance, Sentinel priors, goal templates, question banks, and the reserved plugin-attestation compatibility topic) the `(stake_address, public_key)` pair MUST appear in the local `stake_pubkey_registry` within the current validity window; non-privileged topics skip this step. Registry validation of the reserved topic does not grant domain authority. See [`docs/stake-pubkey-registry.md`](./stake-pubkey-registry.md).
3. **Freshness** — within ±5 minutes
4. **Dedup** — Blake2b-256 hash in LRU cache (100K entries, least-recently-used eviction)
5. **Schema** — strict JSON within the gossip payload limits (no duplicate keys, unsafe numbers, hostile nesting, oversized collections or trailing bytes); the envelope itself is decoded under its own limits before step 1
6. **Authority** — the taxonomy, governance, Sentinel-prior, goal-template and question-bank handlers reject every message; their legacy apply paths and committee-membership checks against local governance tables are deleted

Validation outcomes feed directly into gossipsub peer scoring: `Reject` on signature, envelope-parse, or identity-binding failure penalises the source through the per-topic `invalid_message_deliveries` weight (see `p2p/scoring.rs`); `Accept` rewards first-delivery scoring for valid messages.

### Rate Limiting

Per-peer token-bucket rate limiter (20 messages per 60 seconds, 1 refill per 3 seconds) applied before the validation pipeline. Peer state is cleaned up on disconnect.

### Dynamic Topics

In addition to the 15 global topics, classrooms use per-classroom dynamic topics under `{protocol_namespace}`:
- Message topic: `{ns}/classroom/{id}/1.0`
- Meta topic: `{ns}/classroom/{id}/meta/1.0`

Nodes subscribe/unsubscribe as they join/leave classrooms.

### Classroom End-to-End Encryption

Classroom members are known by their short-form `did:peer:4`. A join request carries the requester's long-form DID document; the classroom accepts it only when the document's `#key-ed25519` is the key that signed the request, and records the DID the document hashes to. Classroom envelopes carry no stake address.

Classroom traffic is encrypted with AES-256-GCM under a per-classroom group key (`classroom::keys`):

1. **Key generation** — the owner's device creates version 1 of a random 256-bit group key when the classroom is created.
2. **Key distribution** — the key travels inside the owner's per-member classroom snapshot, which is sealed to the member's `#key-xwing` with X-Wing (`AXW1`). There is no separate key message.
3. **Encryption** — every message and every membership event is sent as `{classroom_id, key_version, sealed}`, with associated data naming the classroom, the topic (message or meta) and the key version. Only a join request, a sealed snapshot and a notice addressed to one person travel without the group key; anything else that arrives unencrypted is dropped. A device keeps every key version it holds and never replaces or lowers one.
4. **Key rotation** — when a member leaves or is removed, the owner's device creates the next key version, bumps the classroom revision and queues fresh snapshots for the remaining members. A member that sees a newer version than it holds asks the owner for a fresh copy.

Database table: `classroom_group_keys` (one row per classroom and key version). The owner keeps each member's DID document on `classroom_members.did_document` so a new key can be sealed to them.

### Cross-Device Sync

Private encrypted sync between devices sharing the same mnemonic:

- Sync key: `blake2b_256(signing_key_bytes ++ "alexandria-cross-device-sync-v1")`
- LWW (Last-Writer-Wins) merge for enrollments, progress, notes
- Append-only merge for evidence records
- SQL injection prevention via table name allowlist

Paired devices merge course completion and the last lesson opened independently.
Completion belongs to the `enrollments` row. Opening a lesson updates the
enrolment’s `enrollment_bookmarks` row, which has its own `updated_at`.
If a learner opens a lesson offline on one device and completes the course on
another, sync preserves both changes. When two devices open different lessons,
the newer bookmark wins. Restarting the course clears the shared bookmark.

Each device keeps text-lesson scroll offsets in the active profile’s
`reading_positions` table, keyed by course and lesson. The player restores the
offset after the lesson layout is ready. Completing the lesson clears its local
offset, including when completion arrives from a paired device.

See [Protocol Specification](protocol-specification.md) for full wire formats.

---

## 7. Cardano Integration

**Network**: Preprod testnet
**Port**: `cardano::ledger::Ledger` (single trait for all on-chain reads and writes, backed by keyless multi-endpoint `cardano::chain_http::ChainHttpClient` with ordered provider failover and concurrent N2N relay submission)
**Tx builder & evaluator**: pallas 0.35 (Conway era), local Phase-2 Plutus evaluation via `cardano::evaluate` (`uplc` 1.1.24 with protocol-parameter cost models), and Ouroboros N2N submission via `cardano::relay_submit` (`pallas-network` 0.35.1)

### Capabilities

| Feature | Implementation |
|---------|---------------|
| Chain HTTP access | `ChainHttpClient` over ordered `chain_providers` from the network profile, or per-device `cardano.chain_endpoint` / `ALEXANDRIA_CHAIN_ENDPOINT` override (keyless by default; optional `cardano.chain_api_key` / `ALEXANDRIA_CHAIN_API_KEY`). Fails over across providers on connect error, timeout, HTTP 429, and HTTP 5xx |
| UTxO queries | Cardano HTTP REST (`/addresses/{addr}/utxos`) |
| Protocol parameters | Cardano HTTP REST (`/epochs/latest/parameters`, including `cost_models_raw` and execution budgets) |
| Plutus script evaluation | Local Phase-2 evaluation in `cardano::evaluate` via `uplc` using chain protocol-parameter cost models (no remote `/utils/txs/evaluate` call) |
| Transaction submission | Concurrent fan-out (`submission::fanout_submit`) across `ChainHttpClient` (`POST /tx/submit`) and configured Ouroboros N2N `cardano_relays` (`cardano::relay_submit`, TxSubmission v2 over `pallas-network`); `Ledger::receipt` remains the sole confirmation signal |
| Fee estimation | Linear fee model from protocol params plus locally evaluated Plutus ExUnits |
| VC integrity anchoring | Metadata-only tx (label 1697) timestamping a Merkle root over a batch of canonical VC hashes; fee from the `anchor_sponsor` script or the issuer |
| Completion-witness minting | Merkle-root completion witness; validator deployed |
| Reputation snapshots | Signed as-of `DerivedCredential`; optional metadata-only anchor of its canonical VC hash |
| Governance metadata | DAO/election/proposal tx builders and queue records; validator-backed enforcement is still pending |
| Coin selection | Greedy UTxO selection with min-ADA enforcement |

### Transaction Types

1. **VC Integrity Anchor** — Transaction (label 1697) that timestamps a Merkle root over a batch of canonical W3C Verifiable Credential hashes without publishing credential content. The `anchor_sponsor` validator pays the fee when deployed; each credential keeps a receipt proving its leaf.
2. **Completion Witness** — Mints a completion witness keyed to the Merkle root of a learner's graded element submissions; the completion validator is deployed.
3. **Reputation Snapshot** — Local signed `DerivedCredential` over all currently eligible evidence; optional metadata-only VC-hash anchor uses the credential queue

The operator governance transaction queue (DAO creation, election finalization, committee install, proposal-outcome anchors) is deleted.

---

## 8. Credential Pipeline

### Flow

```
Assessment completion (plugin grader → element_submissions row:
    score, grader_cid, submission_cid, grader_version)
    |
    v
claim_course_completion: assemble passing element submissions in
    course-template order → completion Merkle root
    → atomic local receipt + learner-signed SelfAssertion per skill
      + optional durable witness request (no instructor signature)
    (content-only courses with no gradeable elements issue at a
     baseline proficiency, no witness)
    |
    v
Profile-scoped background worker → Completion-witness tx (completion.ak) as an
    on-chain ANCHOR — treasury-funded when ALEXANDRIA_TREASURY_* is
    configured (learner still signs for validator identity), else
    learner-funded; failure does not block the local credential
    |
    v
Confirmed successful ledger receipt → matching completion observation
    → optional witnessed completion VC, signed by the learner
    |
    v
on_credential_accepted → distribution-based reputation
    (median/p25/p75/variance per skill, from verified credentials)
```

The completion command performs no Cardano I/O. One transaction atomically persists local claims, their reusable receipt, enrollment completion, and an optional witness intent. The same learner/course/root returns the original credential IDs on retry. Only a completion requested with Cardano configured queues an intent; later configuration alone does not enqueue earlier local-only claims. Frozen evidence survives restart, and changed evidence never inherits an earlier transaction's witness.

`cardano::completion_queue` uses the existing background worker's profile lease and unlocked wallet, verifies the saved wallet binding, and attempts at most one unsigned request per pass. Retry scheduling is durable (30-second increments, capped at five minutes, subject to the worker's cadence). Journal handoff removes signed requests from the dispatch index atomically. Receipt reconciliation and witnessed-VC issuance remain separate; backend locking cancels the audited worker pass before releasing its lease, rather than switching a profile underneath it. The UI queries indexed local witness status separately from local credential progress and clears private state on locking. See [Lifecycle ownership and cleanup limits](#lifecycle-ownership-and-cleanup-limits) for implemented cancellation and remaining deadline/native-device checks; this is not a measured device-latency guarantee.

The optional witness transaction is durably checkpointed before submission. A timeout or lost response retains the same signed transaction for reconciliation; neither acknowledgement nor an uncertain outcome becomes a witnessed credential. A genuine instructor endorsement is separately signed by an attestor authorized in the exact author-signed course document. The backend exports, signs, verifies, imports, and counts exact-binding endorsements; the user-facing review and transport flow remains pending.

### Components

| Module | Responsibility |
|--------|---------------|
| `evidence/reputation` | Distribution-based reputation from verified credentials; rows are revalidated by input fingerprint before they are read |
| `evidence/thresholds` | Configurable proof thresholds per proficiency level |

Exact course-version endorsement policy and artifacts are handled by
`commands::attestation`. Credential revocation, suspension, and
reinstatement are issuer actions: the active profile must derive the same issuer
DID named by both the credential and its status list. A subject, committee, or
arbitrary peer cannot mutate another issuer's credential status.

---

## 9. Governance

### Structure

- One DAO per subject field or subject
- Each DAO identity is the domain-separated BLAKE2b-256 digest of its founding-genesis core; it identifies a DAO only once all seven founders' acceptances verify
- A founding genesis names seven independently controlled committee members; every member accepts the same core with its identity, consensus, and governance keys, and each member ID must be the short-form `did:peer:4` derived from that member's `identity_did_document` (whose `#key-ed25519` matches its declared identity public key)
- Operational submission receipts and final outcomes require five of the seven committee members
- Taxonomy, goal-template and question-bank updates have no local ratification path; the bundled taxonomy, goal templates and question banks are authoritative until a certificate-backed update path exists (see [Features](#features))

### Trust bootstrap and import

The canonical JSON founding-genesis envelope is the authoritative bootstrap artifact. It is limited to 256 KiB, contains no self-referential DAO ID, and is accepted only after canonical decoding, validation of all seven founders' three key-control signatures, bounded display and identifier text, a strict CometBFT chain-ID grammar, and integers no larger than 2^53−1. The DAO ID is derived from the canonical core alone, so re-signing an unchanged core cannot mint a second ID, while verification still requires every acceptance. The exact verified bytes are persisted when a learner explicitly pins that DAO; pinning is a single conflict-safe insert, and a differently signed valid envelope for an already pinned core succeeds without replacing the stored bytes (`newly_pinned: false`, `stored_envelope_differs: true`); a matching name or scope does not confer authority, and sync, discovery, Cardano, or an application update cannot create or replace the pin.

Portable QR codes and deep links carry discovery metadata only. A locator is limited to 2 KiB and contains the DAO ID, the BLAKE3 content hash of the canonical JSON, and two to eight content-addressed sources on distinct origins. Sources are either `iroh://<BLAKE3>` or HTTPS URLs whose unsent `#blake3=<BLAKE3>` fragment binds the expected bytes. HTTPS sources must use the default port and a public DNS name: plain `http`, userinfo, IP literals, trailing-dot hosts, and special-use names are refused. Sources are normalized and counted per origin (the iroh network or one HTTPS host), so different paths or spellings of one host count once. Only the `alexandria://governance/genesis/<dao-id>` custom scheme and the corresponding `https://alexandria.ifftu.dev/governance/genesis/<dao-id>` app link are accepted.

Import is deliberately split into three user-visible steps:

1. Opening or pasting a locator parses, normalizes, and displays its identifiers without network access or state mutation. Retrieval and the QR code use the reviewed canonical encoding, not the typed text.
2. An explicit retrieve action fetches only the reviewed sources, recomputes the BLAKE3 hash, verifies the canonical envelope and derived DAO ID, and displays every material trust fact, including the core hash and the BLAKE3 envelope hash.
3. An explicit pin action requires the learner to enter the complete derived DAO ID and stores the exact reviewed bytes.

Neither locator review nor retrieval auto-pins content. Retrieval races at most three sources, with a 10 s limit per source and 30 s overall. It performs no blocking DNS lookup inside that budget: reviewed hosts are checked without DNS, the HTTP client's connect-time resolver rejects non-public addresses, redirects are not followed, and a missing iroh blob does not fall back to any other URL mapped to the same hash.

### Features

| Feature | Status |
|---------|--------|
| Founding-genesis verification and explicit local pinning | Implemented; governance activation is not yet wired to it |
| Locator/deep-link review, verified retrieval, and QR display | Implemented; locator publishing/export and retrieval scheduling remain open |
| Local elections, nominations, committee install, proposals, operator DAO creation, and the operator governance transaction queue | Deleted, including their pages, commands, gossip apply paths and Cardano builders; inbound governance gossip is rejected before any database access until the topic is removed |
| Legacy taxonomy, goal-template and question-bank ratification | Deleted, including the ungated taxonomy proposal write, the eleven commands and the gossip apply paths; inbound update and version documents are rejected before any database access until the topics are removed |
| Per-vote / per-transition on-chain Plutus spends | Not used; the validators remain deployed upgrade artifacts |

The earlier lean local/operator model is deleted: its local SQLite state
machine, signed-vote gossip and four operator-signed Cardano facts were not the
approved five-of-seven committee model. `/community` now opens founding-genesis
review and pinning. Startup seeding is deleted: a new profile receives the
bundled taxonomy, goal templates and question banks and nothing else.

---

## 10. Frontend

**Stack**: Vue 3 + TypeScript + Vite + Tailwind CSS v4

### Pages

| Page | Route | Description |
|------|-------|-------------|
| Profile Select | `/profiles` | Multi-user picker — avatar grid + slide-in password panel. Cmd/Ctrl+Shift+U from anywhere. |
| Onboarding | `/onboarding` | Display name + password → wallet creation (new) or mnemonic restore (existing). Creates a new profile. |
| Home | `/home` | Dashboard overview |
| Courses Index | `/courses` | Browse course catalog |
| Course Detail | `/courses/:id` | Course info, chapters, enrollment |
| Course Player | `/learn/:id` | Content player (text, video, quiz) |
| Composer (new) | `/instructor/composer/new` | Create a course or tutorial (supersedes the old course editor) |
| Composer (edit) | `/instructor/composer/:id` | Edit an existing course or tutorial |
| Skills & Credentials | `/skills` | Combined surface — the user's credentials (default tab), the skill graph, and taxonomy browsing |
| Skill Detail | `/skills/:id` | Skill info, prerequisites, proofs, and related content (courses teaching it + opinions in its field, ranked by goal alignment) |
| Governance Index | `/governance` | Browse DAOs |
| Governance Trust Import | `/community/import` | Review a bounded genesis locator, explicitly retrieve and verify the canonical founding document, then explicitly pin its full DAO ID |
| DAO Detail | `/governance/:id` | DAO info, proposals, elections |
| Classrooms Index | `/classrooms` | List joined classrooms |
| Classroom Detail | `/classrooms/:id` | Channels, messages, active calls (voice/video desktop only; mobile stubs) |
| Classroom Settings | `/classrooms/:id/settings` | Role management, archive |
| Join Requests | `/classrooms/:id/requests` | Review pending join requests |
| Tutoring Index | `/tutoring` | Live tutoring sessions list |
| Tutoring Session | `/tutoring/:id` | Active video/audio/screen session |
| Interviews | `/interviews` | Interview planning and local record list, in the Hiring workspace |
| Interview Session | `/interviews/:id` | Consent/preflight and live interview workspace |
| Interview Review | `/interviews/:id/review` | Transcript, criteria coverage, summary, conclusion, and export |
| Panel Seat | `/panel/:id` | An organisation's interview opened from a panelist's join link; works without the Hiring workspace |
| Panel Review | `/panel/:id/review` | Interview review plus the scorecard sent to the organisation |
| Interview Room | `/interview-room/:id` | The candidate's way into an interview held in Alexandria |
| My Courses | `/dashboard/courses` | Enrolled courses, progress |
| Credentials | `/dashboard/credentials` | W3C Verifiable Credentials — the same view is embedded as the default tab of `/skills` |
| Reputation | `/dashboard/reputation` | Distribution-based reputation (median/p25/p75) |
| Network | `/dashboard/network` | P2P status, connected peers |
| Sync | `/dashboard/sync` | Cross-device sync status |
| Sentinel | `/dashboard/sentinel` | Integrity training, sessions |

### Design System

CSS custom properties with light/dark mode via `.dark` class on `<html>`:

- Custom component classes: `.btn`, `.card`, `.card-interactive`, `.input`, `.badge`, `.prose`
- Color system: space-separated RGB triplets (e.g., `--color-primary: 79 70 229`)
- Tailwind v4 `@custom-variant dark (&:is(.dark *))` for class-based dark mode
- FOUC prevention: inline `<script>` in `index.html` applies theme before CSS loads

---

## 11. IPC Boundary

The frontend communicates with the Rust backend through the handlers registered
in `tauri::generate_handler!`. The `commands/` directory also contains internal
helpers and platform-conditional tutoring variants, so source-file or attribute
counts do not equal the command surface. The table below is a non-exhaustive
sample of command modules; inspect `lib.rs` for the authoritative registration
list.

Only the app's own page in the `main` window may call these handlers. The bridge
script sets itself up only in that page, a permission manifest generated from
`generate_handler!` is granted to that window only, and a gate in front of the
handlers checks the window, its page and the request's origin
(`src-tauri/src/command_gate.rs`). Plugins, packages and the cmi5 unit window
work through message channels and native events instead.

| Module | Commands | Examples |
|--------|----------|---------|
| classroom | 24 | `classroom_create`, `classroom_approve_member`, `classroom_send_message`, `classroom_start_call` |
| tutoring | 16 | `tutoring_create_room`, `tutoring_join_room`, `tutoring_send_transcript`, `tutoring_toggle_video` |
| interview | 14 | `interview_create`, `interview_record_consent`, `interview_append_transcript`, `interview_generate_summary`, `interview_purge_expired` |
| taxonomy | 9 | `list_skills`, `list_subjects`, `list_skill_graph_edges`, `list_skill_graph_relations`, `tag_element_skill` |
| profile | 9 | `list_profiles`, `get_active_profile_id`, `create_profile`, `restore_profile_with_mnemonic`, `unlock_profile`, `lock_profile`, `rename_profile`, `set_profile_avatar`, `delete_profile` |
| identity | 8 | `export_mnemonic`, `is_biometric_available`, `get_wallet_info`, `get_local_did`, `get_profile`, `update_profile`, `publish_profile`, `resolve_profile` (lifecycle commands moved to `profile` module) |
| settings | 3 | `list_settings`, `set_setting`, `reset_setting` — drives the unified per-profile settings store. See [`settings.md`](settings.md). |
| credentials | 10 | `issue_credential`, `list_credentials`, `get_credential`, `verify_credential_cmd`, `revoke_credential`, `suspend_credential`, `reinstate_credential`, `allow_credential_fetch`, `disallow_credential_fetch`, `export_credentials_bundle` |
| sync | 8 | `sync_status`, `sync_now`, `sync_set_auto`, `sync_list_devices` |
| courses | 9 | `create_course`, `get_course`, `list_courses`, `set_course_completion_policy`, `publish_course` |
| attestation | 4 | `get_course_completion_endorsement_request`, `sign_course_completion_endorsement`, `import_course_completion_endorsement`, `get_course_completion_endorsement_status` |
| opinions | 6 | `publish_opinion`, `list_opinions`, `withdraw_own_opinion` |
| integrity | 6 | `integrity_start_session`, `integrity_submit_snapshot`, `integrity_get_session` |
| sentinel_ml | 11 | `sentinel_score_paste`, `sentinel_train_keystroke_ae`, `sentinel_score_keystroke_ae`, `sentinel_train_mouse_cnn`, `sentinel_score_mouse_cnn`, `sentinel_user_models_status`, `sentinel_paste_classifier_info`, `sentinel_extract_digraphs`, `sentinel_reset_user_models` |
| content | 6 | `content_add`, `content_get`, `content_resolve` |
| pinning | 5 | `declare_pinboard_commitment`, `revoke_pinboard_commitment`, `list_my_commitments`, `list_incoming_commitments`, `get_quota_breakdown` |
| storage | 4 | `storage_stats`, `storage_get_quota`, `storage_set_quota`, `storage_evict_now` |
| snapshot | 4 | `snapshot_reputation`, `submit_snapshot_tx`, `list_snapshots`, `get_snapshot` |
| reputation | 3 | `list_reputation_rows`, `get_reputation`, `recompute_reputation_for_subject` |
| enrollment | 4 | `enroll`, `update_progress`, `get_progress`, `list_enrollments` |
| elements | 4 | `list_elements`, `create_element`, `update_element`, `delete_element` |
| chapters | 4 | `list_chapters`, `create_chapter`, `update_chapter`, `delete_chapter` |
| catalog | 3 | `search_catalog`, `get_catalog_entry` |
| p2p | 4 | `p2p_start`, `p2p_stop`, `p2p_status`, `p2p_peers` |
| evidence | 1 | `list_reputation` |
| aggregation | 3 | `get_derived_skill_state`, `list_derived_states`, `recompute_all` |
| presentation | 2 | `create_presentation`, `verify_presentation` |
| plugins | 24 | `plugin_install_from_file`, `plugin_submit_and_grade`, `plugin_browse_catalog`, `plugin_list_dependencies`, capability grant/revoke, and the `irl_*` review inbox |
| health | 4 | `check_health`, `read_diag_log`, `frontend_log`, `release_secure_input` |

Note: `tutoring` has platform-specific variants. Desktop and Android share the full manager (`tutoring/manager.rs`); iOS has its own AVFoundation/VideoToolbox manager (`tutoring/manager_mobile.rs`); only targets that are neither desktop, iOS, nor Android fall back to `commands/tutoring_stubs.rs`. Counts reflect the unique commands registered for the current build; tally is approximate and shifts with each PR.

---

## 12. Security Model

### Threat Mitigations

| Threat | Mitigation |
|--------|-----------|
| Key theft | Per-profile encrypted vault — Stronghold (desktop) or AES-256-GCM + Argon2id (mobile). Compromising one profile's vault does not expose any other profile on the same device. |
| Message forgery | Ed25519 signatures on all gossip messages |
| Sybil attacks | IP colocation scoring, signed messages, subject-scoped aggregation, and independence penalties |
| Taxonomy corruption | Committee authority verification, strongest peer scoring penalty |
| Evidence inflation | Exact author-signed completion policy, allowlisted distinct-attestor thresholds, issuer/provenance weighting, anti-gaming aggregation, and behavioral integrity |
| Replay attacks | ±5 minute freshness window, Blake2b-256 dedup cache |
| Content tampering | BLAKE3 content addressing (iroh), Ed25519 signed documents |
| Hostile package script | Own `package` scheme, launch-scoped unguessable prefix, a content policy confining requests to the package origin, a bootstrap at the start of every page that removes the command bridge and network-capable interfaces, storage cleared before and after every launch, no device capabilities, an app-drawn label (§14) |

### Privacy Guarantees

- Raw biometric data (keystrokes, mouse movements, face embeddings) **leaves the device only
  when the learner sends it themselves** — a flagged session's evidence, released by them to
  contest the flag. Nothing can request it and no automatic path exists. See
  [`sentinel.md`](sentinel.md#review-and-adjudication).
- Only derived integrity scores (0.0-1.0) are stored and transmitted otherwise
- Cross-device sync is encrypted with a key derived from the wallet signing key
- Public gossip contains only evidence scores and governance actions — no personal data beyond stake addresses
- Published course documents and discussion events carry the name their author
  chose to publish: the display name, and the username only while the profile
  is public. Teaching assistants are never named in a course document.
- Interview plans, participant names, transcripts, notes, and summaries remain in
  the active profile's SQLCipher database and are excluded from cross-device
  sync and global gossip. Only participant-enabled final caption text and the
  room display name travel to current live-room peers; see
  [`interview-assistant.md`](interview-assistant.md#pii-and-privacy-boundaries).
- Package content receives a pseudonymous learner identifier derived from the
  learner's key and the package hash: stable across attempts at one package,
  unlinkable across packages. Learning records sent to a record destination or
  record share carry an identifier derived for that recipient alone, so two
  recipients cannot match records by identifier (§14). An organisation that
  receives a record share still knows the records are the learner's.

---

## 13. Verifiable Credentials Layer

VC-first credential model implemented in PRs 2–13 from the normative
spec at [`docs/protocol-specification.md`](protocol-specification.md).
The layer is local-first, signature-verifiable without
Alexandria infrastructure (§20.4 survivability).

### Six layers

1. **Identity** — four-key DIF `did:peer:4` identities (`crypto::did`,
   `#key-ed25519`, `#key-mldsa65`, reserve `#key-slhdsa192s`, `#key-xwing`),
   derived from the BIP-39 seed via domain-separated HKDF-SHA256 separately
   from Cardano and libp2p keys. A `did:peer:4` never rotates; `key_registry`
   (`did`, `long_did`) caches hash-verified long-form documents keyed by their
   57-character short form, and legacy `did:key` is rejected outright
   ([ADR 0010](adr/0010-did-peer-4-four-key-identity.md)).
2. **Credential** — W3C Verifiable Credentials with W3C Data Integrity
   proof sets carrying `eddsa-jcs-2022` and `mldsa65-jcs-2024` proofs over
   JCS-canonical bytes (`domain::vc`, `alexandria-verify`). Stored in
   `credentials` (PR 5).
3. **Status** — Bitstring Status List bitmaps per issuer in
   `credential_status_lists`: list 1 for revocation, list 2 for suspension.
   Each list is kept beside the issuer's signed list document; copies are
   ordered by its signed `validFrom`, so an older copy never replaces a newer
   one. PR 5 + PR 9.
4. **Anchoring** — Batched integrity anchors
   (`cardano::anchor_queue`). The issuer's node anchors one Merkle
   root over its queued credentials' BLAKE3(JCS) hashes per batch
   (six hours or 256 credentials) in a label-1697 metadata tx signed
   by the issuer's `#key-ed25519` key. The `anchor_sponsor` script, the
   treasury's anchoring funds, pays when the network profile names
   one; otherwise the issuer's wallet does. Each credential keeps a v2
   anchor receipt (`kind: "cardano"` with `network` + `signed_tx_cbor`,
   or `kind: "opentimestamps"`), exported in bundles. Chain access goes
   through the `cardano::ledger::Ledger` port (`ChainHttpClient` with
   ordered `chain_providers` failover + concurrent `pallas-network` N2N
   relay submission, and local `uplc` Plutus evaluation). Idle-node
   contract: silently no-ops when no chain provider or override endpoint
   is configured. A credential is `integrityAnchored` when its receipt
   folds to a root verified against the observed anchor.
5. **Aggregation** — Deterministic, explainable trust scores via
   the §14 weighted-mean + saturating-confidence pipeline
   (`aggregation::aggregate_skill_state`, PR 6) + anti-gaming
   (cluster cap, inflation z-score, PR 7). App scoring inputs are
   credentials that verify now and whose signed subject, skill and id
   match their row.
6. **Presentation** — Selective-disclosure envelopes signed by the
   subject (`commands::presentation`). JCS-canonical payload bound
   to (audience, nonce); replay-protected via `presentations_seen`.
   PR 11.

Verification is shared by the app and CLI/bundle adapters through the I/O-free
`alexandria-verify` crate. The same vectors are also checked by an independent
Node implementation. The crate's
`VerificationStore` lookups distinguish `Found`, `Missing`, and `Unavailable`.
The result distinguishes `accept`, `pending`, and `reject`: a missing referenced
status list or external issuer key stays pending; malformed evidence, a bad
signature, or a failed policy check is rejected. Pending credentials do not
count as accepted inputs.

### Survivability (§20.4)

The `commands::credentials::export_credentials_bundle` IPC ("Export all")
produces a JCS-canonical format 2.0 bundle (protocol §14.20.5): the
credentials, the issuer's signed `BitstringStatusListCredential` for every
status list they name and the device holds, anchor receipts and coverage
statements. It unlocks the issuer key so this profile's own lists are signed
again as of the export; other issuers' lists go as the documents kept when
they arrived, and a list held without one is left out. The CLI's
`credentials export` and the TUI export the same way.
`credentials::bundle::verify_offline` opens a bundle through
`alexandria_verify::bundle`, which counts a list for a credential only when
that credential's issuer signed it, and runs the shared verification without
opening a database. A bare status-bearing credential can prove its signature
but remains pending without the referenced list; the bundle supplies that
evidence, and a list the presenter could have written does not count.

Imported and verified payloads are parsed before typed decoding. The parser
enforces explicit structural limits and refuses duplicate keys, unsafe
numbers and trailing bytes. Limits by boundary:

| Boundary | Bytes | Nesting | Array elements | Object entries | String bytes |
| --- | --- | --- | --- | --- | --- |
| Credential payload (bundle, list or single credential) | 16 MiB | 32 | 4096 | 256 | 1,398,104 (base64 of the 1 MiB status bitmap) |
| Each credential in a payload | 256 KiB | 32 | 4096 | 256 | 64 KiB |
| Signed course document | 1 MiB | 16 | 4096 | 64 | 64 KiB |
| Signed profile document | 64 KiB | 2 | 16 | 16 | 16 KiB |

The per-credential limit applies wherever a credential arrives: file import,
offline verification, a guardian link, and peer import. Peer import also stops
the transfer at 256 KiB and does not retain the fetched blob. Publishing a
course or profile document applies the same limits peers enforce on
resolution, so an author cannot publish a document other nodes would refuse.

### P2P propagation

Four VC-layer gossip topics (scoped under `{protocol_namespace}`, `{ns}`):
- `{ns}/vc-did/1.0` → DID announcements
- `{ns}/vc-status/1.0` → the issuer's signed status list documents
- `{ns}/vc-presentation/1.0` → opt-in selective presentations
- `{ns}/pinboard/1.0` → PinBoard pinning commitments

Plus a request-response protocol on `{ns}/vc-fetch/1.0` for
authority-respecting credential pull. Handlers in `p2p::vc_did`,
`p2p::vc_status`, `p2p::vc_fetch`, `p2p::presentation`,
`p2p::pinboard`. PR 9 + PR 10. Dispatched from the gossip event
loop in `commands/p2p.rs` alongside `catalog`, `evidence`,
`taxonomy`, `governance`, `opinions`, and classroom topics (PR 144).

### Worked example (§26)

The aggregation engine reproduces the spec's worked example
end-to-end: `Q ≈ 0.846`, `C ≈ 0.514`, `L = 5`, `T ≈ 0.435`. See
`tests/e2e_vc/aggregation.rs` for the four assertions that pin
this on every test run.

### Implementation status

| Spec section | PR | Status |
|--------------|----|----|
| §4–§5 (DID identity; personal key rotation deleted) | PR 3 | Implemented |
| §6–§7 (credential taxonomy + canonical structure) | PR 4 | Implemented |
| §8–§10 (required fields, issuance, non-transferability) | PR 4–5 | Implemented |
| §11 (expiration, revocation, suspension, supersession) | PR 5 | Implemented |
| §12 (storage, durability, integrity anchoring) | PR 8 + PR 10 + PR 145 | Storage + anchor queue + PinBoard implemented. The anchor tick runs every 60s with the wallet derived from the unlocked keystore and batches the issuer's credentials under one Merkle root; the `anchor_sponsor` script pays when the network profile names it, else the issuer's wallet does; transactions go to Cardano preprod when the network profile lists `chain_providers` or a chain endpoint is configured (`Settings → Cardano → Chain API endpoint` / `cardano.chain_endpoint`, or `ALEXANDRIA_CHAIN_ENDPOINT`, with optional `cardano.chain_api_key` / `ALEXANDRIA_CHAIN_API_KEY`), with local `uplc` script evaluation and concurrent N2N fan-out to `cardano_relays`. The sponsor is deployed on preprod; mainnet reference-script deployment is still pending. |
| §13 (verification algorithm + acceptance predicate) | PR 4–5 | Implemented with typed accept/pending/reject results and missing/unavailable store evidence |
| §14 (trust aggregation, weights, confidence, levels) | PR 6 | Implemented |
| §15 (anti-gaming controls) | PR 7 | Cluster cap + inflation penalty implemented; cluster_issuers is per-DID until governance signals land |
| §16 (derived skill state output) | PR 6 + PR 13 | Implemented + cached |
| §17 (recruiter/consumer queries) | PR 13 | Cached lookups via `get_derived_skill_state` |
| §18 (selective disclosure) | PR 11 | Redact-and-resign MVP; BBS+/zk follow-up |
| §19 (NFT wrapper rules) | — | Not implemented; credentials are not minted as NFTs |
| §20 (survivability) | PR 12 | Bundle export + offline verifier |
| §21–§22 (interfaces + pseudocode) | PR 4–11 | Implemented |
| §23 (security requirements) | PR 4–11 | Canonicalization, replay resistance, audit logging |
| §24 (minimal implementation profile) | PR 12 | Complete |

---

## 14. Standards Packages and Learning Records

SCORM 1.2, SCORM 2004 and cmi5 packages, xAPI learning records and sending them. Spec: [`learning-standards-spec.md`](learning-standards-spec.md); claims and evidence: [`learning-standards-conformance.md`](learning-standards-conformance.md).

- **Parsing in the shared crate.** Import, extraction limits, attempt rules and the xAPI statement builder are in `alexandria_studio::package` and `alexandria_studio::xapi`, free of Tauri ([ADR 0004](adr/0004-tauri-free-runtime-crate-boundary.md)). The app adds storage, serving and commands.
- **Storage.** A package element's content hash is the archive's BLAKE3 hash. A draft's archive is a file in the profile's `packages/` directory, never in the served store; publishing moves it into the content store with a pin eviction never removes. A learner's device fetches a published archive by hash and pins it evictably. Extracted files live in the profile's `packagecache/`, one directory per hash, dropped on completion or after 14 days without a launch and rebuilt from the archive. The package cache survives a lock; the video cache does not.
- **Serving.** Content is served under the `package` scheme (`package://localhost/<prefix>/<path>`, or `http://package.localhost/…` on Windows and Android) only under an open launch's unguessable prefix. A reserved segment under every prefix (`_alexandria/`) answers from files built into the app: the bootstrap, the storage-clearing page and the run-time library.
- **Runtime.** The SCORM run-time API and sequencing engine are `scorm-again`, vendored unmodified in `src-tauri/resources/scorm-again/`; its README holds the update rule (fixes as listed patch files, never edits in place; run the desktop UI suite). A wrapper page holds the API objects and coalesces commits.
- **Attempts.** Package attempts are device-local; only element progress syncs. An author's preview holds its state in memory and writes nothing. A package result never reaches grading: database triggers refuse it.
- **cmi5.** Each cmi5 session gets an HTTP listener on `127.0.0.1`, alive only while the session is open and admitted only in that launch's content policy.
- **Learning records.** Records are stored as events naming the learner by DID and built into statements for whoever reads them. The account home page that names the identifier scheme is a fixed `urn:uuid` constant in the shared crate (`ACCOUNT_HOME_PAGE`), so identifiers depend on no web domain.
- **Sending.** `record_sending/` holds recipients, scopes, a per-recipient outbox (batched, oldest first, retried with backoff, refusals kept visible) and the learner's access log. Record destinations are sent to by a background job; record shares go to the hosted service through the same outbox with another transport.
