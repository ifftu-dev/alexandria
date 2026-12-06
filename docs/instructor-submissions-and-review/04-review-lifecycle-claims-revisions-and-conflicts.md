# 04 Review lifecycle, claims, revisions, release separation, drafts, and conflict preservation

Triage: done
Type: task
Repos: alexandria
Part of: alexandria/docs/instructor-submissions-and-review-spec.md
Blocked by: alexandria/docs/instructor-submissions-and-review/01-course-staff-grants-and-permissions.md, alexandria/docs/instructor-submissions-and-review/03-durable-offline-submission-and-receipts.md

Spec sections: *Solution* (First implementation milestone), *Implementation Decisions* (Protect private work on public and private courses alike; Separate marking from release; Use both clocks; Make authorship and support visible), stories 18, 20, 21, 23, 25, 26, 27, 28, 29, 30.

## What to build

Course staff can manage an authentic course-scoped review workflow from claim through revision and final grade release, with persistent reviewer drafts, private staff notes, timestamp dispute flags, and safe offline conflict resolution.

- Build the course-scoped staff queue and claim workflow: unassigned rows expose only activity, wait time, and review type; claiming an attempt binds the next owner and unlocks the learner's frozen prompt, rubric, plugin version, both timestamps (with staff ability to flag a disputed timestamp), and attachment evidence. Authors can assign, reassign, or take over attempts.
- Implement persistent reviewer drafts stored per `(attempt_id, reviewer_did)`: evidence viewport/position state, active rubric criterion, per-criterion marks, and unsent learner feedback and private staff notes survive navigation, reload, and app restart.
- Separate marking from grade release:
  - A responsible TA can save a private staff note (strictly stripped from all learner-facing responses), escalate to the author with a reason, recommend a rubric decision, or return for revision directly (which grants one additional submission allowance and requires selecting a new due date if the cut-off has passed).
  - Final grade release requires course owner/co-instructor authority or an explicit per-course `can_release_grades` TA grant; releasing records the selected evidence revision, updates learner completion state per the activity's completion rule, and makes the released score and feedback visible to the learner.
- Preserve concurrent offline decisions: when two reviewers submit conflicting decisions against the same attempt revision, freeze both drafts with what each reviewer saw and surface the conflict for the author to resolve without silently overwriting already-delivered learner feedback; re-check staff grants when queued decisions arrive so a removed TA's decision is rejected.

## Acceptance criteria

- [x] Queue listing exposes only activity, wait time, and review type for unclaimed attempts; reading evidence before claim (for a TA) or from another course is rejected.
- [x] Returning for revision grants +1 attempt allowance, requires a new effective deadline when past cut-off, preserves both attempt revisions, and never leaks private staff notes in learner-visible payloads.
- [x] Releasing a final grade succeeds only for owner, co-instructor, or explicitly delegated TA, updates `element_progress` according to the frozen completion rule, and keeps un-released TA recommendations hidden from learners.
- [x] Reviewer drafts (evidence position, selected criterion, rubric marks, unsent text) persist across database reopen/reload; concurrent offline decisions preserve both drafts in a conflict state until the author resolves them; queued decisions from a removed TA are rejected and open reviews return to the author.
- [x] `cargo fmt --check`, `cargo clippy -- -D warnings`, `vue-tsc -b --noEmit`, `npm run check:tauri-commands`, and Rust tests pass.

## Verification

2026-12-06 — The review lifecycle and loopback fault tests passed. They covered claim-only access, draft restoration, revision past cutoff, learner-visible feedback, competing decisions, author resolution and revocation. The three-profile walkthrough verified private staff notes stayed out of learner history.
