# Offline homeschool week planner, shared family activities, observations, and goal authorship

Status: implemented
Updated: 2026-12-06
Triage: done
Repos: alexandria
Part of: ../guardian-family-learning-spec.md
Blocked by: 01-per-recipient-guardian-protocol.md

## Work

Deliver an offline-first homeschool week planner where a family can plan and run a shared activity on one device before pairing, record a single duration with separate sibling roles and outcomes, keep dated guardian observations separate from child words, and preserve goal authorship.

- Add Rust commands, domain types, and composable state for:
  - **Shared family activities**: single title, scheduled day, single materials list, single duration (counted once in the family calendar rollup), and per-child participant roles (`role_title`, `role_prompt`, `completion_state`: `open` | `finished` | `come_back_later`, `learner_response`: `come_back_later` | `ask_for_help` | `done_for_today` | null, optional `learner_note`). Support swapping roles between siblings and ending a session once while recording each child's outcome independently so one child can finish while another remains open for tomorrow.
  - **Guardian observations**: dated notes recorded against a specific child, stored and displayed distinctly from the child's own words.
  - **Goal authorship**: personal child goals, adult-assigned work/goals, and jointly accepted shared goals (recording proposer and mutual acceptance state).
- Enforce quiet-exit semantics: closing an activity quietly leaves it `open`; only an explicit learner `"Ask for help"` reports that the learner wants help.
- Build the Week Planner UI inside `/guardian` (reachable both as a tab and as an opt-in start screen), placing shared sibling roles side by side on desktop and stacked in the same reading order on phones, with single-counted weekly duration charts using child colours and patterns. Ensure planning and starting an activity works completely offline before any guardian pairing exists.
- Update all 9 locale catalogs, regenerate `tauri-commands.ts` and `i18n/keys.d.ts`, and satisfy `i18n:parity` and `i18n:no-raw-text`.

## Tests

- Rust unit tests for offline planning before pairing, single calendar duration rollup across multi-child activities, role swapping, independent per-child completion after ending a session once, quiet-exit vs explicit help request, observation separation, and goal authorship transitions (proposed → shared on mutual acceptance).
- Vitest tests for the planner composable and UI components covering desktop/phone role ordering, single-counted duration, independent completion, and motion/i18n guards.

## Verification on 2026-12-06

The implementer reported seven planner tests passing against a migrated database using a temporary adapter, and 705 passing Vitest tests. Browser geometry tests at 390 px and 1200 px checked that sibling roles keep their reading order when stacked or side by side and that neither layout overflows.

The planner component and backend commands landed in `16973bbc`. Ticket 02 connected the Week Planner to the guardian home.

## Notes

2026-12-06 — Closed after all seven planner Rust tests passed in the app crate against the migrated database. They cover offline planning before pairing, single-counted duration, role swaps, independent outcomes, quiet exits, observations, goal acceptance and rollback.

Eight Chromium and WebKit checks passed across 390 px and 1200 px. The guardian home opened on notebooks by default, the Week Planner tab showed the shared activity, and returning to the guardian home restored the saved planner preference. The weekly total counted the activity once, and sibling roles kept their reading order in stacked and side-by-side layouts.
