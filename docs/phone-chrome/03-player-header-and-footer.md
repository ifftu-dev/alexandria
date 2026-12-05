# One player header and footer, with chat and tutor in the footer

Triage: done
Type: task
Repos: alexandria
Part of: docs/phone-chrome-spec.md
Blocked by: docs/phone-chrome/01-full-screen-task-routes.md

Spec: Lesson player (header, footer, floating buttons); Height budget (lesson player rows); Testing Decisions → Desktop UI suite.

## What to build

- The owner approved the stage 1 mocks during planning. Build to the spec; in the ticket Notes, include light and dark phone screenshots of the footer at 360 px holding chat, tutor and Feedback (spec Further Notes).
- At phone width `Player.vue` has one header, 56 px: leave to the course page (a 44 px target in place of today's 24×24 button), the lesson title (opens the outline sheet), and a single progress display. One footer, 49 px: Previous, the centre action, Next or Finish. Course progress is shown once, in the header; the lesson title once.
- The element header's duplicate title and progress bar go on phones; the type badge and skill chips stay in the scrolling content.
- Nothing floats over the player. `GlobalChatHost` shows no floating button on the player route; the footer gets a chat button that opens the same chat sheet. Where a course enables the tutor, `LearnerTutor`'s floating entry becomes a footer button too. If the row cannot hold 44 px targets at 360 px, Feedback moves into the outline sheet first.
- The tablet and desktop player layouts do not change.

## Acceptance criteria

- [x] Desktop UI at 390×844 and 360×800, light and dark: persistent chrome at or under 105 px for a course and for a tutorial.
- [x] The lesson title and the progress display each appear once in persistent chrome.
- [x] Tapping the title opens the outline sheet; the leave control lands on the course page; every header and footer control is at least 44×44 px at 360 px.
- [x] In a text lesson of a course with the tutor enabled (added to the fixture backend if missing), the chat and tutor entries never intersect Next, Previous or the centre action; no floating chat button on the player route; the floating chat button is still present on Home.
- [x] On phones the element header shows no title or progress bar; the type badge and skill chips are present.
- [x] A right-to-left locale mirrors the footer order and a landscape viewport stays within the viewport with no overlap.
- [x] At 1280×800 and 900×700 the player is unchanged; the existing chapter-sheet test passes.
- [x] `vue-tsc` and the desktop UI suite pass; new strings are in every locale catalog.

## Notes

### 2026-12-05

- Implemented in `ac85a1eb`. Courses and tutorials use a 56 px header and a 49 px footer on phones. The header title opens the outline. Back opens the course overview, including for tutorials, whose ordinary catalog entry still goes straight to playback.
- At 360 px, Previous, Feedback, Mark complete, Chat, Lesson tutor and Next all fit in the footer. Each target measures at least 44 × 44 px. Chat and the course tutor open their existing panels. Urdu mirrors the actions in both portrait and landscape.
- The initial browser tests measured a 24 px Back target, an 89 px bottom band with the tutor enabled and a missing tutorial header. The phone player and chapter-sheet tests subsequently passed in Chromium and WebKit across both themes and the ticket's phone and desktop sizes. The fixture now verifies the active theme after the shell mounts.
- `d10f90e5` gives the controls fixture the shell's in-flow tab bar arrangement. Its compact navigation and modal backdrop test passes in Chromium and WebKit.
- The full desktop suite exited successfully with `npm run test:desktop-ui -- --workers=3 --timeout=90000 --max-failures=1 --retries=1 --output=node_modules/.phone-suite-results`. Of 932 cases, 921 passed first time, seven Chromium package cases passed on retry, and four were skipped. All 32 player and chapter-sheet cases passed on their first attempt in this run.
- `npm test -- --maxWorkers=2 --testTimeout=30000 --hookTimeout=30000` passed all 1,220 tests. In an earlier run with the default five-second timeout, nine tests in three unrelated suites timed out.
- `npx vue-tsc -b --noEmit`, `npm run check:tauri-commands`, `npm run i18n:parity`, `npm run i18n:no-raw-text` and `bash scripts/check-docs.sh` passed. All user-facing labels reuse existing locale keys.

![Light theme, all six lesson actions at 360 px](screenshots/player-footer-360-light.png)

![Dark theme, all six lesson actions at 360 px](screenshots/player-footer-360-dark.png)
