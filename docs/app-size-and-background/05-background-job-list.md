# 05 Approved list of background jobs

Triage: ready-for-agent
Type: task
Repos: alexandria
Part of: alexandria/docs/app-size-and-background-spec.md
Blocked by: alexandria/docs/app-size-and-background/03-tutoring-rests.md

Spec: Solution, third point.

## What to build

- Add a `ProfileJob` enum and make it a required argument of `spawn_job`. Each variant's doc comment says what the job does when its feature is unused.
- Do the same for tasks started at app launch in `lib.rs`.
- Log a job's name when it starts and stops.

## Acceptance criteria

- [ ] A new job without a variant does not compile.
- [ ] Test: opening a fresh profile starts exactly the listed jobs.
- [ ] `src-tauri/src/AGENTS.md` says how to add one.

## Pointers

`src-tauri/src/profile/operations.rs`, callers of `spawn_job`.
