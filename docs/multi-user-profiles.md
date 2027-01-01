# Multi-User Profiles

Status: implemented
Updated: 2026-12-31

## Motivation

Alexandria's mission is universal access to education, including for learners in regions where one phone or one laptop is shared by a household, a classroom, or an internet café. The current single-vault architecture forces each device to belong to one identity: switching learners would require wiping the vault and starting over, destroying enrollments, credentials, and reputation.

Multi-user accounts let one device host several learners, each with their own credentials, progress, and reputation — fully isolated cryptographically, fully isolated at rest, and switchable without loss.

## Goals

- One device, many learners — no practical cap.
- A profile picker that is the first thing the user sees once any profile exists.
- Full isolation of identity, vault, database, content cache, and peer ID per profile.
- Switching learners locks the current profile. Each learner opens their tile with its own unlock credential.
- Detect the pre-profile single-vault layout, refuse it with an explicit report, and leave it untouched.
- Beautiful and clean UI — avatar tiles, large hit targets, friendly enough for a child.

## Non-Goals (this RFC)

- Remote push notifications (planned, using Firebase Cloud Messaging).
- Deep linking (see [deeplink/README.md](deeplink/README.md); deep links queue until a profile is unlocked).
- Cross-profile content deduplication. Each profile keeps its own iroh blob cache for now; a shared read-only blob pool can come later.
- Per-profile content filtering. Account roles live in `local_identity.account_roles`.
  Guardian activation gates remote AI and guardian sharing for minors. A child
  with a locally created notebook can start an offline activity before pairing.
  See [roles and guardianship](architecture.md#roles-modes--guardianship) and
  the [guardian link protocol](protocol-specification.md#guardian-link-protocol).

## Architecture

### Per-profile data layout

```
<app_data>/
  profiles/
    <profile-uuid-1>/
      vault/           # Stronghold (desktop) or AES-GCM portable vault (mobile)
      alexandria.db    # SQLCipher, profile-specific key
      iroh/            # iroh blob store, per-profile peer id
      plugins/         # installed plugin bundles
      videocache/      # materialized video files for asset:// protocol; wiped on lock
      packages/        # draft standards package archives, never served
      packagecache/    # extracted package files, rebuilt from the archive; kept across locks
    <profile-uuid-2>/
      ...
  profiles_index.json  # PUBLIC sidecar; rendered without unlocking anything
```

### `profiles_index.json` (public metadata)

```json
{
  "version": 2,
  "profiles": [
    {
      "id": "0f5a…",
      "network_id": "<network ID from the embedded profile>",
      "management_mode": "self_managed",
      "unlock_mode": "password",
      "local_child": false,
      "display_name": "Ada",
      "avatar": { "kind": "emoji", "value": "🦊" },
      "color": "#7c3aed",
      "created_at": "2026-05-18T09:21:00Z",
      "last_unlocked_at": "2026-05-18T14:02:14Z"
    }
  ]
}
```

- **Public** because the picker must render before any vault is unlocked.
- Holds the immutable network ID plus what's needed for the tile: display name, avatar (emoji or local image hash), accent color, timestamps.
- `management_mode` is `self_managed` or `adult_managed`. `unlock_mode` is
  `password`, `age_appropriate_pin`, or `adult_assisted`. `local_child` marks
  a locally created child notebook and stays true after handover. For older
  version-2 entries, missing fields default to `self_managed`, `password`,
  and `false`, respectively.
- Never contains stake addresses, DIDs, keys, or anything cryptographically linked to the user's chain identity. Treat it as user-public listing data.
- The loader checks the index version before reading profile rows and rejects
  profiles for a different network before activation. When it opens a local
  child vault’s index entry, it reads the unlock mode from the vault’s credential
  envelope so the picker reflects the credential that opens the notebook.

### Usernames are mandatory

Every profile must have a non-empty `display_name`. This is enforced at
both layers:

- **Backend** (`commands/profile.rs`, `commands/identity.rs`):
  `create_profile`, `restore_profile_with_mnemonic`, `rename_profile`, and
  `update_profile` trim and reject an empty name.
- **Frontend**: onboarding blocks advancing without a username (no silent
  "My Profile" default), and Settings → Account refuses to save a blank
  name.

The username is the primary human label for an identity everywhere in the
app. DIDs (`did:peer:4zQm…`) are never shown as the primary identifier — the
`resolve_display_names` IPC + `useDisplayNames` composable map a DID to a
username (own DID → your display name; first-party plugin publishers →
"Alexandria"; unknown DIDs → a short-DID fallback). Used across plugins,
credentials, IRL Review, and other DID-bearing surfaces.

### `ActiveProfile` (in `AppState`)

```rust
pub struct ActiveProfile {
    pub id:           ProfileId,
    pub root:         PathBuf,        // profiles/<id>/
    pub vault_dir:    PathBuf,        // root/vault
    pub db_path:      PathBuf,        // root/alexandria.db
    pub plugins_dir:  PathBuf,        // root/plugins
    pub video_cache:  PathBuf,        // root/videocache
    pub packages_dir: PathBuf,        // root/packages
    pub package_cache: PathBuf,       // root/packagecache
    pub iroh_dir:     PathBuf,        // root/iroh
    pub keystore:     Keystore,
    pub db:           Database,
    pub content_node: Arc<ContentNode>,
    pub p2p_node:     Arc<Mutex<Option<P2pNode>>>,
}

pub struct AppState {
    pub profile_manager: Arc<ProfileManager>,           // always available
    pub active: Arc<RwLock<Option<ActiveProfile>>>,     // None until unlock
    pub last_activity: Arc<Mutex<Instant>>,
    pub ipc_limiter:   Arc<Mutex<IpcRateLimiter>>,
    #[cfg(desktop)]
    pub grader_runtime: Arc<plugins::wasm_runtime::GraderRuntime>,
}
```

Existing accessors like `state.vault_dir` become `state.active().vault_dir`. A helper `state.active_or_locked()` returns `Result<RwLockReadGuard<ActiveProfile>, String>` so command handlers stay terse.

### `WHERE id = 1` stays untouched

Every `local_identity` query that today reads `WHERE id = 1` keeps working unchanged: each profile has its own SQLCipher database, so row 1 of that database **is** the active profile's identity. We do not multiplex identities inside one DB — that would be brittle and require touching 23 queries. Isolation at the DB-file level is simpler and stronger.

### Peer ID per profile

Each profile gets its own libp2p peer ID and iroh node ID, derived from that profile's keypair. Switching profiles tears down the active swarm and starts a new one. Two profiles on the same device are network-indistinguishable from two devices on the same LAN; nothing in the protocol layer leaks the shared host.

The iroh blob store is a per-device singleton (`AppState::content_node: Arc<ContentNode>`) but is repointed at the active profile's blob directory on every unlock via `ContentNode::set_data_dir`. Lock (`stop_active_profile`) calls both `Router::shutdown` AND `Store::shutdown` — the latter is required so the iroh-blobs Actor exits its private tokio runtime and releases the redb `blobs.db` file lock. Without `Store::shutdown`, a follow-up `FsStore::load` on the same path within the same process hangs indefinitely (observed early on; fixed via the iroh-blobs 0.103 public `Store::shutdown` API — no fork needed).

The cost: in-flight tutoring sessions are terminated on switch. We surface a confirmation dialog when active sessions exist.

### SQLCipher key per profile

The keystore derives a distinct SQLCipher key from each profile’s vault master
key. A locally created child notebook has a random internal vault password.
Its unlock credential protects that password in an encrypted envelope.

## Pre-profile layout

The pre-profile single-vault layout is **not** migrated. Before `AppState` is
constructed, startup checks `<app_data>` for `alexandria.db`, `stronghold/` or
`vault/`; when they are present it logs and records an explicit unsupported-data
report naming each entry, leaves every file where it is, and continues into
onboarding for a fresh profile. Nothing is moved, converted or deleted, so the
data remains available to copy out by hand.

## Frontend flow

```
┌─────────────────┐
│ App.vue init    │
│ list_profiles() │
└────────┬────────┘
         │
   ┌─────┴─────┐
   │ count?    │
   └─────┬─────┘
         │
   ┌─────┴───────────────────────────┐
   │                                 │
 == 0                              >= 1
   │                                 │
   ▼                                 ▼
/onboarding                       /profiles  (Profile Picker)
   │                                 │
   └─────────────┐         ┌─────────┴─────────┐
                 │         │                   │
                 ▼         ▼                   ▼
              (create)  Unlock(id)         Add user
                 │         │                   │
                 └────┬────┘                   ▼
                      ▼                    /onboarding
                  /home                  (creates new profile)
```

### `useProfiles` composable (replaces `useAuth` internals)

```ts
const profiles = ref<ProfileSummary[]>([])
const activeProfileId = ref<string | null>(null)

async function listProfiles(): Promise<void>
async function createProfile(username: string, displayName: string, password: string, avatar?: Avatar, account?: AccountOptions): Promise<CreateProfileResponse>
async function unlockProfile(id: string, password: string): Promise<void>
async function lockProfile(): Promise<void>                  // returns to /profiles
async function switchProfile(id: string): Promise<void>      // lock + redirect picker preselects id
async function deleteProfile(id: string, password: string): Promise<void>
async function renameProfile(id: string, name: string): Promise<void>
async function setAvatar(id: string, avatar: Avatar): Promise<void>
```

The backend checks the network ID supplied during creation and mnemonic
restore against the embedded network profile.

`useAuth` is kept as a thin compatibility shim — it delegates to `useProfiles` and exposes the same `isAuthenticated`/`displayName`/`stakeAddress` reactive properties that 10 components already consume. No mass rewrite.

### Local child notebooks and handover

An active adult profile with the parent role can create a child notebook on the
device. Each creation generates a fresh profile UUID, wallet and DID, even if
the name and birthdate match an existing learner. The adult’s database records
the new local notebook in the family planner. Guardian pairing requires a
separate invitation and acceptance. Before activation, the child can open the
offline sorting activity. Remote AI and guardian sharing require activation.

The new notebook is `adult_managed` with an `adult_assisted` password. Anyone
who knows that password can open it on the device. The guardian dashboard
stays in the adult’s profile. To enter the child’s notebook, open the picker,
which locks the active profile, select the child’s tile and enter its credential.

In the unlocked notebook, handover uses the current assessment audience to
practise identifying recipients, keeping a drawing private and pausing a link.
The learner can read the prompts, tap answers or listen when a local voice is
available in their language. For each non-revoked adult link, they can keep its
current state or pause an active link. Completion verifies the assisted password and replaces
it with a different learner-chosen password or a PIN of 6 to 12 digits. It
rewraps the same internal vault password, preserving the wallet mnemonic and
the database, node and content keys. The notebook becomes `self_managed` and
locks. The learner reopens it at the picker with their new credential. The old
assisted password no longer opens it, and handover preserves activation state.

### Picker UI

The picker shows each profile’s avatar, display name and last-active time,
alongside an **Add user** tile. Selecting a tile opens its unlock form. A PIN
notebook requests numeric input. Back or Escape returns to the profile list.

### Header switch

`AppTopBar.vue` gets an avatar pill on the right showing the active profile. Click opens a menu:
- `<profile name>` (current, dimmed)
- **Switch user** — locks current, routes to `/profiles`
- **Lock** — locks current, routes to `/profiles`
- **Settings** — navigates to the full-page settings (`/settings`)

Keyboard shortcut: `Cmd/Ctrl + Shift + U` invokes Switch user from anywhere.

## Privacy & security

- **At rest.** Each profile has a separate encrypted vault and SQLCipher database.
  The sidecar exposes picker metadata, including local child status, management
  mode and unlock mode. On Unix desktops only the owning account can read the
  app data folder.
- **Phone backups:** the app data folder is left out of iCloud, Google and
  computer backups of a phone, and out of device transfers. A profile moves to
  a new phone through its recovery phrase and device sync.
- **In memory:** only the active profile's keystore and database connection are held. Lock zeroes them.
- **Auto-lock:** existing inactivity timeout applies, scoped to the active profile.
- **Peer ID rotation:** distinct profiles cannot be linked through libp2p observation. Two profiles on one device look like two separate devices to the network.
- **Biometrics.** The picker offers biometric unlock only on a supported device
  with one profile, when that profile has an enrolled credential and
  `local_child` is false. With multiple profiles, each tile requires its own
  password or PIN. A locally created child notebook always requires its
  current credential, including after handover.
- **Delete profile:** wipes the profile's directory and removes its index entry. Best-effort overwrite (not cryptographic erasure — the user already has password protection).

## File-surface impact

From the investigation pass:

- `src-tauri/src/lib.rs` — `AppState` refactor + setup() reorganisation.
- `src-tauri/src/profile/` — new module (manager, index, migration).
- `src-tauri/src/commands/identity.rs` — `unlock_vault`/`generate_wallet`/`restore_wallet`/`lock_vault` become `unlock_profile`/`create_profile`/`restore_profile`/`lock_profile`; legacy names kept as `#[deprecated]` shims for one release.
- `src-tauri/src/commands/profile.rs` — new IPC surface (`list_profiles`, `delete_profile`, `rename_profile`, `set_profile_avatar`, `get_active_profile_id`).
- `src-tauri/src/content_store/node.rs` — `ContentNode::new` takes per-profile dir; already does.
- `src-tauri/src/p2p/sync.rs:66,823` — unchanged (per-profile DB).
- 23 `WHERE id = 1` queries — **unchanged** (per-profile DB).
- `src/composables/useProfiles.ts` — new.
- `src/composables/useAuth.ts` — refactored to delegate to `useProfiles`; public API preserved.
- `src/pages/ProfileSelect.vue` — new picker.
- `src/components/profile/ProfileTile.vue`, `AddProfileTile.vue` — new.
- `src/router/index.ts` — `/profiles` route, updated guards.
- `src/App.vue` — initial routing decision based on profile count.
- `src/components/layout/AppTopBar.vue` — avatar dropdown.

## Out of scope

- Deep linking (`tauri-plugin-deep-link`); see [deeplink/README.md](deeplink/README.md).
- Push notifications (planned, using Firebase Cloud Messaging).
- Cross-profile content deduplication.

## Test plan

- `cargo test -p alexandria-node profile::` — unit tests for ProfileManager (create, list, delete, rename, atomic dir creation, index round-trip).
- `cargo test -p alexandria-node legacy_layout::` — detection on a tempfile fixture: a legacy install is reported and left untouched, and an established profile install reports nothing.
- `cargo test -p alexandria-node` — full suite (regression).
- `vue-tsc -b --noEmit` — strict-mode type check on the new composable and components.
- Manual UI: onboarding from zero profiles, picker with 1/3/6 profiles, switch with active tutoring session (cancel + confirm dialog), delete profile, rename, change avatar.
