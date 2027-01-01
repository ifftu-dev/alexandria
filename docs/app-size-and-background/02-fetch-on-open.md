# 02 Fetch a demo video when its lesson opens

Triage: ready-for-agent
Type: task
Repos: alexandria
Part of: alexandria/docs/app-size-and-background-spec.md
Blocked by: alexandria/docs/app-size-and-background/01-videos-leave-binary.md

Spec: Decisions 2, 3, 4.

## What to build

- Generalise `plugins/files.rs` so an indexed file of either kind goes through one store and one fetcher.
- Fetch the clip when the lesson opens, then store it in the profile's content store under its hash.
- Show progress, "This video needs a connection" with a retry, and a full disk as plain states in the video lesson.

## Acceptance criteria

- [x] Test: a clip already on the device is not fetched again.
- [x] Test: a wrong hash and a wrong size are refused, and the next source is tried.
- [x] Test: leaving the lesson cancels nothing another open lesson needs.
- [ ] Played on a real phone and on a Mac from a release build: first open downloads, second open works offline.
- [x] Playwright covers the three states at phone 360 and desktop 1280 widths, light and dark.

## Pointers

`src-tauri/src/plugins/files.rs`, `src-tauri/src/commands/content.rs`, `src/components/course/`.

## Notes

Publishing an example course needs its clips, so it fetches the missing ones first and says so if it cannot.
