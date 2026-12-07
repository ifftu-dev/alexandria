# 01 Course-scoped staff grants and review permissions

Triage: done
Type: task
Repos: alexandria
Part of: alexandria/docs/instructor-submissions-and-review-spec.md
Blocked by: none

Spec sections: *Solution* (First implementation milestone), *Implementation Decisions* (Protect private work on public and private courses alike; Separate marking from release), stories 20, 26, 27, 28, 29.

## What to build

A course author can grant and revoke course-scoped staff authority (`Owner`, `Co-instructor`, `Teaching assistant`, plus optional per-course `delegate_release` permission for a named TA), and every submission/review operation enforces that authority.

- Define an owner-signed, rising-version `CourseStaffList` format and verification/authorization rules in `crates/alexandria-verify` (`Owner`, `Co-instructor`, `TeachingAssistant` roles, optional `can_release_grades` delegation on a TA entry, and strict Ed25519 signature verification against the course owner's DID).
- Persist course staff lists and active grants in SQLite with a new migration, allowing the author to appoint, update (including toggling grade-release delegation), and remove staff on a course via Tauri commands.
- Enforce course-scoped authorization on all staff operations (listing course queues, reading learner evidence, claiming attempts, returning revisions/escalating, and releasing grades) so unrelated learners and another course's staff are always denied, even on public courses.
- Support solo-author fallback: a course with no TAs routes unclaimed work to the course owner automatically, and removing a TA returns their open claims to the owner's queue while preserving handoff history.
- Provide a grant re-check helper used whenever a queued offline staff decision arrives, rejecting decisions from a removed TA or an un-delegated release attempt.

## Acceptance criteria

- [x] `alexandria-verify` verifies valid owner-signed `CourseStaffList` documents, rejects tampered signatures, stale versions, or non-owner signers, and evaluates role permissions (`can_review`, `can_manage_staff`, `can_release_grades`).
- [x] Course author can appoint a TA, delegate grade-release authority to a named TA, and remove the TA; removing a TA denies subsequent evidence reads and review decisions immediately.
- [x] An unrelated learner and staff from another course cannot list queue items, read evidence, claim attempts, or post decisions on a public or private course.
- [x] Solo authors have full review and release authority without creating a staff list, and removing a TA hands open reviews back to the author with history intact.
- [x] `cargo fmt --check`, `cargo clippy -- -D warnings`, targeted Rust tests (including `alexandria-verify`), and `vue-tsc -b --noEmit` / `npm run check:tauri-commands` pass.

## Verification

2026-12-06 — Owner-signed staff lists, release delegation, removal, cross-course denials and reassignment passed the verifier, course staff, command and private-delivery tests. The three-profile walkthrough also exercised appointment, claim and author release.
