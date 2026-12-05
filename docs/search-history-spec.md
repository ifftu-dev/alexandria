# Search history in the search palette

Status: draft
Updated: 2026-12-05
Triage: ready-for-agent
Repos: alexandria

The search palette remembers the searches that led somewhere, and the person who made them can remove one, remove all, or switch the memory off. Everything it remembers stays in that profile's encrypted database on that device. Background, sources and the options that were weighed: [search-history-research.md](search-history-research.md).

## Problem Statement

The search palette is the app's one global search. When it opens with an empty field it lists the last few things the learner opened, under "Recent". It does not remember what was typed, so a learner who searched "graph theory" yesterday types it again today.

The learner also has no control over that list:

- No row can be removed.
- Nothing in the palette clears the list.
- No switch stops the palette from remembering.
- Settings has no plain control for it either.

Search text is personal. A list of it needs the controls every platform guide asks for: remove one, clear all, and stop recording.

## Solution

Opening the palette with an empty field shows two short groups.

- **Recent searches**: the text of past searches, newest first. A search is remembered only when the learner opened a result from it. Choosing a row puts the text back in the field and runs the search again.
- **Jump back in**: up to three things the learner opened most recently, as today.

Every row has a ✕ that removes it. The Recent searches header has **Clear all**, which empties both groups at once and offers **Undo** for a few seconds. On a keyboard, Shift+Delete removes the highlighted row. On a phone the ✕ is always visible and large enough to tap.

Settings → Security gains a **Privacy** group with one switch, **Remember recent searches**, and one button, **Clear search history**. Turning the switch off also clears what is stored, so "off" always means nothing is kept.

The history never leaves the device: it is not sent to the learner's other devices, a guardian cannot see it, and chat and external assistants cannot read it. Nothing is recorded or shown while an assessment is in progress. Searches older than 90 days are dropped.

## User Stories

