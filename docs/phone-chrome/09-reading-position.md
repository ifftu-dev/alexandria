# Reading position on this device

Triage: ready-for-agent
Type: task
Repos: alexandria
Part of: docs/phone-chrome-spec.md
Blocked by: docs/phone-chrome/07-reading-mode.md, docs/phone-chrome/08-resume-last-lesson.md

Spec: Resume (stage 2): reading position; Testing Decisions → Rust command tests, Desktop UI suite.

## What to build

- A device-only, per-profile store of how far down a text lesson the learner has read, keyed by course and lesson, outside `SYNCABLE_TABLES` and the guardian snapshot. Commands to save, read and clear it.
- The player saves the position from reading mode's scroll listener (throttled), restores it once the lesson's content has laid out, and clears it when the lesson is completed. Text lessons only.

## Acceptance criteria

- [ ] Rust command tests (in-memory database plus migrations): save, read and clear; the position appears in nothing sync sends, including the settings snapshot and the guardian snapshot (prior art: the sync allow-list test).
- [ ] Desktop UI: scroll halfway through a text lesson, leave, reopen it, and the scroller returns to the same offset after layout; after completing the lesson it reopens at the top.
- [ ] `cargo fmt --check`, `cargo clippy -- -D warnings`, `npm run check:tauri-commands`, `vue-tsc` and the desktop UI suite pass.
