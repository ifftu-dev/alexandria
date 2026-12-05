# The search history store, its rules and the palette's two groups

Triage: ready-for-agent
Type: task
Repos: alexandria
Part of: docs/search-history-spec.md

Spec: What is remembered; Where it lives; Limits; Backend module; Scope of recording; Strings (the palette's group labels and result count); Testing Decisions → Rust command tests, boundary tests, Vitest (record on select, lock, empty list), command-name check.

## What to build

The tracer bullet: a search typed in the palette, with a result opened from it, comes back as a row the next time the palette opens with an empty field, and every rule holds in Rust.

- Migration 56 adds the per-profile `search_history` table to the encrypted profile database, holding both kinds of row: a search (identifier, surface, text, normalised key, time last used) and an opened item (identifier, kind, title, subtitle, icon, route, time last opened). Nothing else is stored per row.
- A `search_history` command module (`commands/search_history.rs`, registered in `lib.rs`) with `search_history_list`, `search_history_record`, `search_history_delete`, `search_history_clear` (returns the removed rows) and `search_history_restore` (puts back exactly such a set). Rust enforces: trimming, whitespace collapse and the 200-character cut; the NFKC lower-cased key; refusing text under two characters; a repeat moving to the top; opened items de-duplicated by item identifier; caps of 20 searches and 8 opened items; deleting rows untouched for 90 days when the list is read. No command logs search text.
- A device-scoped setting in the settings registry for **Remember recent searches**, on by default for every profile. While it is off, or while `alexandria_studio::gate::require_no_assessment` reports an assessment in progress, record and restore store nothing and list returns nothing. Writing the setting off clears the store in the same backend action.
- The old synced `ui.omni_recents` setting is removed from the settings registry, with its loading and saving paths in `useOmniSearch` and the reconcile call in `App.vue`. After this, the composable keeps search state only through these commands. No data migration.
- `useOmniSearch` reaches the commands through `useLocalApi()`: it loads the list when the palette opens with an empty field, records the query and the opened item when a result is opened from a query, records only the opened item when a "Jump back in" row is opened, and empties its in-memory list through `onProfileLocked`.
- `OmniSearch.vue` with an empty field shows **Recent searches** (8 rows on a fine pointer, 5 on a coarse pointer, newest first) then **Jump back in** (3 rows). Choosing a recent search puts its text in the field and runs the search again. When the list is empty the existing starting hint shows. The group labels and the result count move into the `omni` locale files for all nine locales (regenerate the i18n keys).
- Only the palette records: the skill graph search (`AtlasSearch`) and the chat thread search make no record call.
- Propose, and wait for the owner's go-ahead on, the doc edits the spec lists: settings.md (the new device-scoped setting, the removed `ui.omni_recents`) and a regenerated database-schema.md.

## Acceptance criteria

- [ ] Rust command tests (in-memory database plus migrations): the cap for each kind; de-duplication across capitals, spacing and Unicode forms with the repeat moved to the top; expiry at 90 days; the two-character and 200-character limits; delete of one row; clear returning the rows and restore putting exactly them back; record, restore and list while the setting is off; writing the setting off clearing the store and writing it on again starting empty; record, restore and list while an assessment is in progress.
- [ ] Boundary tests in the style of `guardian_tables_never_device_synced` and `published_profile_carries_no_account_private_fields`: `search_history` is not in `SYNCABLE_TABLES`, not in `GUARDIAN_SYNC_TABLES`, and is read by no broker operation and no chat context source.
- [ ] A paired-device test in the style of `sync_scoped_setting_propagates_a_to_b` shows the outbound settings snapshot carries no search state, and the registry no longer declares `ui.omni_recents`.
- [ ] Vitest, extending the `useOmniSearch` test: opening a result from a query records the query and the item; opening a "Jump back in" row records only the item; lock empties the list; nothing is shown and the starting hint returns when the list command returns nothing; no search state is written to web storage.
- [ ] `npm run check:tauri-commands`, `npm run i18n:parity`, `vue-tsc -b --noEmit`, `cargo fmt --check`, `cargo clippy -- -D warnings` and the Rust and Vitest suites pass.
