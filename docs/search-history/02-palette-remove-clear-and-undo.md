# Remove, Clear all and Undo in the palette

Triage: done
Type: task
Repos: alexandria
Part of: docs/search-history-spec.md
Blocked by: docs/search-history/01-store-commands-and-palette-groups.md

Spec: Palette controls; Strings (new palette labels and announcements); Testing Decisions → Vitest (remove, clear, Undo), Desktop UI suite.

## What to build

Every remembered row in the palette can be removed, both groups can be cleared at once with Undo, and all of it works by keyboard, screen reader, touch and in a right-to-left locale. Frontend only: `useOmniSearch`, `OmniSearch.vue` and the `omni` locale files; the commands come from ticket 01.

- Each row in both groups ends with a ✕ remove button that calls `search_history_delete`. Fine pointer: shown on hover and on the highlighted row, target at least 24 by 24 pixels. Coarse pointer: always shown, rows 44 pixels tall, target 44 by 44 pixels. Tap only: no swipe and no long press. Removing a single row has no Undo; the next kept row fills the group.
- **Clear all** at the end of the Recent searches header calls `search_history_clear`, holds the returned rows in memory only, and shows "Search history cleared · Undo" for about six seconds or until the palette closes, whichever is first. Undo calls `search_history_restore` with exactly those rows; after the window they are dropped.
- Keyboard: Up and Down with wrap-around; Enter runs the highlighted search or opens the highlighted item; Right Arrow moves to the row's remove cell, where Enter removes; Shift+Delete and Shift+Backspace remove the highlighted row. After a removal the highlight lands on the next row, or the previous one at the end. Focus never leaves the field. Follow the combobox behaviour of `AtlasSearch`.
- Semantics: the field is a combobox naming its active row; the history groups are a grid whose rows have two cells (text, remove); results stay a listbox. Each remove control names its search. A visually hidden status region announces "Removed … from recent searches" and "Search history cleared".
- The footer shows the removal shortcut on fine pointers and "On this device only" always.
- Leaving rows use the shared `MotionList` transition (reduced motion respected); the dialog keeps `AppModal` focus handling. On phones the palette fills the screen. In right-to-left locales the ✕ and **Clear all** sit at the inline end and search text takes its own direction.
- All new labels, hints and announcements go in the `omni` locale files for all nine locales (regenerate the i18n keys; if ticket 03 merged first, regenerate again rather than hand-merging the generated keys file).
- Propose, and wait for the owner's go-ahead on, a short user-guide.md entry for the palette's history and its controls.

## Acceptance criteria

- [x] Vitest, extending the `useOmniSearch` test: remove deletes one row and the next kept row appears; Clear all empties both groups; Undo inside the window restores exactly the cleared rows; Undo after the window, or after the palette closes, restores nothing.
- [x] Desktop UI suite (`tests/desktop-ui`, prior art the skill graph keyboard and confirm dialog checks): removal by Shift+Delete, Shift+Backspace and the remove cell, with the highlight landing on the next row or the previous one at the end; focus staying in the field; Clear all and Undo; both status announcements; the phone layout with an always-visible 44 by 44 pixel ✕; a right-to-left locale; light and dark themes.
- [x] `npm run i18n:parity`, `npm run i18n:no-raw-text`, `vue-tsc -b --noEmit` and the Vitest suite pass.

## Notes

2026-12-06

- `b405eda3` implements single-row removal (`search_history_delete`), **Clear all** (`search_history_clear`) with a six-second in-memory **Undo** bar (`search_history_restore`), ARIA combobox + two-cell grid semantics with `aria-activedescendant` and `role="status"` announcements, `MotionList` row leave transitions, fine/coarse pointer sizing (28×28 px hover/selected on fine pointers; 44×44 px always-visible on coarse pointers), full-screen phone layout, RTL inline-end layout and directional arrow handling, footer copy ("On this device only" always, removal shortcut on fine pointers), translations for all nine `omni.json` locales plus regenerated `src/i18n/keys.d.ts`, and removes the three newly wired commands from `scripts/tauri-command-allowlist.json`.
- Checks: `npx vue-tsc -b --noEmit`, `npm run check:tauri-commands` (577 registered, 523 invoked, 54 allowlisted), `npm run i18n:parity` (4,416 keys across 8 locales), `npm run i18n:no-raw-text` (224 `.vue` files), `npm test` (154 files, 1,227 tests), `bash scripts/check-docs.sh`, and Playwright desktop UI across Chromium and WebKit (`tests/desktop-ui/omni-history.spec.ts`, `motion-surfaces.spec.ts`, `top-bar-drag.spec.ts`: 92 passed, 2 Windows-only skipped on WebKit; light/dark contrast checks, 390×844 and 360×800 touch phone viewports, and Urdu RTL).
- Proposed doc edit (pending owner go-ahead): add a short **Search history** subsection under `## Where your data is stored` in `docs/user-guide.md` covering the palette's Recent searches and Jump back in groups, removing one row (✕ or Shift+Delete / Shift+Backspace), Clear all with six-second Undo, device-only encrypted profile storage, 90-day expiry, and suppression during assessments.

- Post-review, `2914ee05` makes the combobox announce the history grids and the results listbox. Result groups take their accessible names from their headings. An Urdu browser test checks the field direction with both Latin and Urdu text and verifies that Left Arrow reaches the remove cell.
