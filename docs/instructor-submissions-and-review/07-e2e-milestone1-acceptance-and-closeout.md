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

- [ ] `instructor_submissions_e2e` passes all complete-cycle, permission/conflict, and timing/version scenarios across separate profiles and real loopback libp2p nodes.
- [ ] Playwright walkthrough passes on both desktop and phone viewports in Chromium and WebKit.
- [ ] Full repository verification gates (`./scripts/check.sh --fast`, targeted/new Rust test suites, `npm run test:desktop-ui`, `scripts/check-docs.sh`, `scripts/check-commit-messages.sh`) pass with zero warnings or errors.
- [ ] Milestone 1 tickets carry dated closing notes and `Triage: done`; parent spec remains `Status: active` (until follow-on milestones complete) with a dated Milestone 1 progress note.
