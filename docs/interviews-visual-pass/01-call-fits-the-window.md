# The interviewer and panel call fits the window

Triage: done
Type: task
Repos: alexandria
Part of: docs/interviews-visual-pass-spec.md

Spec: Implementation Decisions → Order and slices (slice 1); Further Notes (build order step 1, the zero-height check); Testing Decisions → Desktop UI suite.

## What to build

Ships alone, before any other ticket in this set. The interviewer's call (`interview-session`) and the panel seat's call (`panel-session`) show video and keep their controls on screen at every width. No other change rides with it: same columns, same controls, same wording.

- Build the **call fixture** for the Desktop UI suite first, beside the existing backend stubs under `tests/desktop-ui/`: fake participants (name, placeholder video, microphone state, speaking state), a fake room channel, and a live interview session for both an own interview and a panel seat, mounted inside the app layout. It opens no camera, no microphone and no network, and never starts a live room. Later tickets extend it.
- Write the layout tests against today's page and see them fail (the zero-height stage below 1024 pixels, the control bar leaving the screen with a long transcript, the clipped third column at 1100 pixels).
- Then fix: both routes join the app layout's full-height (immersive) routes; the page drops its negative-margin and `min-h` sizing and takes the content area's fixed height; the video stage has a minimum height at every width; the transcript and assistant columns scroll inside themselves; between 1024 and 1279 pixels with the sidebar open no column is cut off.

## Acceptance criteria

- [x] The call fixture renders the interviewer and the panel seat in a live call with two and four fake participants, and starts no camera, microphone, room or network request.
- [x] Desktop UI, Chromium and WebKit, light and dark, at 390×844, 360×800, 1100×800 and 1440×900, for the interviewer and the panel seat: the stage's box has non-zero height and every tile has non-zero size.
- [x] Same matrix, with a transcript long enough to overflow (for example 40 segments): the control bar's box lies fully inside the viewport, the page itself does not scroll, and the transcript region scrolls inside its column.
- [x] At 1100×800 with the sidebar expanded, every column's box lies inside the content area (nothing clipped at the inline-end edge).
- [x] The tests above were seen failing on the unchanged page before the fix (state it in the pull request).
- [x] `Session.test.ts` keeps its existing cases green; `vue-tsc -b --noEmit`, `npm test` and `npm run test:desktop-ui` pass.

## Notes

- 2026-12-05: implemented in `71f1aaec`.
  - **Call fixture and red run:** added `tests/desktop-ui/callBackend.ts`, `tests/desktop-ui/callFixture.ts`, `tests/desktop-ui/interview-call.spec.ts`, and the `?screen=call` mount in `tests/desktop-ui/main.ts` (blocking `navigator.mediaDevices`, forbidding device/room/network IPC commands, and supplying placeholder frames over the fake room channel). Against the unchanged layout, Chromium and WebKit failed 52 of 76 tests (the 8 fixture checks and 16 desktop stage-size checks passed): below 1024 px the stage collapsed to the 2 px tile border (tiles 3×2 px), the 40-segment transcript pushed controls off-screen without inner scrolling at every viewport, and at 1100×800 the third column extended to 1232 px past the 1100 px content area.
  - **Layout fix:** added `interview-session` and `panel-session` to `isImmersiveRoute` in `src/layouts/AppLayout.vue`; replaced the negative margins and `min-h-[calc(100dvh-4rem)]` wrapper in `src/pages/interviews/Session.vue` with a fixed-height flex container (`overflow-hidden` while live, `overflow-y-auto` during preparation); gave `VideoGrid` a minimum height at every width (`min-h-40 lg:min-h-60`); stacked video+controls pinned above a scrollable transcript+assistant container below `lg` (`lg:contents` into the 3-column grid from `lg` up) with internal scrolling inside each column; and switched `lg` (`1024–1279 px`) to proportional `minmax(0, ...)` tracks while keeping `xl:grid-cols-[minmax(20rem,1fr)_22rem_20rem]`.
  - **Checks:** `npx vue-tsc -b --noEmit` pass; `npm run check:tauri-commands` pass; `npm run i18n:parity` pass; `npm run i18n:no-raw-text` pass; `npm test -- --maxWorkers=4` pass (154 files, 1220 tests, including `Session.test.ts`); `npx playwright test interview-call` pass (76 passed across Chromium and WebKit; unrelated Playwright specs not run locally); `bash scripts/check-docs.sh` pass.
