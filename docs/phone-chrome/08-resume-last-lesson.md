# Resume at the last lesson, on every device

Triage: ready-for-agent
Type: task
Repos: alexandria
Part of: docs/phone-chrome-spec.md
Blocked by: docs/phone-chrome/04-lesson-url-and-system-back.md

Spec: Resume (stage 2): last lesson and the resume order; Testing Decisions → Rust command tests, Desktop UI suite.

## What to build

- `enrollments` gains a nullable last-lesson column through a schema migration, with no data migration for old rows. `Enrollment` in `domain/enrollment.rs` and its interface in `src/types/index.ts` change together.
- A command records the last lesson opened and bumps `updated_at`, so enrolment sync carries it and the newer write wins. No new synced table.
- The resume order lives in one place on the Rust side: the lesson named in the URL, the last lesson opened, the first incomplete lesson, the first lesson. A last lesson no longer in the course falls through to the next rule.
- `Player.vue` records the lesson on every change and opens the lesson the resume order picks. Home's continue action and its resume hero open the same lesson.

## Acceptance criteria

- [ ] Rust command tests (in-memory database plus migrations): the resume order, one case per rule, including a last lesson that is no longer in the course.
- [ ] Rust: the last lesson is in the enrolment rows sync sends and is applied on merge; the newer `updated_at` wins in both directions (prior art: the sync tests in `p2p/sync.rs`). The guardian mirror tests still pass.
- [ ] Desktop UI: open lesson 3, leave, reopen the course with no lesson in the URL, and lesson 3 opens; Home's continue action opens lesson 3.
- [ ] `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo check` for iOS with `--features tutoring-video-ios`, `npm run check:tauri-commands`, `vue-tsc` and the desktop UI suite pass.
