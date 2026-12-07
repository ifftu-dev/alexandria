# The review opens on the scorecard and remembers that it was sent

Triage: done
Type: task
Repos: alexandria
Part of: docs/interviews-visual-pass-spec.md

Spec: Implementation Decisions → Review and scorecard; Lists and the candidate's Interviews page (loading and not-found on the review page); Further Notes (build order step 4); Testing Decisions → Desktop UI suite, Vitest, Rust command tests.

## What to build

Only `pages/interviews/Review.vue` and the panel scorecard command path change; the call is untouched, so this runs in parallel with the shell work.

- **Panel seat.** The review opens on a Scorecard tab. The scorecard is the main pane; Transcript, Summary, Integrity and Notes are the evidence pane, beside it on desktop and tabs on a phone (Scorecard first).
- **Ratings.** Each criterion shows its full label, its coverage chip and a four-segment rating ("1 Weak" to "4 Strong", at least 44 pixels tall) with "Not rated" as the cleared state. The recommendation is four large segments. "Send to {organisation}" sits in a bar pinned to the bottom of the pane.
- **Sent state.** The app stores the last scorecard it sent and when, with the local session, and returns it with the session. After sending, and after a reload or offline, the bar reads "Sent at 14:02" with "Edit and send again"; sending again replaces the scorecard in Cloud, as it does today.
- **Own interview.** A local interview's review has no scorecard and opens on Summary.
- **Tabs and states.** Review tabs are real tabs (tab roles, a selected state, arrow keys). A loading skeleton and a not-found state with a way back; a panel seat's back returns to the previous page.
- New strings into the English catalogs; colours, radii and type sizes from the tokens.
- Propose matching edits to interview-assistant.md and the database schema guide, and wait for the owner's go-ahead.

## Acceptance criteria

- [x] Rust command test: sending a scorecard stores it with its time against the session, a second send replaces the stored one, and the stored scorecard is returned with the session (a failed send stores nothing).
- [x] Vitest, `Review.test.ts`: a panel seat opens on Scorecard and a local interview on Summary with no scorecard; ratings clear back to "Not rated"; after a send, remounting the page shows "Sent at …" and "Edit and send again". Existing cases stay green.
- [x] Desktop UI, light and dark, at 390×844 and 1440×900: the review opens on the scorecard for a panel seat; the send bar's box is inside the viewport with a long scorecard; the sent state is still shown after a page reload; tabs expose the tab role with one selected.
- [x] `cargo fmt --check`, `cargo clippy -- -D warnings`, the interview panel tests, `npm run check:tauri-commands`, `vue-tsc -b --noEmit`, `npm test` and `npm run test:desktop-ui` pass.

## Notes

### 2026-12-05

- `d892ed05` implements the scorecard-first review and records the scorecard and time after Cloud accepts the send. `04695338` integrates the call and list fixtures. `f97be01b` supports read-only criteria when showing sent coverage.
- The remount test first reproduced a scorecard hidden by a pending Cloud status request. The review now loads the receipt from the session before that request completes. A Rust regression test also caught dropped coverage fields when reading the receipt.
- `cargo test -p alexandria-node --lib interview_panel` passed all seven command tests against a local fixture. The checks include a rejected first send, a successful replacement, and a rejected resend that preserves the previous receipt. The `commands::interview::tests` and `db::schema_tests` filters passed another eight and 23 tests respectively.
- All 18 review browser cases passed on Chromium and WebKit, in light and dark, at 360×800, 390×844, 1100×800 and 1440×900. The phone cases check the send bar against the actual bottom navigation.
- `npx vue-tsc -b --noEmit`, the Tauri command guard, catalog parity, raw-text checks and Rust formatting passed. The full Vitest suite passed all 1,231 tests with `npm test -- --maxWorkers=2 --testTimeout=30000` after ten timeouts outside review at the default five-second limit.
- `DESKTOP_UI_PORT=5398 npm run test:desktop-ui -- --workers=2 --retries=2` passed the full suite with 966 passes and four skips. An earlier run timed out in an unrelated motion test, which passed in isolation.
- After integrating the shared call shell in `a1320531`, all 134 browser checks for interview calls, review and the list passed, as did 45 focused Vitest cases, strict TypeScript, the Tauri command guard and both locale checks.
- `cargo clippy -p alexandria-node --all-targets --features personhood-lab,dev-seeding -- -D warnings` passed. Workspace-wide Clippy also builds video dependencies and failed locally in Homebrew FFmpeg 9.1 CUDA headers. The app check used the local non-video feature set.
- Proposed guide edits pending approval: describe offline scorecard review and resending in [Interview assistant](../interview-assistant.md), and regenerate the [database schema guide](../database-schema.md) to list migration 56 and the two receipt columns. Both the schema freshness check and the generator’s document comparison report the pending guide update.
