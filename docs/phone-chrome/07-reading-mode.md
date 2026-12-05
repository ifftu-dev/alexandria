# Reading mode in text lessons

Triage: ready-for-agent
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

- [ ] Vitest: the state rule, one case per condition above.
- [ ] Desktop UI at 390×844 and 360×800, light and dark: in a text lesson, after scrolling down, the header and footer are off screen and persistent chrome is at or under 4 px; they return after a scroll up, a tap on the text, Tab into the footer, and reaching the end; they are shown on entering the next lesson.
- [ ] They never hide in a quiz, video or plugin lesson, or at 1280×800.
- [ ] With a course note field focused, scrolling does not hide them.
- [ ] While hidden, their controls are still found by role and reached by Tab; the rail has an accessible name and activating it shows the bars.
- [ ] Under Reduced and Off, showing and hiding runs no animation (prior art: the motion tests).
- [ ] A landscape viewport behaves the same.
- [ ] `vue-tsc`, Vitest, the motion literal-duration tests and the desktop UI suite pass; new strings are in every locale catalog.
