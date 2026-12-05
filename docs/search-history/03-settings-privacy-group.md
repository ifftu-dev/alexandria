# The Privacy group in Settings → Security

Triage: ready-for-agent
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

- [ ] Desktop UI suite (`tests/desktop-ui`, prior art the confirm dialog checks), with a stubbed backend: off with rows stored asks once, and confirming leaves the list command returning nothing; cancelling keeps the switch on; off with nothing stored does not ask; Clear search history shows the count, asks, and shows zero afterwards; searching Settings for "search history" and "recent searches" opens the Security section at the Privacy group; desktop and phone widths in light and dark themes.
- [ ] `npm run i18n:parity`, `npm run i18n:no-raw-text`, `vue-tsc -b --noEmit` and the Vitest suite pass.
