# Per-person microphone and speaking state

Triage: ready-for-agent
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

- [ ] Rust tests (in the style of the existing room channel and signal feed tests): an announcement round-trips; one node's announcement never changes another node's record; a malformed or oversized announcement is dropped; a peer that never announced reports no state.
- [ ] Vitest: the stage layout choice picks the speaking participant as the large tile on a phone and falls back to the first remote participant when nobody is speaking or nothing has been announced.
- [ ] Desktop UI (call fixture, extended with per-participant microphone and speaking state), light and dark, at 390×844 and 1440×900: the muted badge appears only on fake participants marked muted and on none that have not announced; the speaking participant carries the ring; on a phone with four participants the speaking one is the large tile.
- [ ] `cargo fmt --check`, `cargo clippy -- -D warnings`, the tutoring manager tests, `cargo check` for iOS with `--features tutoring-video-ios`, `vue-tsc -b --noEmit`, `npm test` and `npm run test:desktop-ui` pass.