1. As a learner, I want the palette to list my recent searches when I open it, so that I can repeat a search without typing it again.
2. As a learner, I want a search remembered only when I opened a result from it, so that half-typed words and dead ends do not fill the list.
3. As a learner, I want choosing a recent search to run it again, so that I see current results and not a stale copy.
4. As a learner, I want a repeated search to move to the top instead of appearing twice, so that the list stays short.
5. As a learner, I want the same search typed with different capitals or spacing to count as one, so that I do not see near-duplicates.
6. As a learner, I want a ✕ on each recent search, so that I can remove one I do not want to see again.
7. As a learner, I want a ✕ on each "Jump back in" row too, so that every remembered row is under my control.
8. As a learner, I want "Clear all" in the palette, so that I can empty the list in one action without going to Settings.
9. As a learner, I want "Clear all" to act at once and offer Undo, so that a slip does not cost me the list and I am not interrupted by a dialog.
10. As a learner, I want the list to show a small number of rows, so that the palette stays quick to scan.
11. As a learner, I want old searches to disappear on their own after 90 days, so that the app does not keep things I have forgotten.
12. As a learner, I want the palette to say the history is on this device only, so that I know where it lives without reading documentation.
13. As a learner, I want a few things I opened recently kept as "Jump back in", so that I can return to a course or skill in one step.
14. As a learner with two paired devices, I want searches on one device to stay on that device, so that removing one never depends on another device being online.
15. As a learner, I want my search history gone when I delete my profile, so that nothing of it is left behind.
16. As a learner, I want the history hidden as soon as I lock the app, so that someone who picks up my device sees nothing.
17. As a learner who uses optional AI checks, I want remembering searches to change nothing about what is sent to a provider, so that history is never sent anywhere.
18. As an instructor, I want my searches for skills and my own courses remembered like anyone else's, so that authoring work is faster.
19. As a person who turns the feature off, I want the switch to clear what is stored, so that "off" means nothing is kept.
20. As a person who turns the feature off, I want the palette to return to its plain starting hint, so that I can see it stopped.
21. As a person who turns the feature off, I want to be asked once before stored searches are cleared, so that I do not lose them by touching a switch.
22. As a person who turns the feature back on, I want it to start empty, so that nothing I cleared comes back.
23. As a person in Settings, I want a "Clear search history" button that says how many searches are saved, so that I know what it will remove.
24. As a person in Settings, I want that button to ask for confirmation, so that I do not clear by accident where there is no Undo.
25. As a person searching Settings for "search history" or "recent searches", I want to land on the Privacy group, so that I can find the controls.
26. As a child under 13, I want the palette to remember my searches like it does for everyone, so that the app is not harder for me to use.
27. As a child under 13, I want my searches to stay on my device, so that I can look things up freely.
28. As a guardian, I want to know that the app does not show me my child's searches, so that I do not expect a view that does not exist.
29. As a guardian, I want any future view of a child's searches to need a separate decision and a visible sign to the child, so that monitoring is never silent.
30. As a second person with their own profile on a shared device, I want to see only my own searches, so that profiles stay separate.
31. As a second person on a shared device, I want nothing of the previous person's searches visible after they lock, so that switching profiles reveals nothing.
32. As a keyboard-only user, I want Up and Down to move through recent rows and Enter to run one, so that I never need the mouse.
33. As a keyboard-only user, I want Shift+Delete to remove the highlighted row, so that removal is one keystroke.
34. As a keyboard-only user on a keyboard without a forward Delete key, I want Shift+Backspace to do the same, so that the shortcut works on my laptop.
35. As a keyboard-only user, I want the highlight to land on the next row after a removal, so that I can remove several in a row.
36. As a keyboard-only user, I want to reach the ✕ and "Clear all" with the keyboard, so that every control is available to me.
37. As a keyboard-only user, I want the footer to show the removal shortcut, so that I can discover it.
38. As a screen-reader user, I want the field announced as a combobox with the active row named, so that I know where I am.
39. As a screen-reader user, I want each remove control to name its search, so that I know what it removes.
40. As a screen-reader user, I want removals and clearing announced without my focus moving, so that I can keep working.
41. As a phone user, I want the ✕ always visible with a 44-pixel target, so that I can remove a row with my thumb.
42. As a phone user, I want tapping a row to run the search and tapping ✕ to remove it, so that the two never get confused.
43. As a phone user, I want five rows at most, so that the list fits above the keyboard.
44. As a phone user, I want removal to work by tap alone, so that I do not need to discover a swipe or a long press.
45. As a learner who searches in Hindi, Bengali, Telugu, Marathi or Chinese, I want my searches stored and shown exactly as I typed them, so that they are readable.
46. As a learner who searches in Urdu, I want rows to read right to left with the ✕ and "Clear all" at the end of the line, so that the layout matches my language.
47. As a learner who mixes scripts in one search, I want the text shown in its natural direction, so that it is not scrambled.
48. As an assessment taker, I want nothing recorded while an assessment is in progress, so that the attempt leaves no trace in my history.
49. As an assessment taker, I want no past searches shown while an assessment is in progress, so that the palette offers no prompts during the attempt.
50. As a sponsor relying on an assessment, I want search history off during attempts in every build, so that it cannot act as a notes store.
51. As a learner using the skill graph's own search or the chat thread search, I want those searches not to appear in the palette's history, so that private conversation searches are not listed elsewhere.
52. As a learner in dark mode, I want the rows, ✕ and Undo bar to be as readable as in light mode, so that the controls are never lost.
53. As a learner who prefers reduced motion, I want rows to leave without animation, so that removal does not move the screen.
54. As a translator, I want every new label in the locale files, so that the feature reads naturally in all nine languages.

## Implementation Decisions

**What is remembered**

- Two kinds of row in one store: a **search** (the text typed) and an **opened item** (what the "Jump back in" group shows: identifier, kind, title, subtitle, icon and route, as the palette keeps today).
- A search is recorded only when the learner opens a result found by it. Never on a keystroke, never for a search with no result opened, never for text shorter than two characters.
- Search text is stored trimmed, with inner whitespace collapsed, at most 200 characters. A second, normalised form (Unicode NFKC, lower-cased) is the de-duplication key. A repeat moves the row to the top with a new time.
- A search row holds an identifier, the surface that recorded it (only the palette for now), the text, the key and the time last used. No result list, no count, no device label.
- Opened items are de-duplicated by item identifier.

