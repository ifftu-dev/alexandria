# Translations, right-to-left and the cross-screen sweep

Triage: ready-for-agent
Type: task
Repos: alexandria
Part of: docs/interviews-visual-pass-spec.md
Blocked by: docs/interviews-visual-pass/04-candidate-and-tutoring-calls-in-the-shell.md, docs/interviews-visual-pass/05-per-person-audio-state.md, docs/interviews-visual-pass/07-own-device-consent.md, docs/interviews-visual-pass/08-scorecard-first-review.md, docs/interviews-visual-pass/10-candidate-interviews-page.md, docs/interviews-visual-pass/11-interviewer-list.md

Spec: Implementation Decisions → Shared (strings, right-to-left, sizes and tokens); Further Notes (build order steps 5, 6 and 14); Testing Decisions → Locale checks, Desktop UI suite (right-to-left).

## What to build

The finishing pass over every interview and call-shell screen once the screens have landed.

- **Strings.** Any interview or call-shell string still hard-coded, and every enum label still printed raw, moves into the locale catalogs. The `interviews.`, `tutoring.captions.` and `nav.primary.interviews` exemptions leave the parity check (`scripts/i18n/check-parity.mjs`). All eight non-English locales are filled by the existing machine-plus-review process (`npm run i18n:translate`) and keep the unreviewed banner until a native speaker checks them. Consent wording is translated first. No label names an AI provider.
- **Right-to-left.** Logical alignment and insets throughout; drawers and sheets animate from their logical edge; back chevrons mirror.
- **Sizes and tokens.** Controls 44 pixels or more on touch layouts (48 in the phone control bar); text 12 pixels or more; colours, radii and durations from the design tokens and motion-design-spec.md (the off-token colours in the tile, level rings, speaker meters and mini window go). No zoom or pan button clusters.
- **Names.** Every icon button has an accessible name, not a `title` alone.

## Acceptance criteria

- [ ] `npm run i18n:parity` passes with the three interview exemptions removed, and `npm run i18n:no-raw-text` finds no hard-coded interview or call-shell strings.
- [ ] Desktop UI (call fixture) in the Urdu locale at 1100×800: the panel drawer enters from the logical (left) edge and the back chevron is mirrored; at 390×844 the bottom sheet and chat stay inside the viewport.
- [ ] Desktop UI, for interviewer, panelist, candidate and tutoring at 390×844: every button in the call, the lobby and the review has an accessible name and a box at least 44 pixels (48 in the phone control bar); no visible text is under 12 pixels.
- [ ] Desktop UI: every interview screen and dialog renders in dark mode with the shared checks green.
- [ ] `vue-tsc -b --noEmit`, `npm test`, `npm run build` and `npm run test:desktop-ui` pass.
