# Reading position on this device

Triage: done
Type: task
Repos: alexandria
Part of: docs/phone-chrome-spec.md
Blocked by: docs/phone-chrome/07-reading-mode.md, docs/phone-chrome/08-resume-last-lesson.md

Spec: Resume (stage 2): reading position; Testing Decisions → Rust command tests, Desktop UI suite.

## What to build

- A device-only, per-profile store of how far down a text lesson the learner has read, keyed by course and lesson, outside `SYNCABLE_TABLES` and the guardian snapshot. Commands to save, read and clear it.
- The player saves the position from reading mode's scroll listener (throttled), restores it once the lesson's content has laid out, and clears it when the lesson is completed. Text lessons only.

## Acceptance criteria

- [x] Rust command tests (in-memory database plus migrations): save, read and clear; the position appears in nothing sync sends, including the settings snapshot and the guardian snapshot (prior art: the sync allow-list test).
- [x] Desktop UI: scroll halfway through a text lesson, leave, reopen it, and the scroller returns to the same offset after layout; after completing the lesson it reopens at the top.
- [x] `cargo fmt --check`, `cargo clippy -- -D warnings`, `npm run check:tauri-commands`, `vue-tsc` and the desktop UI suite pass.

## Notes

### 2026-12-06

- `85a868d3` exercises a fetched text lesson whose content arrives after entry. On the first Chromium run, reopening at 390 px returned to 0 instead of the saved 758 px. The same test covers completion and runs in both themes at 390×844, 360×800 and 1280×800.
- `df7db534` adds migration 63 and the per-profile save, read and clear commands. The player uses the existing scroll listener, coalesces writes over 400 ms, captures the final offset on navigation and restores after the text renderer supplies its content. Scrolling back to the top, completing the lesson or restarting the course clears the saved position.
- Rust command tests first reproduced two stale offsets. A late save recreated 181 px after local completion. A completion synced from a paired device left 4729.25 px on the receiving device. Both cases now pass. The sync payload, its settings and the guardian activity snapshot all exclude reading positions.
- Rust checks used `cargo test -p alexandria-node --lib --features personhood-lab,dev-seeding <filter> -- --test-threads=1`. The filters `db::schema_tests`, `enrollment::tests`, `p2p::sync::tests` and `p2p::guardian::tests` passed 25, 20, 18 and 22 cases respectively. The two `reading_position` cases also passed alone. `cargo fmt --check`, schema regeneration, its freshness check and both generator tests passed. `cargo clippy -p alexandria-node --all-targets --features personhood-lab,dev-seeding -- -D warnings` passed with the local video feature omitted per the build rules.
- `npx vue-tsc -b --noEmit`, the Tauri command guard, locale parity and the raw-text check passed. All 1,246 Vitest tests passed with one worker and a 30 s test timeout after six atlas failures on the first run.
- The integrated desktop UI suite ran with two workers, a dedicated port, a 90 s test timeout and one retry. Playwright reported 1,128 passed, four passed on retry and six skipped. All 12 reading-position cases passed on their first attempt. Native device verification remains with the [stage 2 phone pass](11-stage-2-phone-pass.md).

### Integration verification, 2026-12-06

- `858112e1` fast-forwarded from `54cc7dcb`. All five incoming SSH signatures verified and all five DCO trailers matched their authors. `7d289a46` merged `0e56b5d0`, keeping the device-only haptics test and the two-view skill graph settings. The schema lists 58 migrations, numbered 1 through 56, then 59 and 63.
- `c978ed46` fixes a phone top-bar overlap exposed by the hosted desktop suite. At 360×800 and 200% text, Ubuntu 24.04 with DejaVu Sans reproduced the same measurements in Chromium and WebKit. The instructor label ended at 229.55 px and Search started at 224 px. Keeping the translated casing and using 4 px horizontal padding and margin leaves the full label visible and the title 53 px wide. The existing assertions cover both default and doubled text.
- On that Ubuntu image, `playwright test phone-top-bar.spec.ts reading-position.spec.ts --project=chromium --project=webkit --workers=2 --retries=0` passed all 42 cases. All 12 reading-position cases restored the offset after layout and reopened at the top after completion. The checks span both themes at 360×800, 390×844 and 1280×800.
- `cargo test -p alexandria-node --lib --features personhood-lab,dev-seeding <filter> -- --test-threads=1` passed `db::schema_tests` (25), `enrollment::tests` (20), `p2p::sync::tests` (18), `p2p::guardian::tests` (22), `settings::registry::tests` (11) and `settings::store::tests` (16). The two `reading_position` cases also passed in isolation, including late saves after local completion and clearing a local offset on inbound completion. `cargo fmt --check` and `cargo clippy -p alexandria-node --all-targets --features personhood-lab,dev-seeding -- -D warnings` passed on macOS.
- `npx vue-tsc -b --noEmit`, `npm run check:tauri-commands` (577 commands), `npm run i18n:parity` (4,403 keys across eight translations) and `npm run i18n:no-raw-text` (225 files) passed. `npm test -- --maxWorkers=1 --testTimeout=30000` passed all 1,229 tests.
- Release Readiness passed. `node scripts/check-release-readiness.mjs` and `python3 -m unittest discover -s scripts -p 'test_*.py'` passed on macOS (16 tests) and Ubuntu (15 passed, one Apple-framework test skipped). Both runs discovered both schema-generator tests. `python3 scripts/db/generate-schema-doc.py --check`, the docs check and the commit-subject check passed.
- The complete macOS desktop suite ran on dedicated port 49950 with three workers, a 90 s timeout and one retry available. Of 1,130 cases, 1,124 passed on the first attempt and six were skipped. Both atlas performance cases passed.
- Native evidence stays with the [Android inset matrix](05-android-safe-area-insets.md) and the [stage 1](06-stage-1-phone-pass.md) and [stage 2](11-stage-2-phone-pass.md) phone checklists. The API 28 rendered layout and current WebView system-bar parity still need native verification. Physical-phone checks include paired-device lesson resume, same-device scroll restoration, keyboard behavior and haptics.