**Where it lives**

- A new per-profile table, `search_history`, in the encrypted profile database, added by the next free migration (56 when this was written).
- Device-only. The table is in neither the device-sync table list nor the guardian-sync allowlist. No broker operation and no chat context source reads it.
- The opened-items list moves into this store and becomes device-only. The old synced setting that held it is removed from the settings registry, with its loading and saving paths. Search state is kept nowhere outside the encrypted profile database.
- No data migration: the project is pre-launch and existing recents are dropped.

**Limits**

- Keep the 20 most recent searches; show 8 on desktop and 5 on phones.
- Keep the 8 most recent opened items; show 3. Keeping more than are shown lets the next row appear when one is removed.
- Rows untouched for 90 days are deleted when the list is read.
- History is shown only while the field is empty.

**Backend module**

- A small `search_history` command module with `search_history_list`, `search_history_record`, `search_history_delete` and `search_history_clear`. Clear returns the rows it removed, and one further command, `search_history_restore`, puts exactly such a set back; it exists only for Undo and obeys every rule below.
- The rules are enforced in Rust, not in the page: the cap, de-duplication, expiry, the off switch and the assessment gate. While the switch is off, or while the existing assessment gate reports an assessment in progress, record and restore store nothing and list returns nothing.
- No command logs search text.
- The palette's composable holds the list in memory, empties it on profile lock through the existing lock hook, and reaches the commands through the shared local API wrapper.

**Palette controls**

- Group headers: "Recent searches" with **Clear all** at the end of the line, then "Jump back in".
- Each row ends with a ✕ remove button. With a fine pointer it appears on hover and on the highlighted row, with a target of at least 24 by 24 pixels. With a coarse pointer it is always shown, rows are 44 pixels tall and the target is 44 by 44 pixels.
- Keyboard: Up and Down move with wrap-around; Enter runs the highlighted search or opens the highlighted item; Right Arrow moves to the row's remove cell, where Enter removes; Shift+Delete and Shift+Backspace remove the highlighted row. After a removal the highlight lands on the next row, or the previous one at the end. Focus never leaves the field.
- **Clear all** clears both groups at once and shows "Search history cleared · Undo" for about six seconds or until the palette closes, whichever comes first. The cleared rows are held in memory only for that window. Removing a single row has no Undo.
- Semantics: the field is a combobox that names its active row; the history groups are a grid whose rows have two cells (text, remove); search results stay a listbox. A visually hidden status region announces "Removed … from recent searches" and "Search history cleared".
- The footer shows the removal shortcut on fine pointers and "On this device only".
- Touch is tap only: no swipe-to-delete and no long press.
- In right-to-left locales the ✕ and **Clear all** sit at the inline end, and search text takes its own direction.
- On phones the palette fills the screen, as in the agreed mock.
- The combobox behaviour follows the skill graph search, which already implements it. Rows that leave use the shared list transition, which respects reduced motion. The dialog keeps the shared modal focus handling.

**Settings**

- A **Privacy** group inside the existing Security section, the same on desktop and phone. No new top-level section.
- Switch **Remember recent searches**: one device-scoped setting, on by default for every profile, learners under 13 included. Turning it off clears the store in the same backend action. If anything is stored, the shared confirm dialog asks first.
- Button **Clear search history**, with the number of saved searches beside it and the shared confirm dialog.
- Two lines of plain text: "Kept on this device. Never synced, never shown to a guardian, never read by chat." and "Nothing is saved during an assessment. Searches older than 90 days are removed."
- "search history", "recent searches" and "clear" join the section's search keywords.

**Scope of recording**

- The palette only. The skill graph search and the chat thread search do not record. In-page filters and pickers do not record.
- Optional AI checks are unchanged: running a remembered search sends what typing it would send, and only if the learner enabled that. History itself is never sent.

**Strings**

- All new labels, hints and announcements go in the locale files for all nine locales, through the existing machine-plus-review process. The palette's group labels and result count, which are English literals today, move into the locale files in the same change.

