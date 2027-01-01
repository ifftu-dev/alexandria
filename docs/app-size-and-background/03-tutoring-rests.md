# 03 Tutoring presence rests when unused

Triage: done
Type: task
Repos: alexandria
Part of: alexandria/docs/app-size-and-background-spec.md
Blocked by: none

Spec: Decision 5.

## What to build

- While the profile has no active session with a ticket, the presence job waits for a wake-up and runs no timer and no query.
- Creating, joining or restoring a session wakes it, as does opening a profile that already has one.
- When the last session ends, it withdraws its presence as today and goes back to waiting.

## Acceptance criteria

- [x] Test with paused time: a profile with no session runs no `tutoring.presence-rooms` job in ten minutes.
- [x] Test: a session created after the job went idle is announced within one heartbeat.
- [x] Existing presence and expiry tests pass unchanged.
- [x] Locking the profile stops the job in either state.

## Pointers

`src-tauri/src/tutoring/presence.rs` (`start`, `register`).
