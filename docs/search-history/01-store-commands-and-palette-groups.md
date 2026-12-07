# The search history store, its rules and the palette's two groups

Triage: done
Type: task
Repos: alexandria
Part of: docs/search-history-spec.md

Spec: What is remembered; Where it lives; Limits; Backend module; Scope of recording; Strings (the palette's group labels and result count); Testing Decisions → Rust command tests, boundary tests, Vitest (record on select, lock, empty list), command-name check.

## What to build

The tracer bullet: a search typed in the palette, with a result opened from it, comes back as a row the next time the palette opens with an empty field, and every rule holds in Rust.

- Migration 58 (56 when this ticket was written; main took 56 and the polish allocation holds 57 for interviews) adds the per-profile `search_history` table to the encrypted profile database, holding both kinds of row: a search (identifier, surface, text, normalised key, time last used) and an opened item (identifier, kind, title, subtitle, icon, route, time last opened). Nothing else is stored per row.
- A `search_history` command module (`commands/search_history.rs`, registered in `lib.rs`) with `search_history_list`, `search_history_record`, `search_history_delete`, `search_history_clear` (returns the removed rows) and `search_history_restore` (puts back exactly such a set). Rust enforces: trimming, whitespace collapse and the 200-character cut; the NFKC lower-cased key; refusing text under two characters; a repeat moving to the top; opened items de-duplicated by item identifier; caps of 20 searches and 8 opened items; deleting rows untouched for 90 days when the list is read. No command logs search text.
- A device-scoped setting in the settings registry for **Remember recent searches**, on by default for every profile. While it is off, or while `alexandria_studio::gate::require_no_assessment` reports an assessment in progress, record and restore store nothing and list returns nothing. Outside an assessment or interview check, switching the setting off clears the store in the same backend action. During a check, the backend keeps both the setting and the hidden rows.
- The old synced `ui.omni_recents` setting is removed from the settings registry, with its loading and saving paths in `useOmniSearch` and the reconcile call in `App.vue`. After this, the composable keeps search state only through these commands. No data migration.
- `useOmniSearch` reaches the commands through `useLocalApi()`: it loads the list when the palette opens with an empty field, records the query and the opened item when a result is opened from a query, records only the opened item when a "Jump back in" row is opened, and empties its in-memory list through `onProfileLocked`.
- `OmniSearch.vue` with an empty field shows **Recent searches** (8 rows on a fine pointer, 5 on a coarse pointer, newest first) then **Jump back in** (3 rows). Choosing a recent search puts its text in the field and runs the search again. When the list is empty the existing starting hint shows. The group labels and the result count move into the `omni` locale files for all nine locales (regenerate the i18n keys).
- Only the palette records: the skill graph search (`AtlasSearch`) and the chat thread search make no record call.
- Propose, and wait for the owner's go-ahead on, the doc edits the spec lists: settings.md (the new device-scoped setting, the removed `ui.omni_recents`) and a regenerated database-schema.md.

## Acceptance criteria

- [x] Rust command tests (in-memory database plus migrations): the cap for each kind; de-duplication across capitals, spacing and Unicode forms with the repeat moved to the top; expiry at 90 days; the two-character and 200-character limits; delete of one row; clear returning the rows and restore putting exactly them back; record, restore and list while the setting is off; writing the setting off clearing the store and writing it on again starting empty; record, restore and list while an assessment is in progress.
- [x] Boundary tests in the style of `guardian_tables_never_device_synced` and `published_profile_carries_no_account_private_fields`: `search_history` is not in `SYNCABLE_TABLES`, not in `GUARDIAN_SYNC_TABLES`, and is read by no broker operation and no chat context source.
- [x] A paired-device test in the style of `sync_scoped_setting_propagates_a_to_b` shows the outbound settings snapshot carries no search state, and the registry no longer declares `ui.omni_recents`.
- [x] Vitest, extending the `useOmniSearch` test: opening a result from a query records the query and the item; opening a "Jump back in" row records only the item; lock empties the list; nothing is shown and the starting hint returns when the list command returns nothing; no search state is written to web storage.
- [x] `npm run check:tauri-commands`, `npm run i18n:parity`, `vue-tsc -b --noEmit`, `cargo fmt --check`, `cargo clippy -- -D warnings` and the Rust and Vitest suites pass.

## Notes

2026-12-05

- `6f6f89f2` adds migration 56, the device preference and the five profile-scoped commands. The paired-device test first reproduced the retired recents key in an outbound snapshot. Outbound settings now follow the current registry. Broker fixture requests check SQLite reads, and a chat test checks the assembled request with both a goal and a lesson attached.
- `0957d187` connects palette selection, replay and profile locking to the store. The selection test first failed on the missing record command. The two-group component tests first failed on the headings. Both suites passed after the palette changes. Chromium and WebKit passed the light and dark layout checks at 360×800, 390×844 and 1280×800.
- `0df9d355` updates the schema inventory generator and migration expectations. Pending owner approval, regenerate `database-schema.md` and document the new device setting and removal of synced recents in `settings.md`.
- `8ac1b7fd` also checks SQLite reads during chat request assembly. The full frontend suite passed (1,222 tests). Workspace Clippy passed with all targets and the non-video CI features.
- Integration order: the scorecard schema occupies migration 56 on its feature line. This ticket retains migration 56 against its original baseline. At integration, apply scorecard 56 first, place search history at 57, adjust the migration expectations and schema inventory, and verify fresh databases and upgrades from the shared prerequisite. (Superseded on 2026-12-06, below.)

2026-12-06

- Migration number: main took 56 (`status_list_documents`) and the polish allocation gives search history 58, holding 57 for the interviews stream. `6f586a4e` merged the integration branch, and `dac19353` merged `origin/main`. That merge drops the panel scorecard migration the integration branch had carried, so this branch lists 56 from main and its own 58. The runner compares history by position and accepts the gap. The contiguity test became an ascending-order test. The provisional-notification upgrade tests count `MIGRATIONS.len() - 18` (39 here, 38 on main), and the generator test expects versions 1–56 and 58. `docs/database-schema.md` was regenerated because CI's `generate-schema-doc.py --check` and its Python test compare it with the schema. `settings.md` stays a proposal.
- `39e3e3f3` pins the schema object counts at 165 tables and 143 indexes. The earlier commits had not updated `the_schema_object_counts_are_pinned`.
- Boundary tests: `history_is_outside_both_replication_allowlists` (both allowlists), the broker harness authorizer in `crates/alexandria-mcp/tests/common/mod.rs` (every broker operation) and `search_history_never_reaches_chat_context`.
- Checks after the main merge: `cargo fmt --check`, workspace Clippy with all targets (`personhood-lab,dev-seeding`, excluding `moq-media` and `live`, because Homebrew FFmpeg 9.1 breaks local video builds), `vue-tsc`, `check:tauri-commands`, `i18n:parity`, `i18n:no-raw-text`, `check-docs.sh`, `generate-schema-doc.py --check` and the Vitest suite (1,222) passed. Workspace Rust tests: 3,299 passed. The only failures were local iroh peer-fetch tests (`content_store::fetch`, `offline_peer_fetch`) and one status-list host test. They time out, a different set fails on each run, and none of them touches code this branch changes. The motion desktop-UI specs passed (50/50 for `motion` and `motion-step4`, 23/23 for `motion-surfaces`) once machine load fell. At a load average above 50, the first navigation timed out.

- Post-review, `ddce9ca9` makes Clear return an empty list during an assessment and preserves both kinds of row until the session ends. The regression test reproduced the lost rows before the fix. A serialization test also checks the flat opened-item payload in both directions.
