# The call shell on phones: bottom sheet, pinned bar and no app chrome

Triage: done
Type: task
Repos: alexandria
Part of: docs/interviews-visual-pass-spec.md
Blocked by: docs/interviews-visual-pass/02-call-shell-interviewer-and-panel.md

Spec: Implementation Decisions → Call shell (panel host on a phone and in landscape, the phone control bar, app shell around a call); Testing Decisions → Desktop UI suite.

## What to build

- **Bottom sheet.** Below 1024 pixels in portrait the panel host is a bottom sheet with three rests: a peek showing the Guide's current criterion with previous and next, half height (tabs), and full height (typing). It replaces ticket 02's stacked fallback. With the on-screen keyboard up the sheet goes to full height and the notes or chat field follows the visual viewport (reuse `keyboardViewport`). Sheets animate from their logical edge.
- **Phone control bar.** Pinned above the bottom inset, five 48-pixel controls taken from the role-to-panels rule (interviewer: Microphone, Camera, Guide, Chat, End); the rest move to More. Share is not offered.
- **Landscape phones and tablets.** A 60/40 split of stage and side panel.
- **App shell around a call.** On phones the app top bar and tab bar are hidden on the lobby and call routes (`interview-session`, `panel-session`, `interview-room`, `interview-call`, `tutoring-session`), and the call owns the safe-area insets once. Use the same full-screen-route rule as phone-chrome-spec.md; if that rule has already landed, extend it rather than adding a second one.
- New strings into the English catalogs; targets 48 pixels in the bar and 44 elsewhere.

## Acceptance criteria

- [x] Desktop UI (call fixture), interviewer and panel seat, light and dark, at 390×844 and 360×800: the panel is a bottom sheet; its peek shows the current criterion with previous and next; half and full rests can be reached by keyboard and by pointer; the stage keeps non-zero height at the peek and half rests.
- [x] Same sizes: the control bar holds exactly the five controls the rule gives, each at least 48 pixels, its box inside the viewport and above the bottom inset; More holds the rest; no Share control.
- [x] Same sizes: no app top bar and no tab bar on the call route or the lobby route; the page has one safe-area allowance, not two (the stage starts at the top inset).
- [x] With a simulated visual-viewport shrink (the keyboard), the sheet is at full height and the focused field's box lies inside the visual viewport.
- [x] At a landscape phone size (844×390) the stage and panel sit side by side at roughly 60/40.
- [x] Ticket 02's desktop checks still pass at 1100×800 and 1440×900.
- [x] `vue-tsc -b --noEmit`, `npm test` and `npm run test:desktop-ui` pass.

## Notes

2026-12-05: built and verified.

- Built: below 1024 pixels in portrait the panel host is a bottom sheet with peek, half and full rests (`CallShell.vue`). The handle steps the rests by click or drag and by Up, Down, Home and End. The peek shows the Guide's current criterion with previous and next. With the keyboard up (`html.keyboard-open` from `keyboardViewport`) the sheet goes to full height. The phone control bar uses the role rule's five controls at 48 pixels (`LiveSessionControls` `compact`); Captions moves to More and Share is not offered. Landscape phones and tablets get a 3fr/2fr split. On phones, `isFullScreenTaskRoute` (`src/layouts/shellRoutes.ts`) hides the top bar, tab bar, bottom bar and global chat on `interview-session`, `panel-session`, `interview-room`, `interview-call` and `tutoring-session`, and the shell pads all four safe-area insets once. The tutoring call screen no longer adds its own inset or `100dvh` height. `installKeyboardViewport` now runs on every mobile platform, not only iOS.
- Deviation: phone-chrome-spec's full-screen-route rule (same file and function name, on `feat/phone-chrome`) has not reached this integration branch yet, so this ticket adds the rule in the same shape. Whoever merges the two must combine both sets of routes (phone-chrome adds `learn`; this ticket adds `interview-room`) and keep a single safe-area allowance.
- Settled the ticket 02 check "the narrow Guide drawer leaves all control-bar buttons reachable". The drawer's entry motion made it flaky in Chromium (1 failure in 3), so it now waits for the motion to finish (20 of 20 passed afterwards).
- Evidence: `tests/desktop-ui/interview-phone.spec.ts` covers both seats in light and dark at 390×844 and 360×800 (sheet rests, peek, controls, More, no Share, no app chrome on the lobby and call routes, one top inset), plus the keyboard shrink for Chat and Notes, 844×390 in left-to-right and right-to-left, and the Urdu drawer edge. `interview-call.spec.ts` passes at 1100×800 and 1440×900. Full `npx playwright test`: 1046 passed, 4 skipped. `npx vue-tsc -b --noEmit`, `npx vitest run` (1241 passed), `npm run check:tauri-commands`, `npm run i18n:parity`, `npm run i18n:no-raw-text` and `scripts/check-docs.sh` all pass. No Rust changed. No new strings.
- Commits: d4f9e16f (shell, bar, chrome, sheet), 08be2d1b (peek icons, drawer check settle).
