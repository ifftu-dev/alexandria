# Search history research

Status: draft
Updated: 2026-12-20

**Goal researched:** "Search should remember past searches and the user has control over deleting them one by one or all together easily."
**Scope:** every search surface in the app (desktop and phone), what is stored today, platform conventions, accessibility, privacy guidance, open-source options, and a recommended design. Research only: nothing was built.
**Method:** code claims cite `path:line` at commit `a6b317e0`, read from source and not run. External claims cite the page that was fetched on 2026-12-05. **Verified** means the quoted text was read on that page in this pass; **unverified** means it was not, and the claim should be checked before it is relied on. Nothing here is legal advice.

## Bottom line

1. The app has one global search (the omni search palette) and ten in-page filters and pickers. Only the palette stores anything, and it stores the last eight **items opened**, not the text typed. There is no control in the palette to remove one or all of them.
2. Recommended: a per-profile `search_history` table in the encrypted profile database, device-only, holding the query text of searches that led somewhere. The palette shows it under **Recent** with a remove button on every row and a **Clear** button in the header; Settings gets an on/off switch and the same clear action.
3. No library fits. The reusable ones either bring a second renderer, write to web storage, or model rows as options that cannot hold a remove button. The app already has the pieces: a hand-written combobox, modal focus handling and a list transition.
4. Eight decisions need the owner (last section).

## Part A: the codebase today

### Search surfaces

| # | Surface | Component | Backing | What is searched | Debounce | Where |
|---|---|---|---|---|---|---|
| 1 | Omni search palette | `src/components/omni/OmniSearch.vue`, `src/composables/useOmniSearch.ts` | `list_skills`, `list_courses`, `search_catalog`, `classroom_list` (`useOmniSearch.ts:142-147`), then optional `decision_search` (`:171`) | Local profile database, SQL `LIKE` (`src-tauri/src/commands/taxonomy.rs:234`, `src-tauri/src/commands/catalog.rs:51`); courses and classrooms are filtered in the webview (`useOmniSearch.ts:249-261`) | 150 ms (`:34`) | Desktop and phone |
| 2 | Skill graph search | `src/components/skills/AtlasSearch.vue`, owned by `SkillAtlasExplorer.vue:839` | None: filters the loaded graph (`SkillAtlasExplorer.vue:305-338`) | Skill names in memory, top 8 (`:329`) | None | Detailed and Web views; desktop and phone |
| 3 | Chat thread search | `src/components/chat/ChatPanel.vue:258-266` | `chat_search_threads` (`src-tauri/src/commands/ai_chat.rs:77-79`) | Local FTS5 index over the learner's own messages (`src-tauri/src/db/ai_chat_search.sql`) | 200 ms (`ChatPanel.vue:169-180`) | Chat history view |
| 4 | Settings search | `src/pages/Settings.vue:118-166`, `:561`, `src/utils/settingsSearch.ts` | None | Section labels, keywords, installed plugin settings | None | Sidebar on desktop; the section list on phones |
| 5 | Skills browse filter | `src/pages/skills/Index.vue:41`, `:84-90`, `:193` | None | Loaded skills | None | Page |
| 6 | Credentials filter | `src/components/skills/MySkillsPanel.vue:23`, `:37-45`, `:90` (moved from the old Credentials page after this research) | None | Your skills, by name | None | My skills tab |
| 7 | Credential pickers | `src/components/credential/SourceCredentialsModal.vue:56`, `:150`; `ShareCredentialModal.vue:115` with `src/composables/useCredentialShare.ts:229-250` | None | Loaded credentials | None | Dialogs |
| 8 | Installed plugins filter | `src/components/settings/PluginsPanel.vue:72-90`, `:407` | None | Name, version, source, capabilities, tags | None | Settings |
| 9 | Skill tag picker (instructor) | `src/components/composer/SkillTagPicker.vue:16-32`, `:87` | None | Loaded skills | None | Composer |
| 10 | Goal skill search in chat | `src/components/chat/ChatActionCard.vue:61-76`, `:258-263` | `list_skills` | Local taxonomy, top 6, two characters minimum | 250 ms | Chat action card |
| 11 | Test data filter (development builds) | `src/components/settings/DeveloperSeedsPanel.vue:15`, `:36`, `:163` | None | Seed catalogue | None | Settings |

