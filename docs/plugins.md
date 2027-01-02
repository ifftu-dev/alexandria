# Community Plugin System

Status: live
Updated: 2027-01-01

Phase 1–2 implemented (iframe-sandboxed interactive plugins,
WASM graders, capability consent, management UI). Built-in plugin screens
download when a course needs them and leave when nothing uses them. Phase-3 P2P catalog
discovery is partial. The earlier Plugin DAO attestation authority is retired;
its gossip topic remains reserved compatibility traffic only.

## Overview

A plugin is a content-addressed bundle — a signed `manifest.json` plus a
`ui/` directory rendered inside a sandboxed iframe, optionally with a
deterministic `grader.wasm` for credential-bearing assessments. Plugins
provide new **learning element types**: an element with
`element_type = 'plugin'` and a non-null `plugin_id` dispatches to the
plugin host instead of a built-in renderer. A standards package
(`element_type = 'package'`, SCORM or cmi5) is not a plugin: it dispatches to
`PackagePlayer`, and a package element can carry no plugin or plugin
configuration (database triggers refuse it). See
[learning-standards-spec.md](learning-standards-spec.md).

First-party element types (MCQ, etc.) are themselves plugins — the host's
own UI flows through the same contract, which keeps it production-grade.

### Identity & addressing

- A plugin's name is its manifest `id`, `did:peer:4zQm…#<slug>`; the
  manifest is signed by the author's `#key-ed25519` key (verified against their
  hash-verified `did:peer:4` document). Built-ins skip
  signature verification — the host binary is their trust root.
- Lessons, assessment items, grants, saved state and signed course documents
  name a plugin by `id` plus a minimum `version` (semantic). The newest
  installed version compatible with it under semver caret rules plays it:
  the same major from 1.0, the same minor for 0.y, only that release for
  0.0.z (`plugins::identity`, `registry::resolve`). A manifest edit no
  longer orphans a lesson.
- `plugin_cid` = BLAKE3 of the canonical `manifest.json` bytes. It names one
  installed version (its directory and `plugin://` origin) and is the
  integrity check; credentials record it (`plugin_manifest:<cid>`).
- The manifest shape is frozen at `api_version = "1"`. New fields are
  additive and optional so a 2026 manifest still parses in 2046.
