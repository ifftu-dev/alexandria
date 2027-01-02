# App Settings

Status: implemented
Updated: 2027-01-01

Every user-controlled preference Alexandria has — theme, sidebar
collapsed, keyboard shortcuts, sentinel toggles, video defaults,
storage quota, window geometry — lives in one place: the per-profile
`app_settings` table. The store has two scopes:

- **`sync`** — replicated to the user's other **explicitly paired**
  devices. Pairing is a one-time exchange of a pairing code that
  carries a 32-byte shared key; sync payloads are then AES-256-GCM
  sealed over the `{protocol_namespace}/sync/1.0` request-response protocol and
  merged last-write-wins on `updated_at`. Default for new keys.
- **`device`** — stays on this device only. Use sparingly: storage
  quota, window geometry, per-device API key overrides.

## Navigation on phones

Below 768px, Settings opens a searchable list of sections. Tap a section to
open it, then use **Settings** in its header to return to the list. Section
URLs and browser back navigation still work. Wider screens retain the sidebar.
Forms use touch-sized controls and readable input text; advanced setting
controls stack below their descriptions on phones.

In development builds, **Developer → Test data** provides search, a category
selector, and individual resource checkboxes. Selections persist across filters;
**Clear** removes the selection. Seed/reset review actions stay visible below
the scrolling content, above the app's bottom navigation. Results are expandable,
and resetting still requires reviewing affected data and checking confirmation.

## Search history

Under **Security & Privacy → Privacy**, **Remember recent searches** is on by
default for each profile on this device. Switching it off asks for confirmation
if the profile has saved history. Confirming erases the saved searches and opened
items. Turning it on again starts with an empty history.

During an assessment or interview check, Alexandria hides saved history and
pauses recording. Wait until the check ends to clear history or turn remembering
off. The saved entries and your preference are preserved during the check.