Not search surfaces: the courses page has a kind filter only (`src/pages/courses/Index.vue:18-26`); the plugin browse page, classrooms, tutoring and opinions pages have no text search; there is no in-app people, tutor, organisation or talent search. Username resolution (`src/pages/ProfileMe.vue:87`, `src/pages/u/InstructorGraph.vue:108`) is a route-driven lookup, not a typed search.

### The omni search palette in detail

- **Entry points:** a button styled as a field in the centre of the top bar (`src/components/layout/AppTopBar.vue:274-289`), `Cmd/Ctrl+F` and `/` outside editable fields (`src/composables/useKeyboardShortcuts.ts:81`, `:87`, `:258`), both rebindable. While focus is inside the skill graph, `/` goes to the graph's own search instead (`SkillAtlasExplorer.vue:406-416`). The comment at `src/layouts/AppLayout.vue:150` names another shortcut and is out of date.
- **Layout:** a centred dialog over a dimmed, blurred backdrop: `card`, `max-w-[40rem]`, top offset `15vh` on desktop and `6vh` on phones (`OmniSearch.vue:124-134`). A 48 px input row with a magnifier, the placeholder "Search skills, courses, communities, classrooms…" and an `esc` key cap; a scrolling list capped at `60vh` on desktop and `38vh` on phones (`:177`); a 36 px footer with arrow and Enter hints (hidden on coarse pointers) and a result count (`:239-254`).
- **Results:** grouped under Skills, Courses, Public catalog, Classrooms, five per group (`useOmniSearch.ts:18-33`), each a row with an icon, a title and a muted subtitle (`OmniSearch.vue:194-233`). The highlighted row is `bg-primary/10`.
- **Empty state:** with no stored items, a centred hint "Start typing to search across skills, courses, communities, and classrooms." and "Try: graphs, cybersecurity, design" (`:157-164`, `src/locales/en/omni.json`). With stored items, an uppercase **Recent** label and the items with a clock icon (`:180-185`, `:210-213`).
- **Keyboard:** Up and Down move with wrap-around, Enter opens, Escape closes (`:47-61`, `useModalFocus` at `:26`). The dialog has `role="dialog"` and `aria-modal`; the input and rows carry no combobox, listbox or `aria-activedescendant` semantics.
- **Two small text gaps found on the way:** group labels (`useOmniSearch.ts:25-30`) and the footer's "result/results" (`OmniSearch.vue:252`) are English literals, not translated strings.

### What is stored today

- **The palette stores opened items, not queries.** Choosing a result calls `addRecent(item)` with the result's id, type, title, subtitle, icon and route; the list is de-duplicated by id and capped at eight (`useOmniSearch.ts:120-135`, `:340-346`). The typed text is discarded on close (`:81-91`).
- **Where:** the `ui.omni_recents` setting (`src-tauri/src/settings/registry.rs:261-269`), a JSON value in the per-profile `app_settings` table (`src-tauri/src/db/schema.rs:332-337`), hydrated after unlock (`src/App.vue:166`, `useOmniSearch.ts:263-338`) and emptied from memory on lock (`:348-364`). The registry label calls the value "recent queries", which it is not.
- **Scope:** `Scope::Sync` (`registry.rs:263`), so the value is offered to the user's other paired devices through `settings_outbound_snapshot` (`src-tauri/src/p2p/sync.rs:698`) and merged last-write-wins as one whole value (`src-tauri/src/settings/store.rs:152-190`).
- **Controls:** none in the palette. The only removal path is Settings → Advanced → All settings → Search → Reset, which shows the first 40 characters of the JSON (`src/components/settings/AdvancedSettingsPanel.vue:103-119`).
- **No other surface stores a query.** The skill graph keeps its query in in-memory view state for the session; every other filter is a component-local ref. Web storage elsewhere holds theme, locale, motion, shortcut and call-device caches, the chat panel width, essay drafts and a session-only course kind filter, none of them search text.

