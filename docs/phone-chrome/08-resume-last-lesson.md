# Resume at the last lesson, on every device

Triage: done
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

- [x] Rust command tests (in-memory database plus migrations): the resume order, one case per rule, including a last lesson that is no longer in the course.
- [x] Rust: the last lesson is in the enrolment rows sync sends and is applied on merge; the newer `updated_at` wins in both directions (prior art: the sync tests in `p2p/sync.rs`). The guardian mirror tests still pass.
- [x] Desktop UI: open lesson 3, leave, reopen the course with no lesson in the URL, and lesson 3 opens; Home's continue action opens lesson 3.
- [x] `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo check` for iOS with `--features tutoring-video-ios`, `npm run check:tauri-commands`, `vue-tsc` and the desktop UI suite pass.

## Notes

### 2026-12-06

- `b152279d` adds `enrollments.last_element_id` (nullable, no foreign key, so a peer's row still inserts when the lesson is missing locally) and `Enrollment.last_element_id` on both sides. `record_last_lesson` refuses a lesson outside the enrolment's course and bumps `updated_at` only when the lesson changes. `resume_lesson` holds the order: the URL lesson, the last lesson, the first incomplete lesson, the first lesson, each falling through when the lesson is not in the course. It reads the course's first enrolment in `list_enrollments` order, the one the player records into. Restarting a course clears the last lesson.
- `6c2b77d6` makes the player ask `resume_lesson` (passing `?element=` when present) and record every lesson it shows. Home's continue card and resume hero still open `/learn/<course>` with no lesson, so they land on the same lesson; Home itself is unchanged. The motion, package and cmi5 fixture backends and the player Vitest mock answer the new commands.
- `9566fb9a` lists the migration as 59, per the stream allocation; this branch lists 56 (from main) and 59. The schema test now requires increasing versions with gaps allowed, and the upgrade tests count pending migrations from the list (39 for the provisional notifications case, main's 38 plus this one). `8d83e3bd` first carried 56 and 57 from other streams; `250bb713` reverts it.
- Red first: the Rust tests failed to compile before the functions existed. Removing the last-lesson rule failed the last-lesson case, and ordering by id instead of position failed four cases. The new browser spec failed at the reopen step in Chromium with the player's recording call removed. The sync round trip, `the_last_lesson_travels_with_the_enrolment_and_the_newer_write_wins`, passed on its first run because enrolment sync sends whole rows; it pins the column in the outbound payload and the newer write winning in both directions.
- Checks: `cargo fmt --check`, `cargo clippy -p alexandria-node --all-targets --features personhood-lab,dev-seeding -- -D warnings` (without the video feature locally, because of Homebrew FFmpeg 9.1) and `cargo check -p alexandria-node --target aarch64-apple-ios --features tutoring-video-ios` passed. The `db::`, `enrollment` and `p2p::` tests (guardian mirror included) passed: 351. The full `cargo test -p alexandria-node --features personhood-lab,dev-seeding` passed 2,508, with 5 failures that are timeouts under load: two iroh oversized-blob fetches (`Err(Timeout)`, which also fail alone), a profile worker switch (`Elapsed`) and two record-sharing tests, which pass with `--test-threads=1`. `python3 scripts/db/generate-schema-doc.py --check` and its unit test passed, and the schema guide is regenerated. `npx vue-tsc -b --noEmit`, `npm run check:tauri-commands`, `npm run i18n:parity`, `npm run i18n:no-raw-text`, `bash scripts/check-docs.sh` and `npm test` (1,237) passed. `DESKTOP_UI_PORT=5847 npm run test:desktop-ui -- --workers=3 --timeout=90000 --retries=1` passed 1,007 with 4 skipped; 9 passed on retry: three motion chat-arrival cases and six WebKit SCORM 2004 packages.
