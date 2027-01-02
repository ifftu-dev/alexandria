# Desktop UI validation

Status: live
Updated: 2027-01-01

Desktop changes need both automated regressions and a native package check. The
browser fixture uses production Vue components, onboarding, and theme CSS. It stubs
goal templates, pre-account platform/profile calls, and an empty offline dashboard.
It never opens or changes a real user profile.

## Automated checks

```sh
npm ci
npx playwright install chromium webkit
npm run test:desktop-ui
npm test
npm run build
```

On Linux CI, install browser system dependencies with
`npx playwright install --with-deps chromium webkit`.

The `Desktop UI (Chromium and WebKit)` CI job runs for frontend changes, including
the fixture and Playwright configuration. It retains HTML reports, failure
screenshots, and traces for 14 days. The suite checks:

- Light and dark select contrast even when the OS theme disagrees, using rendered
  background pixels rather than only computed CSS.
- Progress bars using the app's accent color in both browser engines and themes.
- Goal-picker layout in a 420-pixel-wide tiled window.
- Long dialogs in a short window: visible title/actions and scrolling content.
- Initial focus, Tab/Shift+Tab containment, Escape, and focus restoration.
- Nested dialogs retaining the outer scroll lock and handling one Escape at a time.
- Dialogs covering compact navigation and dismissing from the backdrop only.
- Input errors connected to their fields for assistive technology.
- Onboarding keyboard focus on buttons with decorative shadows, plus scrolling
  and navigation through the initial steps in a short window.
- Dashboard hero contrast across its gradient in both themes.
- Home's Add a goal action opening goal selection, with dismissal returning to Goals.
- The course player's chapter sheet: full width on a phone, a centred card at the
  900-pixel minimum Mac window width.
- The skill graph by keyboard alone: the Tab stops to reach it, the search key,
  jumping to a match, and opening a skill from its dot.
- The skill graph under the mouse in both themes: wheel zoom with the page held
  still, double click, the floating inspector, names that never overlap, and no
  zoom or pan buttons. On a phone: tap, background tap, and the inspector sheet.
- The sidebar graph's double click and floating expand control, and a dialog's
  scrim, blur and margin in both themes.
- In both themes, the only desktop drag region spans the full window width and
  is 48 pixels tall. It is transparent on onboarding, profile selection, lock
  and startup screens. On Home and in the full-height lesson player it is the
  top bar. At 420 × 400, Home still has a place to grab clear of the controls.
- Top-bar controls keep their Tab order and pointer targets, including the mode
  switch. The strip adds no Tab stop or accessible name. Theme and account menu
  rows respond to clicks, and those menus opt out of the strip, so the gaps
  between rows are excluded from dragging. Notification and search results
  respond to clicks and lie outside every drag region. The Windows fixture
  checks the bar's CSS drag rule and its buttons' no-drag rule in engines that
  support them. With the search dialog or the shortcuts sheet open, every
  caption region over the bar is no-drag, as is every layer teleported out of
  the app.
- A mouse drag selects individual words in lesson prose and code. A click on
  the search dialog's scrim over the strip dismisses the dialog.
- Standards packages at the player seam: the SCORM 1.2 and 2004 conformance
  matrices, isolation with hostile fixture packages, the course editor's package
  element, the `activity-log` screen and the `cmi5-player` screen (a built-in
  cmi5 package against a fake endpoint).
- Skills & Credentials, wallet onboarding and the profile picker, the guardian
  activation tracker, instructor screens, the guided tour, Home's header and
  pinned sidebar graph, and Discussions with the test councils, at phone 360
  and desktop widths in both themes.
- Copying reports (`copying.spec.ts`): the report form, every stage of a report
  as the person who acts on it, and the course page after a ruling. Every screen
  is checked at phone 360 and desktop 1280 widths in both themes.
- Guardian safety (`guardian-safety.spec.ts`): a child's help requests empty
  and filled, classroom names on the child page, and Safety contacts with and
  without an organisation. Learner names (`learner-names.spec.ts`): plugin and
  IRL reviews, endorsement review and people search show names, not IDs. Both
  at phone 360 and desktop 1280 widths.

### Fixture switches

`?screen=app-layout` opens the app shell on `path`. These query switches swap
in fixture data (the last one applies to other screens):

- `skills=full` or `skills=empty`: a learner with earned and self-reported
  skills, or none, on the real skill pages.
- `instructorScreens`: courses, staff, review queue and people search for the
  instructor screens; use with `workspace=teach`.
- `richAtlas`: a full skill graph with some skills earned, so the sidebar graph
  renders at realistic density.
- `community=filled` or `community=empty`: a Discussions feed, or none. Test
  councils answer with or without it.
