# Real-phone pass for the palette's history

Triage: ready-for-human
Type: task
Repos: alexandria
Part of: docs/search-history-spec.md
Blocked by: docs/search-history/02-palette-remove-clear-and-undo.md, docs/search-history/03-settings-privacy-group.md

Spec: Palette controls (coarse pointer, phone layout); Testing Decisions → "Not automated".

Needs the owner, on a real iOS and a real Android phone with a build of the integration branch.

## What to build

Nothing new: a hands-on check of what the desktop UI suite cannot reach, with any defect filed as a note on the ticket that owns it.

## Acceptance criteria

- [ ] With the on-screen keyboard up, the full-screen palette shows at most five recent searches and the three "Jump back in" rows without covering the field.
- [ ] Every ✕ and **Clear all** is reachable and hit first time with a thumb; tapping a row runs it and tapping ✕ removes it, never the other way round.
- [ ] Clear all then Undo restores the list; closing the palette during the Undo bar drops it.
- [ ] Turning **Remember recent searches** off in Settings asks once, and the palette then opens with the plain starting hint.
- [ ] Locking the app and unlocking shows the profile's own rows only after unlock; a second profile on the same phone sees none of them.