### How per-profile state is stored

- **Settings:** `settings/registry.rs` declares every key; `useSetting<T>()` gives the frontend a two-way ref; scope is `sync` or `device` ([settings guide](settings.md)). That guide lists what does not belong in settings: session ephemera, drafts and secrets.
- **Migrations:** `src-tauri/src/db/schema.rs:40` holds `MIGRATIONS` as `(number, name, sql)`; the baseline is 1 and the last entry is 55 (`:204`). Larger migrations are `.sql` files beside it, included with `include_str!`. Each runs in its own transaction (`src-tauri/src/db/mod.rs:277`).
- **Isolation and encryption:** each profile has its own SQLCipher database, keyed from that profile's password, under its own directory ([multi-user profiles](multi-user-profiles.md)). Deleting a profile needs its password and removes its data (`src-tauri/src/commands/profile.rs:580`). There is no whole-profile export; the export commands cover credentials, learning records and the recovery phrase only (`src/generated/tauri-commands.ts`).

### What crosses the device boundary

| Path | Carries | Search data today |
|---|---|---|
| Device sync | Three tables (`src-tauri/src/domain/sync.rs:22`) plus `scope='sync'` settings | `ui.omni_recents`, to the user's own paired devices |
| Guardian link | An allowlist of six tables (`src-tauri/src/p2p/guardian.rs:31-41`) | Nothing: settings are not in it |
| Published profile | Public fields only; a test forbids account-private fields (`src-tauri/src/domain/profile.rs:139`) | Nothing |
| Optional AI checks, search task | The query and candidate titles (`src-tauri/src/commands/decisions.rs:447-461`) | The live query, only when the user has enabled the provider and the search task (`:174-184`); refused under 13 (`:162-170`, test at `:583`) |
| External assistants (MCP broker) | A fixed list of operations (`crates/alexandria-studio/src/broker.rs:226-239`) | Nothing: no operation reads settings generically or any search state |
| Learning records and xAPI | Learning records | Nothing |
| Telemetry | None exists | Nothing |

Privacy invariants are enforced by tests that fail when a table or field is added to a path without a deliberate decision: `guardian_tables_never_device_synced` (`p2p/guardian.rs:818`), `published_profile_carries_no_account_private_fields` (`domain/profile.rs:139`) and the under-13 refusal tests in `commands/decisions.rs`.

**Off-device searches:** only surface 1, and only through the optional provider above. Catalogue search reads announcements already received (`commands/catalog.rs:1-5`); it sends no query to the network. Chat thread search states "Nothing is sent" (`commands/ai_chat.rs:77`).

**AI chat:** chat has no tool calls today, and its context comes only from sources the learner attaches ([chat spec](ai-chat-spec.md) §9.1). The spec plans read tools that wrap the broker's handlers (§16); none of those handlers reads search state.

**Assessments:** chat, the tutor and external assistants are paused by one backend check, `alexandria_studio::gate::assessment_in_progress` (`crates/alexandria-studio/src/gate.rs:23`). The same check is the natural gate for history.

## Part B: primary sources

### Platform conventions