- `council=member` (default), `signer`, `author`, `reporter` or `none`: look at
  the test councils as seat 5, as seat 1, as the author of a reported course, as
  the author who reported it, or on a device that has none.
- `reports=1`, with `council=`: adds a copying report in every stage to the test
  councils, at `/community/reports/<id>` (ids in `councilReports.ts`).
- `tour`: run the guided tour; `tourSeen=learner` (a comma list) marks guides
  already seen. `workspace=family` opens the Family workspace, and
  `workspaces=teach,hiring` (a comma list) adds others.
- Shell routes include `/safety/contacts` (the Safety contacts page). In
  specs, `openShell(page, path, { guardian: true })` opens the shell in
  Family, as `instructor: true` does for Teach.
- `?screen=onboarding` or `?screen=profiles` with `peers=N` connects N peers
  for the sky; `existing=many` fills the profile picker.

### Opportunities and applications fixtures

In the shell fixture, `?opportunities=` picks the openings scenario (`filled`,
`empty`, `failed`, `gone`, `offline`; see `opportunitiesBackend.ts`).
`?applications=`, on top of `?opportunities=filled`, picks the applications
scenario (see `applicationsBackend.ts`): `ready`, `backup`, `pending` and
`withdrawn` for applying and withdrawal, and `due`, `overdue`, `feedback`,
`strengths` and `noshow` for a sent application after its interview.
`noshow-pending` and `noshow-recorded` show a no-show report Cloud has not
confirmed yet and one it already had; `feedback-unconfirmed` shows feedback
whose signer this device could not tie to the organisation.
`?organisations=` picks the Organisations scenario (see
`organisationsBackend.ts`): `off` turns organisations off on the device, and
`granted` shows one grant whose organisation has an opening, for the Openings
link in Settings → Organisations.

### Package harness

`tests/desktop-ui/packageHarness.ts` runs the real course player, wrapper and
vendored runtime against a fixture package from disk and a fake host bridge
(`packageBackend.ts`). It cannot run the Rust scheme handler, so it serves the
package origin with `page.route` and mirrors what the handler adds, read from
`handler.rs` so a change there fails here: the content, document and
permissions policies, the bootstrap, open launches only, and range limits.
`openPlayer` takes a `fixture` (a directory under `tests/desktop-ui/` with a
`package/`), or `adl` for a SCORM 2004 test suite package, plus `bootstrap`
(off only for controls), `extraFiles`, `reservedFiles` and `commitIntervalMs`.
In the fixture page, `?screen=package-player&package=<fixture>` or `&adl=<id>`
picks the package.

The SCORM 2004 test suite's data is vendored in
`tests/desktop-ui/scorm2004-conformance/adl/` and replayed by the
`ADL LMS` cases. Cases that do not pass yet are pinned in
`adl-known-failures.json`. After a change, record a run in both engines and
rewrite the file:

```sh
ADL_RECORD=/tmp/adl.jsonl npx playwright test scorm2004-conformance -g "ADL LMS"
node tests/desktop-ui/scorm2004-conformance/known-failures.mjs /tmp/adl.jsonl
```

Chromium and Playwright WebKit are regression coverage, not a substitute for the
installed Windows WebView2 or Linux WebKitGTK package. Native decorations, GPU
drivers, scaling, file dialogs, and packaging must still be checked in the VMs.

## Native checklist

Use an isolated audit data directory and test profile. Do not reset the user's
profile or reuse their unfinished onboarding session. Record the package tag,
commit, OS/architecture, display scale, and evidence with each pass.

- Launch the packaged app and verify a rendered page, not just a live process.
- Confirm Windows/Linux have no Edit / Window / Help menu strip. macOS retains
  its application menu and native editing shortcuts.
- Inspect onboarding, profile selection, navigation, settings, course lists and
  player, empty/error states, search, and dialogs in both themes.
- Resize to a short/tiled window and check scrolling, clipped controls, overflow,
  and navigation access. Check keyboard use and OS display scaling.
- Try new keyboard shortcuts in the packaged app and check for conflicts with
  app-wide shortcuts.
- Verify native window controls, file dialogs, and close/relaunch behavior.

### Packaged window dragging

Packaged runs are pending. For each run, record the package tag, commit, OS and
architecture, display scale, and observed results with supporting evidence under
`Notes` in the native ticket. Open a follow-up ticket for each failure.
[Native drag pass](window-drag-regions/03-native-drag-pass.md)

- On every platform, drag from the strip on onboarding, the profile picker,
  the lock screen and startup. On Home and in the full-height lesson player,
  drag from empty space in the top bar. Verify the window follows the pointer
  on each screen.
