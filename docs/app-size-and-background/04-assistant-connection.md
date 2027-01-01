# 04 The assistant connection opens on first grant

Triage: ready-for-human
Type: task
Repos: alexandria
Part of: alexandria/docs/app-size-and-background-spec.md
Blocked by: none

Spec: Solution, second point.

## What to build

- Start the listener when the person first grants an assistant access. Grants live in memory only, so a fresh start never has one.
- `broker_available` drives the "available" line in the screen. Make it mean "this platform supports it", so the screen does not read as broken before the first grant. A failed bind is reported on the grant.
- Close it and remove its connection files when the last grant is revoked or the profile locks.

## Acceptance criteria

- [x] Test: a fresh profile has no socket file and no listener.
- [x] Test: granting access opens it without a restart; revoking the last grant closes it.
- [ ] Connecting a real assistant still works on macOS and Linux.

## Pointers

`src-tauri/src/commands/studio_mcp.rs` (`start`), `src-tauri/src/lib.rs`.