- **Apple, Searching** ([source](https://developer.apple.com/tutorials/data/design/human-interface-guidelines/searching.json), verified): "When you display a personʼs recent searches before they start typing … you can help people search faster and type less." Also: "Take privacy into consideration before displaying search history." and "If you do show search history, provide a way for people to clear it if they want."
- **Apple, Search fields** ([source](https://developer.apple.com/tutorials/data/design/human-interface-guidelines/search-fields.json), verified): suggestions may include "recent searches when available". No guidance on removing one item.
- **Android** ([source](https://developer.android.com/develop/ui/views/search/adding-recent-query-suggestions), verified): "To protect the user's privacy, always provide a way for the user to clear the recent query suggestions." and "Provide a confirmation dialog to verify that the user wants to delete their search history."
- **Material search view** ([source](https://raw.githubusercontent.com/material-components/material-components-android/master/docs/components/Search.md), verified): the view may show "Search history when the `SearchView` is first expanded". The Material 3 guideline pages did not render; the history icon and suggestion-removal guidance are **unverified**.
- **Windows** ([source](https://learn.microsoft.com/en-us/windows/apps/develop/ui/controls/text-controls), verified): "Suggested terms can draw from a combination of popular search terms and historical user-entered terms." No guidance on clearing or removing.
- **How shipped products delete** (help pages, verified unless marked):
  - Chrome desktop removes one address-bar prediction with "Down arrow to highlight + Shift + Delete" ([source](https://support.google.com/chrome/answer/157179?hl=en&co=GENIE.Platform%3DDesktop)). Long-press on mobile is **unverified**.
  - YouTube puts a close icon "beside a search to delete it" and offers a pause switch ([source](https://support.google.com/youtube/answer/57711)).
  - Safari on iPhone offers a switch: "turn off Show Recent Searches" ([source](https://support.apple.com/guide/iphone/hide-recent-searches-iph9c79f9786/ios)).
  - Spotify's per-row remove and "Clear recent searches", and the App Store's behaviour, are **unverified**.

Common shape: recent searches appear before typing; each row has a remove control; one control clears all; a switch stops recording.

### Accessibility

- **Combobox** ([APG](https://www.w3.org/WAI/ARIA/apg/patterns/combobox/), verified): "The popup may be a listbox, grid, tree, or dialog." Focus stays in the input and the active row is named by `aria-activedescendant`. With a grid popup, Right and Left Arrow move between cells. The pattern defines no key for removing a suggestion.
- **Options cannot hold buttons** ([ARIA 1.2](https://www.w3.org/TR/wai-aria-1.2/#option), verified): `option` has "Children Presentational: True". The [listbox pattern](https://www.w3.org/WAI/ARIA/apg/patterns/listbox/) says it "does not provide an accessible way to present a list of interactive elements" and points to the grid pattern.
- **The matching example** ([APG layout grids](https://www.w3.org/WAI/ARIA/apg/patterns/grid/examples/layout-grids/), Example 2, verified): "Each logical row has two cells: one containing a recipient name link and one containing the remove icon". It announces changes: "an off-screen live region informs screen reader users".
- **Focus after removal** ([APG keyboard interface](https://www.w3.org/WAI/ARIA/apg/practices/keyboard-interface/), verified): focus should move to "the list item following the deleted item", or the browser drops it on the body.
- **Status messages** ([WCAG 4.1.3](https://www.w3.org/WAI/WCAG22/Understanding/status-messages.html), verified): removals are announced through `role="status"` without moving focus.
- **Target size:** WCAG 2.5.8 (AA) asks for "at least 24 by 24 CSS pixels" ([source](https://www.w3.org/WAI/WCAG22/Understanding/target-size-minimum.html)); 2.5.5 (AAA) for 44 by 44 ([source](https://www.w3.org/WAI/WCAG22/Understanding/target-size-enhanced.html)). Apple asks for "a hit region of at least 44x44 pt" ([source](https://developer.apple.com/tutorials/data/design/human-interface-guidelines/buttons.json)); Android for "at least 48dpx48dp" ([source](https://developer.android.com/guide/topics/ui/accessibility/apps)). All verified.
- **Gestures** ([WCAG 2.5.1](https://www.w3.org/WAI/WCAG22/Understanding/pointer-gestures.html), verified): path-based gestures need a single-pointer alternative, so swipe-to-delete can never be the only way.
- **Undo or confirm:** Apple says "Avoid displaying alerts for common, undoable actions, even when they're destructive." ([source](https://developer.apple.com/tutorials/data/design/human-interface-guidelines/alerts.json)); Android's page above asks for a confirmation dialog; Material shows a snackbar that "offer[s] an Undo option" after a delete ([source](https://developer.android.com/develop/ui/compose/components/snackbar)). All verified. The platforms disagree, so this is an owner decision.

### Privacy guidance

- **Search history is revealing** ([Article 29 Working Party, Opinion 1/2008](https://ec.europa.eu/justice/article-29/documentation/opinion-recommendation/files/2008/wp148_en.pdf), verified): "An individual's search history contains a footprint of that person's interests, relations, and intentions." The opinion addresses search engine providers, not history kept on the user's own device.
- **Data minimisation and storage limitation** (GDPR Art. 5(1)(c) and (e), read on an [unofficial mirror](https://gdpr-info.eu/art-5-gdpr/), verified there): data "limited to what is necessary" and kept "no longer than is necessary". Art. 25(2) extends the default to the storage period ([mirror](https://gdpr-info.eu/art-25-gdpr/)).
- **Children** (UK ICO Age Appropriate Design Code, verified): "Settings must be 'high privacy' by default" ([standard 7](https://ico.org.uk/for-organisations/uk-gdpr-guidance-and-resources/childrens-information/childrens-code-guidance-and-resources/age-appropriate-design-a-code-of-practice-for-online-services/7-default-settings/)); retain only what serves features "in which a child is actively and knowingly engaged" ([standard 8](https://ico.org.uk/for-organisations/uk-gdpr-guidance-and-resources/childrens-information/childrens-code-guidance-and-resources/age-appropriate-design-a-code-of-practice-for-online-services/8-data-minimisation/)); and if a parent can monitor, "provide an obvious sign to the child when they are being monitored" ([standard 11](https://ico.org.uk/for-organisations/uk-gdpr-guidance-and-resources/childrens-information/childrens-code-guidance-and-resources/age-appropriate-design-a-code-of-practice-for-online-services/11-parental-controls/)).
- **COPPA** ([FTC FAQ](https://www.ftc.gov/business-guidance/resources/complying-coppa-frequently-asked-questions), verified, in an answer about photos): "You are not collecting personal information simply because your app interacts with personal information that is stored on the device and is never transmitted."

What follows for this feature: keep history on the device, keep little of it, let it expire, make clearing obvious, and never let it reach a guardian without the child being told.

### Open-source options

The app has no UI component library: its dependencies are Vue, vue-router, vue-i18n, Tauri plugins, DOMPurify, force-graph and QR code packages (`package.json`), and its primitives are local (`src/components/ui/index.ts`). Versions below were read from the npm registry on 2026-12-05.

| Option | What it offers | Verdict |
|---|---|---|
| Algolia `@algolia/autocomplete-plugin-recent-searches` 1.19.13, MIT | Recent searches with a built-in remove button, `limit`, and a custom store through `onAdd`, `onRemove`, `getAll` ([docs](https://www.algolia.com/doc/ui-libraries/autocomplete/api-reference/autocomplete-plugin-recent-searches/createRecentSearchesPlugin/)) | **Reject.** It depends on `@algolia/autocomplete-js`, which renders with Preact, so the palette would be drawn by a second framework with its own markup and styles. Its own docs now say "Prefer using the Autocomplete widget from InstantSearch". Borrow its store shape and its "Remove this search" label. |
| VueUse `useStorage`, `@vueuse/core` 15.1.0, MIT | A reactive ref over web storage or a custom backend ([docs](https://vueuse.org/core/useStorage/)) | **Reject.** Web storage is outside the encrypted profile database, and a custom backend adds nothing over `useLocalApi()` with a module-level ref, the app's existing pattern. |
| Reka UI Combobox, `reka-ui` 2.12.0, MIT | An accessible combobox with virtual focus ([docs](https://reka-ui.com/docs/components/combobox)) | **Reject for this change.** Rows are options, which cannot expose a remove button, and it would be the app's first headless library for one popup. Reconsider if the app adopts Reka across its primitives. |
| Headless UI Vue Combobox, `@headlessui/vue` 1.7.23 | The same pattern | **Reject.** The Vue package was last published in 2024 while the React package moved to version 2. |
| `cmdk-vue` 1.0.0, `vue-command-palette` 0.2.3, `@bytebase/vue-kbar` 0.1.8 | Command palettes | **Reject.** The palette exists. `cmdk-vue` pulls in Reka UI; the other two have had no release since 2023 and 2022. |
| Zag.js and Ark UI combobox, `@tarekraafat/autocomplete.js` | Framework-agnostic comboboxes | **Reject.** Not evaluated for per-row actions; each would own DOM that Vue already owns. |

**Adopt as patterns, not packages:** the APG combobox with a grid popup, and APG layout grid Example 2 for the row with a remove cell. In the app, reuse `AtlasSearch.vue` (a working APG combobox, `:87-95`), `useModalFocus`, `MotionList` for rows that leave, and `ConfirmDialog`. The in-house cost is one table, four commands, one composable and changes to one component.

## Part C: recommendation

### Data model

One row per remembered search:

| Field | Meaning |
|---|---|
| `id` | Random identifier, used by delete |
| `surface` | Which search recorded it; `omni` to start |
| `query` | The text as typed, trimmed, inner whitespace collapsed, at most 200 characters |
| `query_key` | The query normalised (Unicode NFKC, lower-cased) for de-duplication; unique with `surface` |
| `used_at` | When it was last used |

No result, no count, no device label: the query is enough to run the search again, and anything more is data kept without a use.

### Where to store it

| Option | For | Against |
|---|---|---|
| **A. Table `search_history` in the profile database** (pick) | Per-row delete is one statement; the cap, de-duplication, pause switch and assessment gate are enforced in Rust; encrypted at rest and per profile by construction; outside every sync and guardian allowlist unless someone adds it, and a test can pin that | One migration and four commands |
| B. A `device`-scoped JSON setting | No new commands; `useSetting` already works | Every change rewrites the whole list; rules live in the webview; history is activity, not a preference, and would appear as raw JSON under All settings |
| C. The existing `sync`-scoped setting | No work | Whole-value last-write-wins loses single deletions between devices; a removal has to reach every device, and under this merge only a newer written value can do that |
| D. Web storage | Synchronous | Not per profile, not in the encrypted database |

With A: migration 56 (the next free number at this commit) creates the table; `commands/search_history.rs` adds `search_history_list`, `search_history_record`, `search_history_delete` and `search_history_clear`; the `ui.omni_recents` key and its hydration path are removed, with no data migration because pre-launch data is disposable.

### Rules

- **Record when a search leads somewhere:** when the learner opens a result, store the query that found it. Never on a keystroke, never for an abandoned or empty-result query, never under two characters.
- **De-duplicate** on `query_key`: a repeat moves the row to the top with a new time.
- **Cap** at 20 stored; show 8 on desktop and 5 on phones, newest first.
- **Expire** rows untouched for 90 days, checked when the list is read.
- **Show** history only while the field is empty. Choosing a row fills the field and runs the search.
- **Which surfaces:** the palette only. The skill graph search could share the store under its own `surface` later. In-page filters never record. Chat thread search never records: it searches private conversations.
- **Device-only:** not in `SYNCABLE_TABLES`, not in `GUARDIAN_SYNC_TABLES`, not readable by any broker operation or chat context source. Add one test per path in the style of `guardian_tables_never_device_synced`.
- **Assessments and interviews:** while `assessment_in_progress` is true, `record` stores nothing and `list` returns nothing; the palette shows results only.
- **Optional AI checks:** unchanged. Re-running a remembered query sends it to the provider exactly as typing it would, and only if the learner enabled that. History itself is never sent.
- **Lock and delete:** the in-memory list empties on lock (the existing `onProfileLocked` hook); deleting the profile deletes the table with the database.
- **Logs:** no command logs query text.

### Controls

**In the palette (empty field):**

```
+------------------------------------------------+
| [magnifier]  Search skills, courses, ...   esc |
+------------------------------------------------+
| RECENT                                   Clear |
| [clock]  graph theory                      [x] |
| [clock]  cybersecurity basics              [x] |
| [clock]  binary search                     [x] |
+------------------------------------------------+
| Up/Down navigate   Enter search                |
| Shift+Delete remove                            |
+------------------------------------------------+
```

- **Remove one:** a remove button (✕ icon) at the end of each row. On a fine pointer it appears on hover and on the highlighted row; on a coarse pointer it is always shown. The glyph is 16 px inside a 44 by 44 px hit area on phones and at least 24 by 24 px on desktop; rows grow to 44 px on coarse pointers.
- **Keyboard:** Up and Down move through rows; Enter runs the search; Right Arrow moves to the row's remove cell and Enter there removes; `Shift+Delete` (and `Shift+Backspace`, for keyboards without a forward Delete key) removes the highlighted row from the field. After a removal the highlight lands on the next row, or the previous one at the end; when the list empties, the starting hint returns. Focus never leaves the field.
- **Semantics:** the field becomes `role="combobox"` with `aria-controls` and `aria-activedescendant`; the recent list is a `grid` of rows with two cells (query, remove); results stay a `listbox`. A visually hidden `role="status"` region says "Removed graph theory from recent searches" and "Recent searches cleared".
- **Clear all:** the **Clear** button in the Recent header. It clears at once and replaces the list with "Recent searches cleared · Undo" until the palette closes. No dialog: the action is common and undoable.
- **Touch:** tap only. No swipe-to-delete or long-press in the first version: the app has no gesture helper, and a tap alternative is required either way.
- **Right-to-left:** ✕ and Clear sit at the inline end.

**In Settings** (there is no Privacy section today; put it in Security):

- A switch **Remember recent searches**. Turning it off stops recording and, after a `ConfirmDialog`, clears what is stored, so "off" always means nothing is kept.
- A button **Clear search history**, with a `ConfirmDialog`, since Settings has no undo row.
- A line of plain text: "Kept on this device, in this profile only. Not shared with a guardian or your other devices."
- Add "search history", "recent searches" and "clear" to the section's search keywords.

### Child profiles

The same behaviour as every other profile: the history is local, encrypted, never synced, and never visible to a guardian. If a guardian view of searches is ever wanted, it is a separate decision that needs a visible sign to the child. Whether the switch starts off for learners under 13 is left to the owner.

### Checks to plan for

Rust tests for the cap, de-duplication, expiry, the assessment gate and the three boundary invariants; Vitest for the composable (record, remove, clear, undo, lock); the desktop UI suite for keyboard removal and focus; new strings in all nine locales; a check in dark mode, at phone width and on desktop.

## Decisions for the owner

1. **Queries or items?** Recommended: remember queries and drop the present list of opened items. Alternative: keep both in one list, with two row kinds.
2. **Device-only or synced?** Recommended: device-only. Syncing needs per-row deletions that reach every device, which the settings merge cannot do.
3. **Which surfaces record?** Recommended: the palette only. Should the skill graph search share it later? Should chat thread search ever record?
4. **Clear all: undo or confirm?** Recommended: undo in the palette, confirm in Settings. Apple and Android guidance differ.
5. **What does "off" mean?** Recommended: stop recording and clear. Alternative: pause and keep what is there.
6. **Cap and expiry.** Recommended: 20 stored, 8 shown (5 on phones), 90 days. Alternative: no expiry.
7. **Default for learners under 13.** Recommended: on, as for everyone, because nothing leaves the device. Alternative: off until switched on.
8. **Where in Settings?** Recommended: Security. Alternative: a new Privacy section, or renaming Security to "Security and privacy".
