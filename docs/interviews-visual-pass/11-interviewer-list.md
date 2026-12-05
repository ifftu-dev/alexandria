# The interviewer's list: segments, rows and a loading state

Triage: done
Type: task
Repos: alexandria
Part of: docs/interviews-visual-pass-spec.md

Spec: Implementation Decisions → Lists and the candidate's Interviews page (the interviewer's list); Further Notes (build order step 9); Testing Decisions → Vitest, Desktop UI suite.

## What to build

Only `pages/interviews/Index.vue` and its create dialog change.

- The statistic cards go; an Upcoming / In progress / Completed control groups the interviews. The list fills the window.
- Each row says the title, the candidate, the time, the status in plain words, coverage, and one action whose label says what it does.
- Phone: compact rows of about 72 pixels and "New interview" in the header, so the first interview is on the first screen.
- A loading skeleton while the list loads; the page title follows the polished screens' style.
- The page stays in Instructor mode. The hard-coded strings (default criteria, row actions, the subtitle) and the raw status badge move into the catalogs; the delete icon button gets an accessible name.

## Acceptance criteria

- [x] Vitest for the list: interviews fall into Upcoming, In progress and Completed by status; each row shows its status in words and one action; the skeleton shows while loading and the empty state when there are none.
- [x] Desktop UI, light and dark, at 390×844 and 1440×900: no statistic cards; on a phone the first row's box starts within the first screen and "New interview" is in the header; the delete button is reachable by its name.
- [x] `npm run i18n:no-raw-text` finds no hard-coded strings in the list page; `vue-tsc -b --noEmit`, `npm test`, `npm run build` and `npm run test:desktop-ui` pass.

## Notes

### 2026-12-05

- Built (`8746b8af`):
  - Replaced the three statistic cards and `max-w-6xl` wrapper in `src/pages/interviews/Index.vue` with a full-width list grouped by an `AppTabs` segmented control (`Upcoming`, `In progress`, `Completed`) with counts and per-segment empty states.
  - Replaced the card grid with single-row list items showing title, plain-language status with dot, candidate name, relevant timestamp, plan/coverage summary, one action button (`Open plan`, `Rejoin call`, `Open review`) and an accessible named delete button (`Delete {title}`).
  - Compact 72 px rows on phones with `New interview` in the header and 44 px touch targets; desktop aligns columns across the full viewport width; page title matches the polished screens (`text-3xl font-bold` on desktop).
  - Added a loading skeleton (`role="status"`) while the list first loads, followed by `EmptyState` when empty.
  - Moved all remaining hard-coded strings (default criteria, sponsored role assessment default title, row statuses, actions, timestamps, coverage, segment labels, segment empty states, delete label and loading label) into `src/locales/en/interviews.json` and regenerated `src/i18n/keys.d.ts`. Non-English `interviews.json` catalogs remain owned by ticket 14 (`interviews.` is in `PENDING_TRANSLATION`).
- Tests & checks:
  - `npx vitest run src/pages/interviews/Index.test.ts` (7/7 passed) and full `npm test` (155 files, 1227 tests passed, including `progressMarkers.test.ts` and `motionDurations.test.ts`).
  - `DESKTOP_UI_PORT=5303 npx playwright test tests/desktop-ui/interviewer-list.spec.ts` (12/12 passed across Chromium and WebKit, light and dark, 1440×900, 390×844 and 360×800).
  - `npx vue-tsc -b --noEmit`, `npm run build`, `npm run check:tauri-commands`, `npm run i18n:parity`, `npm run i18n:no-raw-text` and `bash scripts/check-docs.sh` all passed.