To empty the history and keep remembering future searches, choose **Clear search
history** and confirm. This is permanent. For individual removal or a six-second
Undo after clearing both groups, use the [search palette](user-guide.md#search-history).

## Recovery phrase backup

`security.recovery_phrase_backed_up` (device scope) records that this
profile's recovery phrase was confirmed at onboarding, used to restore the
profile, or shown under **Security & Privacy**. Applying to an opening needs
it. The apply sheet sends a learner without it to
`/settings/security?backup=1`, which opens the recovery phrase export at once
and then drops `backup` from the address.

## How it works

```
┌──────────────────────────────────────────────────────────────┐
│  Frontend                                                    │
│  ┌────────────────┐  ┌────────────────┐                      │
│  │ useSettings()  │  │ useSetting<T>()│                      │
│  │  - entries[]   │  │  - reactive    │                      │
│  │  - setSetting  │  │    Ref<T>      │                      │
│  └───────┬────────┘  └───────┬────────┘                      │
│          │ IPC               │                               │
│          ▼                   ▼                               │
└──────────────────────────────────────────────────────────────┘
┌──────────────────────────────────────────────────────────────┐
│  Rust backend (commands/settings.rs)                         │
│   list_settings | set_setting | reset_setting                │
│          │                                                   │
│          ▼                                                   │
│   settings::SettingsStore (registry-validated R/W)           │
│          │                                                   │
│          ▼                                                   │
│   app_settings(key, value, scope, updated_at)                │
│          │                                                   │
│          │ scope='sync' rows only                            │
│          ▼                                                   │
│   p2p::sync::settings_outbound_snapshot  ───►  Other devices │
│   p2p::sync::settings_apply_inbound      ◄───   (LWW merge)  │
└──────────────────────────────────────────────────────────────┘
```

The typed registry at `src-tauri/src/settings/registry.rs` is the
**single source of truth** for valid keys. The frontend never owns a
list of keys — it mirrors the registry via `list_settings` and
listens for `settings-changed` events so multiple windows + sync
deliveries stay coherent.

## Adding a new setting

Add one line to `keys` in `src-tauri/src/settings/registry.rs`:

```rust
pub const NOTIFICATIONS_SOUND: SettingKey<bool> = SettingKey {
    key: "notifications.sound",
    scope: Scope::Sync,
    category: "Notifications",
    label: "Play sound on notification",
    description: "When enabled, in-app notifications include a soft chime.",
    default: || true,
};
```

Then add it to `all_entries()` and `lookup_meta()` in the same file
(both are exhaustive macros against the keys list — a CI check could
be added, but for now they are reviewed manually).

To limit a string setting to a fixed set of values, declare the allowed
values on its `SettingKey`. Local writes and inbound sync rows with any
other value are then refused. The frontend accessor should still narrow
unknown values to the default, since an older build may have written one.

That's it:

- The setting appears in the "All settings" section of the settings
  page automatically, with the right widget (toggle / textbox /
  number / JSON viewer based on `T::kind()`).
- The backend gains a typed accessor: `SettingsStore::get(conn,
  keys::NOTIFICATIONS_SOUND)`.
- The frontend gains a reactive accessor: `useSetting<boolean>('notifications.sound')`.
- The setting propagates to the user's other devices (if scope is `sync`).

## Local decisions in development builds

Open **Settings → Developer → Use local decisions only** to exercise Alexandria’s
built-in behavior for skill suggestions, search ranking, Studio review and tutor
checks. The switch is off by default. Turning it on takes effect for the active
profile on this device and keeps its saved key and processing preferences.
Turn it off to resume the configured behavior. Chat, tutor replies and Studio
draft generation continue using their selected connections.

Deployments have [separate Cloud and monitoring controls](jev-integration.md#development-override).

## On-device search pack

Open **Settings → System → On-device search pack** to manage the 135.1 MB
download shared by profiles on this device. Choose **Download** to install it.
On a metered connection, choose **Use metered data** to continue or **Cancel**
to wait. If Alexandria cannot determine the network’s data cost, it shows the
size again and waits for you to choose **Download** or **Cancel**. You can also
cancel a download in progress.

If the pack shows **Damaged download** or **Outdated version**, choose
**Download** again to replace it. **Remove** frees its space. Keyword search
works without the pack.

## Skill-graph & learning-target keys

These keys back the skill-graph surfaces and the reputation home surface (see
[`skills-and-reputation.md`](./skills-and-reputation.md) §14):

| Key | Scope | Kind | Use |
|---|---|---|---|
| `ui.skill_graph_view` | sync | string | `simple` (default) or `detailed`: the remembered skill graph view on the skills page. Local writes and inbound sync rows with any other value (including the retired `web`) are refused; the frontend reads it through `useSkillGraphView('page')`, which treats anything unknown as `simple`. |
| `ui.skill_graph_expanded_view` | sync | string | `simple` (default) or `detailed`: the remembered view of the graph expanded from the sidebar. Same validation as `ui.skill_graph_view` (`web` is refused); read through `useSkillGraphView('modal')`, which treats anything unknown as `simple`. |
| `instructor.graph_prefs` | sync | json | `{ skill_id: { public, teaching } }` — per-skill visibility + teaching highlight. Read by `p2p::graph_fetch` when serving the owner's public graph. |
| `learner.targets` | sync | json | `Goal[]` the user is working toward. Each goal carries `kind`, optional `source_key` / `source_url`, `resolution_provenance`, and `taxonomy_version` — resolved from the bundled `goal_templates` (exam/curriculum/job-role) or on-device job-description parsing. |
| `identity.local_did` | device | string | Cached short-form `did:peer:4` of the active profile, written by `get_local_did`. Lets the swarm event loop (no keystore access) answer `graph-fetch` requests for its own owner. Internal — not user-facing. |

## Personalization

**Settings → Personalization** has five tabs:

| Tab | What it holds |
|---|---|
| **Look** | Language, theme, dark style, highlight, text size, density, contrast, transparency and motion |
| **Reading** | How text lessons look, and the study notebook |
| **Home** | Progress bar colour and Home widgets |
| **Navigation** | Where chat opens on a phone, and the menu layout |
| **Shortcuts** | Keyboard and gestures |

### Dark style

Dark mode has a black background. `ui.dark_depth` sets how cards stand out from
it on this device: `pitch` (**Pitch**, the default) gives them a dark grey fill,
and `black` (**Full black**) keeps them black with a thin outline. Light mode
ignores it.

### Highlight

`ui.accent` sets the app highlight and syncs across devices. Indigo is the
default. The other presets are Emerald, Amber, Rose, Sky, Violet, Lime
(`#c0fe04`), Magenta (`#ea027e`), Electric blue (`#3f01fb`), Orange (`#ff5c00`)
and Black (`#000000`). Black uses a near-white highlight in dark mode for
contrast.

## Home and navigation

Open the gear on Home to reorder sections, configure widgets, or change
navigation. With preference sync enabled, paired devices on the same profile
share two independent layouts. Phones use the mobile layout and computers
use the desktop layout. Narrowing a desktop window keeps the desktop layout.

| Desktop key | Mobile key | Default | What changes |
|---|---|---|---|
| `home.section_order_desktop` | `home.section_order_mobile` | `[]` | Drag sections into order. Missing sections follow in their default order. |
| `dashboard.widget_config_desktop` | `dashboard.widget_config_mobile` | `{}` | Widget visibility, order and options. |
| `ui.home_card_layout_desktop` | `ui.home_card_layout_mobile` | `row` | Courses and tutorials scroll horizontally (`row`) or stack vertically (`stacked`) on narrow screens. Wide windows use a grid. |
| `nav.start_pages_desktop` | `nav.start_pages_mobile` | `{}` | Page each workspace opens on. A workspace without one uses its built-in start page. |
| `nav.desktop_layout` | `nav.mobile_tabs` | `{}` | Sidebar order, hidden items and sections on desktop, or bottom tabs on mobile, saved by workspace. |
| `nav.topbar_pinned` | — | `{}` | Desktop shortcuts pinned by workspace. |

Until a layout has its own saved value, it uses the existing
`dashboard.widget_config` and `ui.home_card_layout` preferences, where
available. Saving a value for one layout leaves the other layout unchanged.
Incoming changes and resets apply without restarting the app.

### Workspaces

**Settings → Workspaces** adds and removes workspaces and opens each one's
highlight, menu, tabs and start page. The built-in workspaces and their
defaults are in `src/workspaces/registry.ts`.

| Key | Scope | Default | Use |
|---|---|---|---|
| `workspace.added` | device | `[]` | Workspaces added besides Learn, in the order they were added. Ids this build does not know are kept and skipped. |
| `workspace.current` | device | `learn` | Workspace this device was last in. |
| `workspace.offers_declined` | device | `[]` | Workspaces this device no longer offers to add. |
| `workspace.accents` | sync | `{}` | Highlight by workspace. Learn uses `ui.accent`. |

These keys decide what is on screen. No command reads them, and a Rust test
keeps it that way ([ADR 0011](adr/0011-workspaces-are-views.md)).

### Shared display choices

| Key | Scope | Kind | Default | Use |
|---|---|---|---|---|
| `ui.cover_progress_color` | sync | string | `gold` | `gold` or `accent`: the progress bar along a course or tutorial cover. **Personalization → Home**. |
| `ui.chat_entry` | sync | string | `tab` | Where chat opens on a phone: `tab` (an Ask button set apart at the end of the learner tab bar; instructors and parents get the floating button instead), `search`, `floating` or `hidden`. `hidden` also removes the chat button on desktop but keeps the lesson player's own chat button. **Personalization → Navigation**. |

The display choices and card layouts accept only the listed values.

## Guardian notebook settings

| Key | Scope | Kind | Default | Use |
|---|---|---|---|---|
| `guardian.start_screen` | sync | string | `notebooks` | Opens the guardian home at `notebooks` or `planner`. Changing tabs leaves this preference intact. |
| `guardian.high_contrast` | device | boolean | `false` | Strengthens notebook card text and outlines the covers and chart patterns on this device. |

## Where settings used to live

Before this work, preferences were scattered:

| Old home | Keys | Problems |
|---|---|---|
| `localStorage` | theme, sidebar collapsed, sidebar sections, keyboard shortcuts, omni recents, sentinel AI / paste toggles | Per-device only, lost on profile switch, never synced |
| `app_settings` table (ad hoc) | `storage_quota_bytes` | One-off SQL, no schema |
| Module-level refs | video volume / mute | Lost on remount |
| Env vars | `ALEXANDRIA_CHAIN_ENDPOINT`, `ALEXANDRIA_CHAIN_API_KEY`, `ALEXANDRIA_COMPLETION_POLICY_ID`, `ALEXANDRIA_DEVICE_LABEL` | Process-wide fallback. `ALEXANDRIA_CHAIN_ENDPOINT` and the optional `ALEXANDRIA_CHAIN_API_KEY` are overridden by the per-device `cardano.chain_endpoint` and `cardano.chain_api_key` settings (resolved via `cardano::chain_http::resolve_endpoints`, falling back to the network profile's `chain_providers`); the env vars stay as a CI / dev-script convenience. |

All of these now live in one table, with one API, with sync.

## What does **not** belong here

- **Per-session ephemera**: open dropdown flags, the active settings
  section (now a route param — `/settings/:section?`), page filter chips
  (`courses-kind-filter`, `opinions-field-filter`). Keep these in
  component-local refs, the route, or `sessionStorage`.
- **Per-element drafts**: e.g. `essay_draft_${elementId}`. These are
  content-scoped, not user-preference, and may eventually move into a
  dedicated `drafts` table.
- **Secrets**: vault passwords, mnemonics, API tokens that the user
  could not safely share with another device. `cardano.chain_api_key`
  (and `cardano.chain_endpoint`) are declared as `Scope::Device` so they do
  *not* sync.

## Sync semantics

- Only rows with `scope='sync'` are eligible for replication.
- Conflict resolution: last-write-wins on `updated_at` (the column is
  populated server-side via `datetime('now')` so clocks are local;
  callers do not control timestamps).
- The receiver refuses inbound rows for unknown keys (forward-compat:
  a peer running a newer build can include settings we don't know
  about, and we ignore them).
- The receiver refuses inbound rows for keys whose registered scope
  is `Device`. A peer cannot smuggle device-scoped settings.
- The receiver refuses inbound rows whose value has the wrong type or
  falls outside a key's declared allowed values; the local value stands.
  Local writes and inbound sync share one validator.

## Code references

- Migration `048_app_settings_scope` — `src-tauri/src/db/schema.rs`
- Registry — `src-tauri/src/settings/registry.rs`
- Store — `src-tauri/src/settings/store.rs`
- IPC commands — `src-tauri/src/commands/settings.rs`
- Sync helpers — `src-tauri/src/p2p/sync.rs` (`settings_outbound_snapshot`,
  `settings_apply_inbound`, `SettingsSyncRow`)
- Frontend composable — `src/composables/useSettings.ts`
- Frontend hydration hooks (called after profile unlock) —
  `useTheme.initThemeFromSettings`, `useKeyboardShortcuts.initShortcutsFromSettings`,
  `useSentinel.initSentinelFlagsFromSettings`
- "All settings" panel — `src/components/settings/AdvancedSettingsPanel.vue`
