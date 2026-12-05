# One lobby for the interviewer, the panel seat and the candidate

Triage: done
Type: task
Repos: alexandria
Part of: docs/interviews-visual-pass-spec.md
Blocked by: docs/interviews-visual-pass/02-call-shell-interviewer-and-panel.md

Spec: Implementation Decisions → Lobby; Lists and the candidate's Interviews page (loading and not-found on the session page); Further Notes (build order step 3, lobby half); Testing Decisions → Desktop UI suite, Vitest.

## What to build

One **lobby** replaces the interviewer's and panel seat's preparation screen (`pages/interviews/Session.vue` before the call) and the candidate's waiting room (`pages/interviews/CandidateRoom.vue`). Who answers the consent choices does not change here; that is ticket 07.

- **Layout.** Desktop: two columns up to 1200 pixels: preview, microphone and camera toggles and device selects on one side; who, when, how long, status, choices and the primary button on the other. Phone: preview first, then heading, status and choices, with the primary button pinned above the bottom inset.
- **Preview and meter.** The camera preview and a live microphone meter start only after the person acts on the lobby, never on page load. Microphone and camera can be switched on or off on the preview, and the chosen devices and on/off state pass into the call.
- **Devices on every platform.** Desktop: Camera, Microphone and Speaker selects and "Test sound". Phone: a Devices row opening a sheet with the same choices, using the existing device picker's lists (phones get a device list too).
- **Permission states.** Refused (an explanation naming the setting, "Open settings", "Join with audio only"), no device found, device busy.
- **Interviewer and panel seat.** The heading says who, when and how long. Start says why it is waiting. A "Prepare" section under the lobby holds the criteria and follow-up editor, the candidate's shared skills and the integrity note; a panel seat also shows the organisation's brief. Consent becomes one row per participant with status chips.
- **Candidate.** One status line ("Waiting for the panel", "The panel is ready for you"). The integrity-check choice is a compact card where "Don't run it" is as easy as "Run it". **Auto-join**: a per-interview switch, off by default; when on, the lobby joins as soon as the panel opens the room, with the preview's current state, and only once the candidate's choices are answered.
- **States.** The session page gets a loading skeleton and a not-found state with a way back; a panel seat's back returns to the previous page.
- If the preview or meter needs new Tauri commands, register them and keep `npm run check:tauri-commands` green. New strings into the English catalogs; targets 44 pixels.
- Propose matching edits to interview-assistant.md (user flow, routes) and wait for the owner's go-ahead.

## Acceptance criteria

- [x] Desktop UI (call fixture, with a fake preview and meter), interviewer and candidate, light and dark, at 390×844, 360×800 and 1440×900: the primary button's box lies inside the viewport on a phone without scrolling; on desktop the two columns sit side by side.
- [x] Desktop UI: the refused, no-device and busy states each render their own message, and the refused state offers "Open settings" and "Join with audio only".
- [x] Desktop UI: loading the lobby starts no preview until the person acts (the fixture records no preview request on load).
- [x] Desktop UI: the session page's not-found state shows a way back.
- [x] Vitest, `CandidateRoom.test.ts`: auto-join is off by default; with it on, the lobby joins when the room opens, using the toggles' current state; it does not join while the choices are unanswered. Existing cases stay green.
- [x] Vitest, `Session.test.ts`: Start shows its waiting reason, and the Prepare section sits after the primary button; existing cases stay green.
- [x] `vue-tsc -b --noEmit`, `npm test`, `npm run test:desktop-ui` and, if commands changed, `npm run check:tauri-commands`, `cargo fmt --check`, `cargo clippy -- -D warnings` and the iOS `cargo check` with `--features tutoring-video-ios` pass.

## Notes

- 2026-12-05 — `d92afb9d` shares the lobby across the interviewer, panel seat and candidate routes. The room command applies the selected camera, microphone and speaker and the two on/off choices before publishing. A muted join opens playback only. Preview tracks are released on Join, navigation and late permission grants. Auto-join applies to the current lobby visit and rechecks the room before joining.
- `7646a4ad` defers device enumeration on phones until the person opens Devices or requests a preview. `5f963f3c` registers the new keys. All eight target locales have the new strings. Candidate invitations supply the role, organisation and chosen slot when saved locally. The invitation has no duration field. Local interviews without a slot show that no time is scheduled.
- The candidate auto-join and session Start tests failed before implementation. On the integrated code, all 23 candidate, session and scorecard cases passed. The baseline live-session fixture returned an undefined device list and emitted a Vue prop warning. The fixture now supplies the native command's list shape and the focused run with console interception disabled emitted no device warning.
- All 32 lobby Playwright cases passed across Chromium and WebKit, including both roles, both themes, all three ticket viewports, a generated preview and meter, three permission outcomes and the missing-seat Back action. The fixture used canvas frames and an oscillator, and intercepted native calls.
- 2026-12-06 — Resumed and verified. With the integration branch's `CandidateRoom.vue` and `Session.vue` restored, all seven new or updated candidate and session cases failed; with the lobby they pass. `b9c08199` merges the phone call shell (ticket 03): phones use its full-screen task rule, the call fixture accepts `lobby=1` and `lobby=true`, and the phone exit check reads the candidate lobby's wait from its status line. `666aea4f` merges the decline ticket.
- Checks on `666aea4f` or its tree: `vue-tsc -b --noEmit`, `npm test` (1245 passed), `npm run test:desktop-ui` (1078 passed), `check:tauri-commands`, `i18n:parity`, `i18n:no-raw-text`, `check-docs.sh`, `cargo fmt --check`, clippy with `-D warnings`, the tutoring and media-permission Rust tests (38 passed) and `cargo check -p alexandria-node --target aarch64-apple-ios --features tutoring-video-ios,dev-seeding` all pass. Homebrew ffmpeg 9.1 cannot build `moq-media` with video locally, so clippy ran on the workspace without `moq-media` and `live`, and on those two without default features.