- A community plugin must list all five platforms (macOS, Windows, Linux,
  iOS, Android) in its manifest. Installing one that leaves any out is
  refused, and the message names what is missing
  (`manifest::require_every_platform`). An optional `test_record` field
  points store review at the tests behind the claim. Built-ins list all
  five; the [platform test record](#platform-test-record) shows which
  claims a test backs.

### Dependencies

A manifest may declare other plugins it requires via an optional
`dependencies` array of plugin **ids** (`did:peer:4zQm…#<slug>`):

```json
"dependencies": [
  "did:peer:4zQm…#editor-javascript",
  "did:peer:4zQm…#editor-typescript"
]
```

When a plugin is installed the host resolves each dependency to an
already-installed bundle (a built-in, or one installed earlier / by the
user) and records the edge in `plugin_dependencies`. A
dependency that can't be resolved fails the install and rolls it back —
Phase 1 has no on-demand bundle fetch, so a community plugin's dependencies
must already be present. A built-in's dependencies install from the binary
first. Resolution is by id, not CID, so it
survives a dependency being reinstalled at a new version.

Two guarantees follow:

- **Auto-install** — installing a plugin pulls its dependencies in first.
  For built-ins this just means registering a plugin *after* the plugins
  it depends on in `builtins::BUILTIN_PLUGINS` (the umbrella
  `editors` is registered last, after its language plugins).
- **Uninstall guard** — `plugin_uninstall` refuses to remove a plugin that
  other installed plugins still depend on ("still required by …"); the
  dependents must be removed first.

The Settings → Plugins UI shows both directions on each card (*Requires* /
*Required by*) via `plugin_list_dependencies` + the manifest. Edges cascade
away automatically when either endpoint is uninstalled.

### Scope and install on use

A manifest's `scope` says when a plugin is stored on the device:

- `global` installs at startup for everyone. Only MCQ is global.
- `course` installs on use. Every other built-in is course-scoped.

A course-scoped plugin installs, with its dependencies, when:

- a learner enrols in a course that uses it (`install_course_plugins`;
  a network course's signed document names every plugin lesson's plugin);
- an author saves a lesson with it (picking it in the editor's dropdown only
  shows the download size);
- its activity opens, for example in the player, a preview or instructor
  review (`plugin_ensure_installed`, called by `PluginHost`);
- a hosted assessment attempt needs it.

Profile setup and the example courses install no plugins. Graders are
compiled off the database lock during install. Installing again reuses the
profile's compiled grader when it passes the checks grading applies, and
otherwise compiles and replaces it. At startup every built-in is
announced to the catalog.

Built-in graders run from the bytes embedded in the binary; only the
compiled `.cwasm` cache is written to disk. Community plugins grade from the
`grader.wasm` in their directory. The design and its decisions are in
[plugin-downloads-spec.md](plugin-downloads-spec.md).

### Downloads

The binary holds MCQ whole and, for every other built-in, only its manifest
and grader. Its screen (the files under `ui/`, plus `icon.svg`, `README.md`
and `screenshots/`) downloads when the plugin installs. The binary embeds
the BLAKE3 hash and size of every screen file of the release
(`plugins::screen_index`), and each file is fetched by hash from, in order:

1. `plugins/builtin/` on disk (debug builds only);
2. this profile's content store, then peers;
3. each `release_file_origins` entry of the [network profile](network-profiles.md),
   as `{origin}/{release tag}/{BLAKE3}` (the release job uploads the files
   there).

A copy whose hash or size does not match is refused and the next source is
tried. Files are stored once per device under `<app data>/plugin-files/`,
read-only, and hard-linked into each profile that uses them
(`plugins::files`). A download that stops resumes file by file.

What the learner sees:

- **Enrolling** shows each activity's download size and the total. A plugin
  already installed reads "On this device", one that only needs setting up "No
  download needed", and one this version of the app cannot run "Not available in
  this version", with the choice to enrol anyway. When nothing downloads and
  every plugin is available there is no dialog: the Enroll button sets the
  plugins up, and the dialog opens only if that fails. Enrolment never waits on
  a download: offline or short of space, each activity says so instead.
- **On mobile data** a download over 20 MB waits for Wi-Fi, at enrolment
  for the whole course and in an activity for that activity's own size. The
  learner can choose **Download now**; otherwise it starts by itself once the
  connection is unmetered. Under 20 MB downloads at once. Desktops are always
  unmetered.
- **In the activity** the frame shows the download's progress, waiting for
  Wi-Fi, **Connect to the internet** (retries once online), or **Not enough
  space** with the exact extra bytes and **Try again**. Nothing is deleted to
  make room. Any other failure shows its error with **Retry**.

`plugin_download_state` tells an activity what it would download;
`plugin_ensure_installed` emits `plugin-download-progress` and marks a
failure as `plugin-download:need-space:<bytes>` or
`plugin-download:unavailable:`.

Connection cost comes from `net::is_metered`: Android asks
`ConnectivityManager.isActiveNetworkMetered()`, iOS watches `NWPathMonitor`
(an expensive or constrained path is metered), and an unknown answer counts
as metered. The UI reads it through `network_is_metered`.

### Keeping and removing

A built-in course plugin stays on the device while any of these uses it
(`plugins::lifecycle`):

- an enrolment that has not been left;
- a course this profile authored (untouched example courses excepted);
- an assessment attempt that has not ended, or a hosted attempt;
- a pending instructor review.

Dependencies of a kept plugin are kept. Every other course built-in loses
its screen from the profile; its row, settings, consent and compiled grader
stay, and its next use downloads the screen again. The device store then
deletes files no profile links any more. Release runs at startup and after
leaving or deleting a course, editing a lesson, posting a review and closing
a hosted attempt.

When a learner completes a course that uses plugins, the app offers to
**Leave course** and remove them. Leaving keeps credentials and progress
history. A completed or left course can be **Restarted**: it re-enrols from
the start and downloads its plugins again. Earlier passing submissions keep
counting toward the course's completion claim.

### Sharing with peers

A device announces the plugin files it stores and serves them to peers the
way it serves course content (`plugins::sharing`), so a classroom can fill
from one download. Phones serve plugin files only when the connection is
not metered; desktops always serve. Every fetched copy is still checked
against the embedded hash.

### Updates

When a new app version ships a new screen for an installed plugin, the
earlier screen keeps working while the new files download. Once every file
has verified, the new screen replaces it in one step
(`registry::apply_screen_update`). While an update downloads the activity
shows a quiet banner. A graded activity on the earlier screen runs as
practice: it is graded and stored, issues no credential, and says so
up front. Updates never wait for Wi-Fi.

## Architecture

### Backend (Rust, `src-tauri/src/plugins/`)

| Module | Responsibility |
|--------|----------------|
| `manifest` | Parse + semantically validate `manifest.json` |
| `verifier` | Ed25519 signature verify; compute the BLAKE3 `plugin_cid` |
| `registry` | On-disk bundle store + SQLite install/list/uninstall, capability grant/revoke, enable/disable, README read, in-bundle asset read |
| `asset_protocol` | `plugin://<cid>/` URI handler; builds every plugin response and its content policy |
| `builtins` | First-party bundles: MCQ embedded whole, every other built-in only its manifest and grader. Startup installs only MCQ (the one `global` built-in) and announces every built-in to the catalog; the others install on use (see [Scope and install on use](#scope-and-install-on-use)). Prunes stale builtin rows when a builtin's manifest/CID changes |
| `screen_index` | The release's built-in screen files by BLAKE3 hash and size, generated by `build.rs` |
| `files` | The per-device plugin file store and the fetcher (sources, hash checks, free space) |
| `lifecycle` | Which built-in screens a profile keeps; releases the rest |
| `sharing` | Announces stored plugin files to peers and decides whether to serve them |
| `identity` / `publisher` | Name + minimum version resolution; first-party publishers from the network profile |
| `catalog` | Discovery cache for the `/alexandria/plugins/1.0` gossip topic. Startup deletes built-in rows for CIDs the binary no longer ships |
| `wasm_runtime` | Wasmtime grader sandbox (every platform — see the `grader` cfg in `build.rs`) |
| `irl_review` | Local instructor-review inbox (see below) |

Plugin frames also depend on these modules in `src-tauri/src/`:

| Module | Responsibility |
|--------|----------------|
| `untrusted_page` | What plugin and package pages share: the bootstrap's place, the markup rules, the Trusted Types policy |
| `webkit_network/` | WebKit's own request rules on macOS, iOS and Linux |
| `media_grants` | Which plugin the user has granted the camera or microphone |
| `media_delegate` | Answers WebKit's capture requests on macOS and iOS from those grants |

IPC commands live in `src-tauri/src/commands/plugins.rs`: install /
uninstall / list / get-manifest, capability grant/revoke/list,
`plugin_set_enabled`, `plugin_get_docs`, `plugin_read_asset_data_url`
(icons + README images as `data:` URLs), `plugin_submit_and_grade`
(runs the real wasmtime grader on every platform; a `GraderUnavailable:`
marker exists only as a dormant fallback for a hypothetical target that
cannot run Pulley, and is compiled on none of the shipping ones), the
`irl_*` inbox commands, and the Phase-3 catalog commands. The former
attestation ingest/status commands are removed and guarded by the retired-command
denylist.
DID→username resolution is `resolve_display_names` in
`commands/identity.rs`.

### Grader platform support

The grader is compiled in on every platform. `build.rs` emits the `grader`
cfg unconditionally, and every gate in `plugins/` keys off it rather than
`desktop`.

The one per-target difference lives inside `grader_config()`: iOS forbids
making compiled output executable (W^X), so instead of native codegen it
targets `pulley64`, Wasmtime's portable bytecode interpreter, and reserves
only as much linear memory as a grader is allowed to use — the default
4GiB reservation is refused by iOS and fails instantiation. Everywhere else
uses the Cranelift JIT. Wasmtime 36 supports `aarch64-linux-android`
directly, so Android needs no special handling.

Both backends produce identical results: the
`pulley_matches_native_fuel_and_score` test runs the real JavaScript grader
through the shipped iOS config and the native one and asserts the score,
the per-case details, and the fuel consumed all match. Fuel is metered per
wasm instruction, so equal fuel means both executed the same instruction
sequence — which is what lets a credential earned on a phone mean the same
thing as one earned on a laptop.

Interpretation is roughly 10-20x slower than the JIT. All four editor
graders run on iOS; the heavier ones (TypeScript, C/C++) simply take longer
there. The C/C++ grader used to re-parse its interpreter for every test
case and now loads it once per submission, which cut its fuel use by about
half.

### Credential eligibility

Executing a grader and authorizing its result to issue a credential are separate
decisions. The current temporary trust root is the application bundle: issuance
requires the exact canonical manifest bytes, plugin CID, grader CID, and grader
bytes embedded for a bundled plugin. Every credential a plugin grade issues,
from a lesson or an assessment bank, records the manifest hash
(`plugin_manifest:<cid>`) and the grader hash (`grade:<grader>:<content>:<submission>`).
CID strings copied onto different bytes,
modified manifests, unknown plugins, and rows in the legacy
`plugin_attestations` table are rejected. General policy-approved community
graders are deferred to remediation package G06.

### Frontend (Vue)

- **`components/plugin/PluginHost.vue`** — loads manifest + grants, mounts
  the iframe, drives the permission prompt, proxies plugin events, routes
  `submit`/`irl_refresh` to the right IPC. Refuses to mount a disabled
  plugin; passes `content_inline` + theme tokens through.
- **`components/plugin/PluginIframe.vue`** — the sandbox + host↔plugin
  postMessage bridge (protocol v1). Snapshots host theme tokens; supports
  deferred host responses (`resolveSubmit` / `resolveEvent`).
- **`components/plugin/PermissionPrompt.vue`** — capability consent dialog
  (shows the author as a username via `useDisplayNames`).
- **`components/settings/PluginsPanel.vue`** — the management UI (grid of
  cards + search + IRL tabs), embedded in the Settings page.
- **`pages/PluginDocs.vue`** — full-page README viewer.
- **`utils/markdown.ts`** — sanitized Markdown renderer for README docs.
- **`components/course/elementRegistry.ts`** — maps `element_type` →
  renderer; `'plugin'` → `PluginHost`, `'package'` → `PackagePlayer`.

### Sandbox & security

- `sandbox="allow-scripts allow-same-origin"`. Each plugin loads from its
  own `plugin://<cid>/` origin, so the browser's same-origin policy gives
  cross-plugin isolation. `allow-same-origin` is required for
  `getUserMedia` to work under the iframe's Permissions Policy.
- On Android and Windows plugins share one origin, and the content policy
  confines each to its own directory.
- A plugin page loads only its own files. It has no network, frames no
  documents, and runs no inline script or `eval` of its own. The app's
  bootstrap runs first, and one Trusted Types policy reads all markup.
- Files other than pages and scripts are inert and sandboxed. Script files are
  never framed, and service workers are refused.
- On macOS, iOS and Linux, WebKit also refuses requests to other hosts. Nothing
  is served until it does; on Linux, if the filter fails or takes too long,
  that is logged and content is served.
- Plugins cannot use peer connections, `WebTransport`, `BroadcastChannel`,
  `SharedWorker`, `XSLTProcessor`, resource hints or declarative shadow roots.
- The host builds the iframe's `allow` attribute from **granted** capabilities
  and reloads the frame when that attribute changes. On macOS and iOS it also
  records the camera and microphone grant for the media delegate. A grant must
  name an installed version of the plugin, and revoking the capability ends it.
- Standards package content is never served under `plugin://`. It has its own
  `package` scheme with a looser script policy (inline script and evaluation,
  which legacy authoring tools emit), confined by a launch-scoped path prefix
  and the isolation rules in
  [learning-standards-spec.md](learning-standards-spec.md#serving-and-isolation).

## The `window.alex` API (protocol v1)

Injected by `bootstrap.js`. The only surface a plugin needs:

| Method | Purpose |
|--------|---------|
| `ready(declaredCaps)` | Handshake. Host replies with an `init` message (content, state, granted caps, locale, theme) |
| `requestCapability(name, reason)` | Prompt for consent → `{ granted }` |
| `complete(progressFraction, score?)` | Mark the element complete |
| `submit(submission, metadata)` | Credential / review submission |
| `persistState(blob)` | Opaque per-element state |
| `emitEvent(type, payload)` | Telemetry / host-mediated events |
| `pickFiles(options)` | Open the host's file picker; resolves with the chosen files' names, sizes and bytes (empty if cancelled). Choosing is the consent, so no capability is needed |
| `progress(info)` | Show the host's progress card over the activity while the plugin sets up, such as loading a model or starting a runtime. `info` is `{ title, detail?, fraction? }` (0–1) or `{ title, detail?, step, steps }` (0-based step); `null` hides it. The card does not block the activity, so the plugin's own Stop or Cancel stays usable. Downloads of a plugin's files show the same card |
| `onHost(handler)` | Receive `init`, `capability_granted/revoked`, `theme_changed` |

### Authoring lesson content

An interactive plugin can set `"authoring": true` in its manifest to open its
own editor in the course composer. This requires the `interactive` kind; a
graded plugin may also carry one (Chart Maker does). Read `init.payload.mode`
to choose the author or learner view.
Both receive the lesson configuration in `init.payload.content`.

In author mode, send the complete public lesson configuration as a JSON
object. For example, Workout Assist can stage its built-in arm raise with
`await window.alex.emitEvent('author_config', { preset: 'arm-raise' })`.
The host accepts up to 2,000,000 UTF-8 bytes of serialized JSON. The event
stages the change in the composer. **Save** writes it to the draft, and
publishing the course makes the configuration available to learners by hash.
Because the published configuration is public, the host refuses an
`author_config` with a top-level `grader_private` block.

### Capabilities

Declarable in v1: `microphone`, `camera`, `midi`, `fullscreen`,
`clipboard`, `storage`, `ml_inference`, `instructor_review`. Consent is per-plugin with scope
`once` / `session` / `always`; `always` persists in `plugin_permissions`,
keyed by manifest id and capability, so it carries to newer versions. The
host applies only grants the mounted version declares: a version that adds a
capability is asked for it, and an undeclared request is refused unprompted.

A plugin is first-party when its author DID is in the network profile's
`first_party_plugin_publishers` (`plugins::publisher::is_first_party`); the
built-ins' publisher is listed there.

### Theming

At init the host sends a `theme` map of `--app-*` and `--theme-*` CSS
tokens (background, foreground, border, accent, success, warning, error…);
`bootstrap.js` applies them to the plugin's `documentElement`. Plugins
should style with `var(--theme-*)`. Values can arrive in any CSS colour
syntax (WKWebView sends hex), so a plugin that inspects a token, for
example to pick a light or dark editor theme, should resolve it with a
canvas or a styled element rather than parse `rgb()`. A future
`theme_changed` message hot-swaps tokens for the planned custom-accent
picker.

## Management UI — Settings → Plugins

Settings is a full page (`src/pages/Settings.vue`, route `/settings/:section?`);
the Plugins section renders `PluginsPanel.vue` at `/settings/plugins`. Three
tabs:

- **Installed** — a responsive grid of plugin cards (auto-fills columns by
  width) with a search box (matches name / description / capability / tag).
  Each card shows a thumbnail (manifest `icon_path` inlined as a `data:`
  URL, or a deterministic gradient + monogram fallback), badges, the
  source/status metadata and clickable capability chips (click → revoke).
  Card actions: enable/disable toggle, donate (manifest `donate_url`),
  uninstall (built-ins protected). Clicking the card body opens the
  full-page docs viewer at `/settings/plugins/:cid/docs`
  (`pages/PluginDocs.vue`) — rendered README Markdown with screenshots
  inlined from the bundle.
- **Instructor Inbox** lists the activity and submission time for pending work
  in courses the profile owns or staffs. Opening an unassigned review claims it.
  A teaching assistant can inspect the learner’s identity, files and skill tags
  after claiming the review.
- **My Submissions** — the learner's own IRL Review submissions with their
  returned scores/feedback.

### README docs + screenshots

The docs viewer renders the plugin's bundled `README.md` as sanitized
Markdown (`utils/markdown.ts` + DOMPurify). Relative image references
(e.g. `![](screenshots/x.svg)`) are resolved to `data:` URLs via
`plugin_read_asset_data_url` — the main window's CSP forbids the
`plugin://` scheme for `<img>`, so icons and screenshots are inlined.

### Usernames, not DIDs

DIDs are opaque, so author / learner / reviewer identities render as
usernames via the `useDisplayNames` composable (backed by
`resolve_display_names`): the active profile's own DID → its display name,
first-party publishers → "Alexandria", everything else → a short-DID fallback.
See [`settings.md`](settings.md) — usernames are mandatory for every
profile.

## Auto-advance

The player suppresses auto-advance for `element_type = 'plugin'` — plugins
are interactive (replay, retry, review results), so the learner clicks
**Next** themselves. Package elements (`element_type = 'package'`) never
auto-advance either. See `shouldAutoAdvance` in `Player.vue`.

## Built-in plugins

Every built-in except `mcq` is course-scoped and installs on use.

| Slug | Kind | Notes |
|------|------|-------|
| `mcq` | graded | Multiple-choice, deterministic WASM grader. The only global built-in |
| `music-trainer` | interactive | Capability-prompt demo (mic + amplitude meter); colours follow the app theme |
| `music-reviews` | interactive | Scrolling-timeline pitch trainer; see its `README.md`. Pitch detection unit-tested via `ui/pitch.test.js` |
| `workout-assist` | interactive | Records a coach's demonstration and compares the learner's visible joint angles with the recorded poses. Only the learner's camera is mirrored; the coach clip plays as recorded and is compared as a mirror image |
| `model-explorer` | interactive | 3D Model Explorer: turn, take apart and rebuild a model, then answer tap, name, order and reassemble challenges. Has an author-mode editor |
| `language-lab` | graded, interactive | Dictation, reading, writing, sentence building and read-aloud practice with an on-device pronunciation check; see its `README.md`. Its settings appear once it is installed |
| `chart-maker` | graded, interactive | Type a function and see its graph in a Normal or Scientific calculator, or find the function that draws a target graph; see its `README.md`. Has an author-mode editor |
| `irl-review` | interactive | Upload work for human instructor review |
| `editor-javascript` | graded | Write and run JavaScript with live evaluation; runs locally in a sandboxed Boa engine (pure-Rust JS → WebAssembly) against test cases; graded submissions are re-run by the host's deterministic grader |
| `editor-typescript` | graded | Same, TypeScript — types are stripped in-engine (sucrase) then run on Boa |
| `editor-python` | graded | Same, Python on the RustPython engine (compiled to sandboxed WebAssembly); teaching subset (builtins only) |
| `editor-cpp` | graded | Write and run C/C++, interpreted locally by the bundled JSCPP engine inside the Boa WebAssembly runtime; intro subset (no STL/templates) |
| `editors` | umbrella | Umbrella that `depends on` the editor language plugins; installing it auto-installs them |

The editor plugins' in-browser runtimes (the Boa pure-Rust JS engine
compiled to wasm for JS/TS, RustPython for Python, JSCPP interpreted inside
Boa for C/C++) and CodeMirror live in each bundle's `ui/vendor/` and
**are committed**, so the app and CI build with no extra step. Regenerate
them with `plugins/builtin/editor-shared/build.sh` only after bumping a
runtime version; they are embedded via `include_bytes!`.

Workout Assist bundles Google's **MoveNet SinglePose Thunder v4** graph
and weights with TensorFlow.js under Apache 2.0. After the camera and
`ml_inference` grants, pose estimation runs on the device. The coach's take
includes timed poses and, when available, a silent video. Learner camera
frames stay on the learner's device. [Model download](https://www.kaggle.com/models/google/movenet/tfJs/singlepose-thunder/4) · [Recording and practice walkthrough](../demo-world/content/README.md#workout-assist)

### Platform test record

Every manifest lists all five platforms; this table shows which claims a
recorded test backs. A cell gives the date and kind of the latest test, or
"not tested". Browser-engine runs load the plugin page outside the app on a
macOS host. "Grader only" means the grader ran but the plugin screen did not.

| Plugin | macOS | Windows | Linux | iOS | Android |
|---|---|---|---|---|---|
| `mcq` | not tested | not tested | not tested | not tested | not tested |
| `music-trainer` | 2026-12-03 WebKit (Playwright) | not tested | not tested | 2026-12-03 simulator | not tested |
| `music-reviews` | not tested | not tested | not tested | 2026-12-03 simulator | not tested |
| `workout-assist` | not tested | not tested | not tested | not tested | not tested |
| `model-explorer` | not tested | not tested | not tested | not tested | not tested |
| `language-lab` | not tested | not tested | not tested | not tested | not tested |
| `chart-maker` | not tested | not tested | not tested | not tested | not tested |
| `irl-review` | not tested | not tested | not tested | not tested | not tested |
| `editor-javascript` | not tested | not tested | not tested | not tested | 2026-12-02 emulator, grader only (CI) |
| `editor-typescript` | not tested | not tested | not tested | not tested | not tested |
| `editor-python` | not tested | not tested | not tested | not tested | not tested |
| `editor-cpp` | not tested | not tested | not tested | not tested | not tested |
| `editors` | not tested | not tested | not tested | not tested | not tested |

Add a row's cell only after the test has run, in the same change.

## App Review notes

For Apple's review of the iOS app (guidelines 2.5.2 and 4.7):

- **Downloaded code runs only in WebKit.** A plugin screen is HTML,
  JavaScript, WebAssembly and media shown in the app's WebKit view, in a
  sandboxed iframe on its own `plugin://` origin with `connect-src 'none'`.
  Graders, the only code that runs outside WebKit (wasmtime), are embedded in
  the binary and never downloaded.
- **The editors' interpreters run inside WebKit.** JavaScript and
  TypeScript run on the Boa engine compiled to WebAssembly (TypeScript types
  are stripped by sucrase first), Python on RustPython compiled to
  WebAssembly, and C/C++ on JSCPP inside Boa. They are part of each editor's
  screen and need `'wasm-unsafe-eval'`, nothing more.
- **The bridge is small.** `window.alex` (protocol v1, above) is the only
  surface a plugin page has: `ready`, `requestCapability`, `complete`,
  `submit`, `persistState`, `emitEvent`, `pickFiles`, `progress` and `onHost`. The
  capabilities it can ask for are `microphone`, `camera`, `midi`,
  `fullscreen`, `clipboard`, `storage`, `ml_inference` and
  `instructor_review`, each behind a consent prompt. There is no network
  capability.
- **Built-ins are first-party.** The website lists every plugin, generated
  from the manifests at each release (4.7.4): the release job attaches
  `plugin-index.json` (`alexandria-plugin-screens stage … --release <tag>`),
  and each listing links to `/plugins/browse?plugin=<manifest id>`, which
  brings that plugin into view. Guideline 4.7.2 is raised with Apple only if
  review asks.

## IRL Review flow

Local, no-network instructor review:

1. **Learner submits** — the plugin base64-encodes files client-side and
   calls `alex.submit(submission, { type: 'irl_review', skills })`.
   `PluginHost` routes this to `irl_submit_for_review`, queuing a `pending`
   row in `plugin_irl_submissions`.
2. **Staff review and release** — Settings → Plugins → Instructor Inbox opens
   course-scoped work. With no teaching assistants, unclaimed reviews go to
   the owner. Removing a staff member returns their pending claims to the owner.
   The owner, a co-instructor, or the assigned TA with explicit release authority
   can post the score, feedback and per-skill ratings through `irl_post_review`.
   The submission then has status `reviewed`.
3. **Learner sees the result** — the plugin polls `irl_list_my_submissions`
   (via an `irl_refresh` event) and renders the reply.

Cross-device / federated review routing is a later phase.

## Phases

- **Phase 1** — interactive plugins, iframe sandbox, capability consent,
  local-file install.
- **Phase 2** — deterministic WASM graders, submit-and-grade, the
  `element_submissions` reproducibility bundle.
- **Phase 3** — P2P discovery (`/alexandria/plugins/1.0`) is partial.
  `/alexandria/plugin-attestations/1.0` remains subscribed and scored only for
  compatibility; there is no inbound storage or credential authority path.
- **Future G06** — authorize community graders through an explicit subject/DAO
  policy and reviewable bytes-to-identity binding.

## Related

- Schema: [`database-schema.md`](database-schema.md) — `plugin_*` tables.
- Gossip topics + identity binding: [`architecture.md`](architecture.md).
