# One player header and footer, with chat and tutor in the footer

Triage: ready-for-agent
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

- [ ] Desktop UI at 390×844 and 360×800, light and dark: persistent chrome at or under 105 px for a course and for a tutorial.
- [ ] The lesson title and the progress display each appear once in persistent chrome.
- [ ] Tapping the title opens the outline sheet; the leave control lands on the course page; every header and footer control is at least 44×44 px at 360 px.
- [ ] In a text lesson of a course with the tutor enabled (added to the fixture backend if missing), the chat and tutor entries never intersect Next, Previous or the centre action; no floating chat button on the player route; the floating chat button is still present on Home.
- [ ] On phones the element header shows no title or progress bar; the type badge and skill chips are present.
- [ ] A right-to-left locale mirrors the footer order and a landscape viewport stays within the viewport with no overlap.
- [ ] At 1280×800 and 900×700 the player is unchanged; the existing chapter-sheet test passes.
- [ ] `vue-tsc` and the desktop UI suite pass; new strings are in every locale catalog.
