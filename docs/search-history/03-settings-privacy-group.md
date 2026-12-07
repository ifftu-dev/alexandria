# The Privacy group in Settings → Security

Triage: done
Type: task
Repos: alexandria
Part of: docs/search-history-spec.md
Blocked by: docs/search-history/01-store-commands-and-palette-groups.md

Spec: Settings; Strings (Settings labels); Testing Decisions → Desktop UI suite (confirm dialog prior art).

## What to build

A **Privacy** group inside the existing Security section of `Settings.vue`, the same on desktop and phone. Frontend only: the setting and the commands come from ticket 01. Runs beside ticket 02, which owns the palette.

- Switch **Remember recent searches** (`AppSwitch`) bound to the device-scoped setting from ticket 01. Turning it off when anything is stored first asks through `ConfirmDialog`; cancelling leaves the switch on and the rows kept. With nothing stored it turns off without asking. Turning it back on starts empty.
- Button **Clear search history** with the number of saved searches beside it (from `search_history_list`), confirmed through `ConfirmDialog`; it calls `search_history_clear` and the count drops to zero. No Undo here.
- The two lines of plain text from the spec, word for word.
- "search history", "recent searches" and "clear" join the Security section's search keywords, so searching Settings for them lands on the group.
- All new labels go in the `settings` locale files for all nine locales (regenerate the i18n keys; if ticket 02 merged first, regenerate again rather than hand-merging the generated keys file).

## Acceptance criteria

- [x] Desktop UI suite (`tests/desktop-ui`, prior art the confirm dialog checks), with a stubbed backend: off with rows stored asks once, and confirming leaves the list command returning nothing; cancelling keeps the switch on; off with nothing stored does not ask; Clear search history shows the count, asks, and shows zero afterwards; searching Settings for "search history" and "recent searches" opens the Security section at the Privacy group; desktop and phone widths in light and dark themes.
- [x] `npm run i18n:parity`, `npm run i18n:no-raw-text`, `vue-tsc -b --noEmit` and the Vitest suite pass.

## Notes

2026-12-06

- `85e8251e` adds `src/components/settings/SearchHistoryPrivacy.vue` inside a Privacy group in the Security section of `src/pages/Settings.vue`, wires Settings search keywords (`search history`, `recent searches`, `clear`) and `?group=privacy` scrolling to land on the group, removes `search_history_clear` from `scripts/tauri-command-allowlist.json`, adds strings across all nine `settings.json` locale files with regenerated `src/i18n/keys.d.ts`, and adds stubbed backend + Playwright coverage in `tests/desktop-ui/searchHistoryBackend.ts` and `tests/desktop-ui/settings-privacy.spec.ts`.
- Checks: `npx vue-tsc -b --noEmit`, `npm run check:tauri-commands` (577 registered, 521 invoked, 56 allowlisted), `npm run i18n:parity` (4,423 keys across 8 locales), `npm run i18n:no-raw-text` (225 `.vue` files clean), `npm test` (154 files, 1,222 tests), `bash scripts/check-docs.sh`, and Playwright desktop UI specs `settings-privacy` (28/28 across Chromium and WebKit, light and dark, 360×800 / 390×844 / 1280×800) plus `confirm-dialog` and `motion-surfaces` (52/52) all passed.
- Deviations: none. Note that `src/i18n/keys.d.ts` and `scripts/tauri-command-allowlist.json` will need a quick regen/recheck if merged alongside ticket 02.

- Post-review, `2914ee05` reads the current history when the learner turns remembering off. A browser test opens Settings with an empty store, adds a search, then cancels the confirmation and verifies that the search survives. This test failed before the fix and passes on Chromium and WebKit.
