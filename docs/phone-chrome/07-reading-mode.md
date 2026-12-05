# Reading mode in text lessons

Triage: done
Type: task
Repos: alexandria
Part of: docs/phone-chrome-spec.md
Blocked by: docs/phone-chrome/04-lesson-url-and-system-back.md

Spec: Reading mode (stage 2); Height budget (stage 2 column); Testing Decisions → Desktop UI suite, Vitest.

## What to build

- The owner approved the stage 2 mocks during planning. Build to the spec; in the ticket Notes, include light and dark phone screenshots.
- A pure state rule, in a composable: given the lesson type, phone width, scroll direction and distance past a small threshold, focus inside the bars, a focused text field or open keyboard, the end of the lesson, and lesson entry, are the player's header and footer shown.
- Applies to text lessons on phones only. Video, quiz, plugin and package lessons, and assessments keep static chrome.
- One scroll listener on the lesson's own scroller, throttled to animation frames; no CSS scroll timelines.
- The bars hide after scrolling down past the threshold and return on any scroll up, on a tap in the reading area that is not on a link, a control or a text selection, at the end of the lesson, whenever focus moves into them, and on entry to every lesson. They stay shown while a text field has focus or the keyboard is open.
- Hiding is a transform: the bars stay in the accessibility tree and the tab order.
- A 4 px progress rail stays at the top. It is focusable and labelled as the way to show the controls.
- Transitions use the motion tokens and snap under Reduced and Off.

## Acceptance criteria

- [x] Vitest: the state rule, one case per condition above.
- [x] Desktop UI at 390×844 and 360×800, light and dark: in a text lesson, after scrolling down, the header and footer are off screen and persistent chrome is at or under 4 px; they return after a scroll up, a tap on the text, Tab into the footer, and reaching the end; they are shown on entering the next lesson.
- [x] They never hide in a quiz, video or plugin lesson, or at 1280×800.
- [x] With a course note field focused, scrolling does not hide them.
- [x] While hidden, their controls are still found by role and reached by Tab; the rail has an accessible name and activating it shows the bars.
- [x] Under Reduced and Off, showing and hiding runs no animation (prior art: the motion tests).
- [x] A landscape viewport behaves the same.
- [x] `vue-tsc`, Vitest, the motion literal-duration tests and the desktop UI suite pass; new strings are in every locale catalog.

## Notes

### 2026-12-06

- `0ade9495` adds `readingChromeShown` in `src/composables/useReadingMode.ts`. It decides whether the bars show from the lesson type, phone width, scroll direction and travel past a 24 px threshold, focus moving into the bars, a focused text field or open keyboard, the end of the lesson, a tap, and lesson entry. Its 17 Vitest cases cover one condition each. Each case failed before the rule existed.
- `4573aa6d` builds reading mode for phone text lessons in `Player.vue`. The header and footer overlay the lesson and hide by transform. The lesson pads its top and bottom by their measured heights. One listener on the lesson's scroller, throttled to animation frames, drives the scroll state. Taps, focus and lesson entry also show the bars. A 4 px course-progress rail is the first tab stop while the bars are hidden. It is labelled "Show lesson controls" in all nine catalogs (`learn.player.showControls`). Video, quiz, plugin, package and assessment lessons keep the earlier in-flow layout, as do widths of 768 px and up. The first browser test failed at 390 and 360 px before this commit, because no bar could be measured.
- `19c6ed1f` absorbs any scroll that comes before a tap, focus or lesson entry. A fresh 24 px scroll down is then needed to hide the bars again. Without this, a tap that landed mid-scroll hid them again at once, which the landscape test caught in Chromium. `f46d4cb2` gives both bars a solid card background, since they now cover text.
- Test fixture: each of the three sorting readings now runs several screens and ends with a link. An unlisted `course-mixed` course holds a quiz lesson and a plugin lesson. `openShell` takes `motion`, which stores `ui.motion` and starts motion. Because the bars now overlay text lessons, `phone-player.spec.ts` measures them with the new `playerChrome` helper. It no longer infers their size from the scroller's box. The asserted sizes (56, 49, at most 105) are unchanged.
- Deviation: the player has no course note field on phones. Notes are saved from chat, and `CourseNotesSection` only lists them. The text-field case uses the lesson feedback comment instead. It also covers an open keyboard on its own (`html.keyboard-open`).
- `tests/desktop-ui/reading-mode.spec.ts` has 20 cases in each of Chromium and WebKit, at 390×844 and 360×800, light and dark, plus 740×360 landscape. They cover hiding to the 4 px rail, and the return on scroll up, a tap on the text, Tab into the footer (the lesson does not move), the end of the lesson and the next lesson. They also check the quiz, video and plugin lessons, 1280×800, the feedback field and keyboard, controls found by role and reached by Tab while hidden, the rail's name and action, and motion. Under System motion the bars run transitions; under Reduced and Off they run none. Three repeats of all 84 runs passed.
- Checks: `npx vue-tsc -b --noEmit`, `npm run check:tauri-commands`, `npm run i18n:parity`, `npm run i18n:no-raw-text` and `bash scripts/check-docs.sh` passed. `npm test -- --maxWorkers=2 --testTimeout=30000 --hookTimeout=30000` passed 1,237 tests, including the motion literal-duration and progress-marker guards. I ran the full desktop UI suite with `DESKTOP_UI_PORT=5717 npm run test:desktop-ui -- --workers=3 --timeout=90000 --retries=1`. Of 1,014 cases, 1,002 passed and 4 were skipped. Six WebKit `phone-top-bar` cases failed within the same three seconds with `page.goto: The network connection was lost`, which is a dev-server reload. The two performance cases did not run, because the project they depend on had failures. On a rerun, `phone-top-bar` passed 15/15 in WebKit, and `--project=performance --no-deps` passed 2/2.
- Still open for the stage 2 device pass: the keyboard with reading mode, and the rail under real top insets on a notched iPhone and an Android phone.

![Light, bars shown](screenshots/reading-shown-390-light.png)
![Light, reading with the rail](screenshots/reading-hidden-390-light.png)
![Dark, bars shown](screenshots/reading-shown-390-dark.png)
![Dark, reading with the rail](screenshots/reading-hidden-390-dark.png)