## Testing Decisions

A good test here checks what a person or another part of the system can observe: what the list command returns after a sequence of commands, what a sync snapshot contains, what the palette shows and announces. It does not assert on SQL text, private helpers or component internals.

- **Rust command tests** (in-memory database plus migrations) for the `search_history` module: the cap for each kind; de-duplication across capitals, spacing and Unicode forms; expiry at 90 days; the two-character and 200-character limits; delete of one row; clear and restore; record and list while the switch is off; the switch clearing the store; record and list while an assessment is in progress.
- **Three boundary tests**, in the style of `guardian_tables_never_device_synced` and `published_profile_carries_no_account_private_fields`: the table is not device-synced, is not in the guardian allowlist, and is not readable by any broker operation or chat context source. The paired-device settings test (`sync_scoped_setting_propagates_a_to_b`) is the prior art for asserting that an outbound snapshot carries no search state.
- **Vitest** for the palette composable, extending the existing `useOmniSearch` test: record on select, remove, clear, Undo inside and after the window, lock emptying the list, nothing shown when the list command returns nothing.
- **Desktop UI suite** (see [desktop-ui-validation.md](desktop-ui-validation.md)): removal by keyboard and where the highlight lands, focus staying in the field, Clear all and Undo, the status announcements, the phone layout with its always-visible 44-pixel ✕, a right-to-left locale, and light and dark themes. Prior art: the skill graph keyboard checks and the confirm dialog checks in the same suite.
- The command-name check that compares the frontend's command list with the Rust side must pass with the new commands.
- Not automated: a real-phone pass for thumb reach and the on-screen keyboard.

## Out of Scope

- Syncing search history between a learner's devices.
- Any guardian view of a child's searches.
- Recording in the skill graph search, the chat thread search, Settings search or any in-page filter.
- Swipe-to-delete, long press, and Undo for removing a single row.
- Suggestions, autocomplete from history while typing, or popular searches.
- Changes to how search finds results. Better matching is part of the small-models work.
- A new top-level Privacy section in Settings.
- A whole-profile export that includes search history.

## Further Notes

- Keeping 8 opened items while showing 3, the six-second Undo window, and the restore command are implementation defaults chosen here. The limits for searches (20, 8, 5, 90 days) are settled.
- When this ships, update [settings.md](settings.md) for the new device-scoped setting, regenerate [database-schema.md](database-schema.md), and add a short entry to [user-guide.md](user-guide.md).
- Open-source options surveyed, with the reason each was rejected (details and versions in the research note):
  - Algolia's recent-searches autocomplete plugin: it draws with a second rendering framework, so the palette would have foreign markup and styles. Its store shape and its remove-button label were borrowed.
  - VueUse `useStorage`: it targets web storage, which is not the encrypted profile database; with a custom backend it adds nothing over the app's own composable pattern.
  - Reka UI and Headless UI comboboxes: rows are options, which cannot hold a remove button; either would be the app's first headless library, for one popup.
  - `cmdk-vue`, `vue-command-palette` and `vue-kbar`: the palette already exists, and two of the three are no longer maintained.
  - Zag.js, Ark UI and `autocomplete.js`: each would own markup that Vue already owns.
- Adopted as patterns instead: the ARIA combobox with a grid popup, and the layout grid example with a remove cell per row.
- Platform guidance disagrees on clearing: Apple advises against alerts for common, undoable actions and Android asks for a confirmation dialog. The palette follows the first (Undo) and Settings the second (confirm), because Settings has nowhere to show Undo.

## Tickets

| Ticket | Repos | Title |
|---|---|---|
| [01](search-history/01-store-commands-and-palette-groups.md) | alexandria | The search history store, its rules and the palette's two groups |
| [02](search-history/02-palette-remove-clear-and-undo.md) | alexandria | Remove, Clear all and Undo in the palette |
| [03](search-history/03-settings-privacy-group.md) | alexandria | The Privacy group in Settings → Security |
| [04](search-history/04-real-phone-pass.md) | alexandria | Real-phone pass for the palette's history |