- On every platform, attempt a drag from a page heading, a card, a gutter, the
  skill graph, the chat panel edge and a dialog scrim. The window must stay in
  place for each attempt.
- **macOS** — Click a control in an inactive window. The first click should only
  bring the window forward. Check that the traffic lights are clear of the
  bar's contents. Double-click empty space in the strip to zoom, then again to
  restore.
- **Windows** — Right-click empty space in the bar to open the system window
  menu. Drag from the bar to a screen edge to snap, then test double-click to
  maximise from a restored window. Click the mode switch with a mouse and check
  that the mode changes. Where available, move the window from the strip with
  touch or pen and record which input was tested. Open search, a dialog and the
  shortcuts sheet in turn; press, double-click and right-click the scrim, the
  search field and the dialog's close button where they cover the bar. The
  window must not move, maximise or show the system menu, and the dialog must
  respond as it does elsewhere.
- **Linux** — Repeat the move and stationary-window checks in both GNOME and
  KDE, using Wayland where available. In each session, double-click the strip
  to maximise and record the desktop and session type.

## Regressions addressed in October 2026

Linux dark-mode selects could paint a light native background beneath light text.
The app now declares its color scheme and gives single-select controls an explicit
appearance and chevron. Long shared dialogs previously extended beyond short
windows; their body now scrolls while the header and footer remain reachable.
Dialogs also manage focus and nested scroll locks. Compact navigation is below
modal overlays, and clicking the modal backdrop dismisses the dialog.
The shared keyboard-focus style also supplies an outline, so a component's
decorative box shadow cannot hide the focus indicator on onboarding buttons.
Native dark-mode inspection also exposed low-contrast white text on the dashboard
hero's light purple gradient. Its dark-theme background is now darker, and its
eyebrow uses the full text color. Native progress elements use the app's theme
colors instead of the OS's green/gray styling.
Desktop theme changes also update native window decorations. Selecting System
restores OS-controlled decorations; mobile and browser previews skip this API.
The AppImage GTK launcher also forced `GTK_THEME=Adwaita:light` (or `:dark`) at
startup, preventing GTK popups from following subsequent app theme changes.
The Linux entry point clears that default AppImage override before GTK or worker
threads start. Explicit exported `APPIMAGE_GTK_THEME` overrides and non-AppImage
installs are preserved. The entry-point tests cover both default variants and
the preservation cases; the normal workspace CI test run includes them.
On Omarchy ARM64, removing the override from an extracted `.8` package made the
native goal popup switch between dark and light without restarting. The rebuilt
AppImage must also pass this check through its normal launcher.
Home's Add a goal action now opens the goal picker on the Goals page instead of
sending the user to Skills & Credentials.
The goal picker's prompt remains in the closed control but is excluded from the
choice list. Windows WebView2 painted that disabled row almost black in its dark
native popup even after native window-theme synchronization; actual goal choices
were legible.

The Windows VM's username-availability failure was traced to unavailable internet
access on its Parallels shared adapter. After switching to the working bridged
Wi-Fi network, the native onboarding screen reported an available test name and
rejected the reserved name `admin`. Unlocking the existing test profile restored
Connected status and published its username to the primary relay registry. Network
mode changes are VM-specific diagnostics, not an application requirement.

Windows startup could fail before rendering because Git converted embedded,
hash-verified resources to CRLF. `.gitattributes` preserves exact resource and
built-in plugin bytes. `scripts/test_resource_checkout.py` exercises a Windows-style
checkout, while `scripts/ci/smoke-windows-startup.ps1` launches the packaged Windows
executable, checks startup diagnostics, requires a window, and rejects a native
menu bar. These checks do not assert that the webview painted successfully.

## Omarchy / Parallels AppImage troubleshooting

Use `uname -m` to select the package: `aarch64` needs ARM64; `x86_64` needs x86_64.
Parallels shared downloads may be under `/mnt/psf/Home/Downloads`, including the
artifact's `linux-arm64` or `linux-x64` subdirectory. Copy the actual downloaded
file to `~/Applications/Alexandria.AppImage`, then make it executable.

On the tested ARM64 Omarchy VM, the AppImage failed with `EGL_BAD_PARAMETER` until
the host Wayland client library was loaded. This local launcher worked:

```sh
#!/bin/sh
export LD_PRELOAD="/usr/lib/libwayland-client.so.0${LD_PRELOAD:+:$LD_PRELOAD}"
exec "$HOME/Applications/Alexandria.AppImage" "$@"
```

This is a workaround for that VM's AppImage/host graphics-library combination,
not a global Linux requirement. Verify the library exists before using it. The
installed launcher can be `~/Applications/Alexandria`; point its desktop entry
there. Software-rendering environment flags alone did not resolve this VM's error.
