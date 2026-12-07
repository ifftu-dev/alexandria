# Per-person microphone and speaking state

Triage: done
Type: task
Repos: alexandria
Part of: docs/interviews-visual-pass-spec.md
Blocked by: docs/interviews-visual-pass/02-call-shell-interviewer-and-panel.md

Spec: Implementation Decisions → Call shell (per-person audio state, stage); Further Notes (build order step 7); Testing Decisions → Desktop UI suite, Vitest.

## What to build

- Each device announces its own microphone state (on or muted) and its speaking activity over the call's existing encrypted room channel, at a bounded rate, kept apart from chat, captions and the interview signal feed. An announcement updates only the record of the node that sent it.
- The peer record gains the two fields: `TutoringPeer` in `src/types/index.ts` and its Rust mirror change together (`snake_case` in both). A peer that has not announced has neither field set.
- The participant tile draws the muted badge only for a person whose device says muted, and no badge before a device has announced. A ring from the design tokens marks the current speaker.
- On a phone with three or more people, the stage's large tile follows the current speaker (the stage layout choice from ticket 02 takes the speaking state as input).
- Touch only the tile, the stage's speaker choice, the peer record and the room channel; the panel host and control bar belong to tickets 03 and 04.

## Acceptance criteria

- [x] Rust tests (in the style of the existing room channel and signal feed tests): an announcement round-trips; one node's announcement never changes another node's record; a malformed or oversized announcement is dropped; a peer that never announced reports no state.
- [x] Vitest: the stage layout choice picks the speaking participant as the large tile on a phone and falls back to the first remote participant when nobody is speaking or nothing has been announced.
- [x] Desktop UI (call fixture, extended with per-participant microphone and speaking state), light and dark, at 390×844 and 1440×900: the muted badge appears only on fake participants marked muted and on none that have not announced; the speaking participant carries the ring; on a phone with four participants the speaking one is the large tile.
- [x] `cargo fmt --check`, `cargo clippy -- -D warnings`, the tutoring manager tests, `cargo check` for iOS with `--features tutoring-video-ios`, `vue-tsc -b --noEmit`, `npm test` and `npm run test:desktop-ui` pass.

## Notes

- 2026-12-05 — `e7675b39` adds room-scoped, signed audio announcements for tutoring and interview calls. Each device samples its existing microphone meter at most four times a second and sends changes plus a heartbeat every two seconds. A receiver updates only a known peer with the signing node ID. After six seconds without a newer announcement, the peer's microphone and speaking state return to unknown.
- The tile uses the existing translated microphone-off label and the success colour for the speaker ring. On phones the speaking tile grows in place, including when the speaker is on this device. In silence the first remote tile becomes large again.
- The stage-choice Vitest cases failed before the speaker choice was implemented. The initial Chromium fixture also failed to find the muted participant's badge. Media and participants were simulated throughout.
- 2026-12-06 — `87d50ca9` moves applying an announcement into `apply_audio_announcement` and tests it at that seam: only the signer's record changes, the other peer stays unknown, an older or replayed announcement, an unknown signer, another room's frame, an oversized frame and a bare prefix change nothing. The test failed to compile before the function existed.
- `ecb79995` gives the candidate and tutoring calls (moved onto the shared stage by ticket 04) the same badge, ring and speaker choice. The new browser case failed on the unwired page, then passed in Chromium and WebKit, light and dark, at 390 and 1440 for both seats.
- Merges of the integration tip: `c198ceba`, `7d1b6c9e` (conflicts in the call fixture and the broadcast setup resolved to keep both sides).
- Checks on toolchain 1.91.0: `cargo fmt --check`; `cargo clippy -p alexandria-node --all-targets --features personhood-lab,dev-seeding -- -D warnings` (without `tutoring-video-static`, which local ffmpeg 9.1 cannot build); `cargo test -p alexandria-node --lib tutoring::` (42 passed); `cargo check -p alexandria-node --target aarch64-apple-ios --features tutoring-video-ios`; `vue-tsc -b --noEmit`; `npm test` (1254 passed); `npm run test:desktop-ui` (1160 passed, 4 skipped by existing browser conditions); command guard, i18n parity and no-raw-text; `scripts/check-docs.sh`.
