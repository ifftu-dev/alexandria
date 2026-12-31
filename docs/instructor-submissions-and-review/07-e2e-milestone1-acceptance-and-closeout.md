# 07 End-to-end Milestone 1 multi-profile acceptance suite and close-out

Triage: ready-for-agent
Type: task
Repos: alexandria
Part of: alexandria/docs/instructor-submissions-and-review-spec.md
Blocked by: alexandria/docs/instructor-submissions-and-review/05-private-p2p-delivery-and-attachments.md, alexandria/docs/instructor-submissions-and-review/06-desktop-and-phone-parity-ui.md

Spec sections: *Solution* (First implementation milestone), *Testing Decisions* (First milestone, complete cycle; Device parity; Permissions and conflict; Timing and versions).

## What to build

Prove the entire Milestone 1 acceptance contract end-to-end across separate Author, Learner, and TA profiles using production handlers, real loopback peer-to-peer delivery, and both desktop and phone UI viewports, then verify all repository CI gates and record completion notes.

- Add a comprehensive multi-profile Rust integration test (`src-tauri/tests/instructor_submissions_e2e.rs`) covering:
  1. **Complete cycle:** Author configures IRL Review with rubric, previews with zero production side effects, publishes, and appoints a TA → Learner enrolls on a separate profile, submits a recognisable original attachment offline, simulates app restart, partial transfer (withheld from TA), reconnect + duplicate retry (1 attempt, 1 allowance) → TA claims one complete attempt, inspects original attachment bytes, saves an interrupted draft and recovers it, adds a private staff note, and returns criterion feedback for revision → Learner receives feedback (without private staff note) and submits revision 2 → Author releases revised grade → Learner sees both attempts, original feedback, revised evidence, final score, and updated completion state.
  2. **Permissions & conflict:** Unrelated learner and another course's staff denied; concurrent offline decisions preserve both drafts until author resolves; removed TA's queued decision rejected and open review returned to author.
  3. **Timing & versions:** On-time offline submission delivered after deadline counts on time with both clocks preserved; late pre-claim replacement warns and retains original eligibility; post-claim replacement requires request; last-attempt revision past cut-off grants +1 attempt with new due date; mid-attempt rubric edit preserves original frozen rubric for active attempt.
- Add a Playwright end-to-end walkthrough test covering the full phone-only and desktop author/learner/TA journey across Chromium and WebKit (including zoom + draft survival across reload).
- Run all repository gates (`cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo test`, `vue-tsc -b --noEmit`, `npm run check:tauri-commands`, `npm test`, `npm run test:desktop-ui`, `scripts/check-docs.sh`, `scripts/check-commit-messages.sh`) and record any remaining physical-device verification notes in the spec/ticket notes.

## Acceptance criteria

- [x] `instructor_submissions_e2e` passes all complete-cycle, permission/conflict, and timing/version scenarios across separate profiles and real loopback libp2p nodes.
- [x] Playwright walkthrough passes on both desktop and phone viewports in Chromium and WebKit.
- [ ] Full repository verification gates (`./scripts/check.sh --fast`, targeted/new Rust test suites, `npm run test:desktop-ui`, `scripts/check-docs.sh`, `scripts/check-commit-messages.sh`) pass with zero warnings or errors.
- [ ] Milestone 1 tickets carry dated closing notes and `Triage: done`; parent spec remains `Status: active` (until follow-on milestones complete) with a dated Milestone 1 progress note.

## Verification

2026-12-06 — The three-profile IPC journey passed publication, offline save, encrypted-profile restart, partial transfer, retry, claim, draft recovery, revision, release and learner completion. A second publication test preserved the frozen rubric and delivered its replacement to a fresh enrollment. The companion review lifecycle and private-delivery suites exercised permission changes, conflicting decisions, replacement requests and both deadline clocks.

Chromium and WebKit each completed the author, learner and TA walkthrough at 390 px and 1280 px. They used registered application commands, separate encrypted profiles and local peers. The browser host supplied fixture PNGs through the file-picker boundary. The full Playwright run passed 1,072 tests with six skipped, including passes for both performance tests.

Rust 1.91.0 passed all 3,447 workspace tests that ran. Twenty tests were ignored, including the browser host that Playwright runs separately. Strict TypeScript, the release frontend build, 1,265 Vitest tests, command and translation guards, and the dependency audit passed. The build and audit emitted existing warnings.

The non-writing schema check applied all 66 migrations and found 187 application tables. The checked-in schema reference describes 62 migrations. Its update and the warning-free repository gate remain open.

2026-12-07 — Revision `ad4138f4964fcc3118a08f17beae97b46f9ad6ea` addressed all 11 review findings. Verification covered reconnecting through a real shared relay, submissions from cached IRL Review 0.1.0, claims racing with replacements, and preservation of offline drafts. Rust passed 3,453 tests with 20 ignored, Vitest passed 1,272, and Playwright passed 1,072 with 6 skipped. The fast gate remains blocked because the schema check found 67 migrations and the reference documents 62. Native cross-device release remains unverified.

### Native walkthrough

- Android 16 emulator — Created separate learner and instructor profiles, relaunched and unlocked the learner, and opened Courses, Inbox and Team as the instructor. In the rebuilt app the instructor used Android Downloads to select a ruler-and-leaf PNG in learner preview. Both the learner and reviewer saw its original filename, the reviewer saw the image, and the app confirmed both preview steps.
- Clean-install dependency — The configured origin served the released IRL Review 0.1.0 screens. It returned HTTP 404 for the two changed 0.1.2 screen hashes. The Android preview used the four content-addressed IRL Review files from release staging installed into the isolated test app. A clean-device run requires a peer or release origin serving those files.
- iPhone simulator — Created an instructor profile, opened the showcase lesson and inspected the IRL Review prompt, rubric controls and preview gate. Device control timed out. Reopening reported that the agent tools did not start within 30 seconds.
- The native cross-device submit, revision and release journey remains open. No physical handset was available.

2026-12-31 — The schema reference is current again: the generator's check and `scripts/check-docs.sh` both pass on main at 93 migrations. The full gate has not been rerun, so its criterion stays open. The cross-device journey on installed apps moved to [ticket 15](15-native-cross-device-acceptance.md).
