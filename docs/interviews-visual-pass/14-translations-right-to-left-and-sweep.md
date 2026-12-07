# Translations, right-to-left and the cross-screen sweep

Triage: done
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

- [x] `npm run i18n:parity` passes with the three interview exemptions removed, and `npm run i18n:no-raw-text` finds no hard-coded interview or call-shell strings.
- [x] Desktop UI (call fixture) in the Urdu locale at 1100×800: the panel drawer enters from the logical (left) edge and the back chevron is mirrored; at 390×844 the bottom sheet and chat stay inside the viewport.
- [x] Desktop UI, for interviewer, panelist, candidate and tutoring at 390×844: every button in the call, the lobby and the review has an accessible name and a box at least 44 pixels (48 in the phone control bar); no visible text is under 12 pixels.
- [x] Desktop UI: every interview screen and dialog renders in dark mode with the shared checks green.
- [x] `vue-tsc -b --noEmit`, `npm test`, `npm run build` and `npm run test:desktop-ui` pass.

## Notes

- 2026-12-06 — All eight non-English catalogs contain the 422 interview strings, nine caption strings and navigation label. The parity diff removes exactly the three named exemptions. Checked the catalog values as well as their keys: the remaining English matches in Urdu, Chinese, Hindi, Bengali, Marathi and Telugu are the product name with its state placeholder. Bengali, Hindi, Marathi and Telugu also translate the tutoring call’s ended and not-joined messages. Source hashes cover these strings for subsequent incremental translation runs.
- The configured translator could not start because its optional SDK and provider key were unavailable. The missing drafts were written locally, including separate explanations of caption retention in tutoring and interviews. Native-speaker review is pending in all eight locales. The existing banner stays enabled.
- Before completion, parity reported 1,620 missing entries across four locales. The new sweep also caught dialog measurements taken while the preceding scrim was leaving. It now waits for the previous backdrop to unmount, and checks the settled dialog with the shared pixel-contrast assertions.
- Chromium and WebKit exercised the four call roles, three interview lobbies, both review modes, phone controls and dialog targets, mini windows, Urdu panel motion and mirrored navigation. The iOS sound pickers and tutoring invite dialogs used the fake room and device lists. The call fixture recorded no media or room-start requests during the new call audits.
- Implementation: `233d3b4b` (catalogs, controls, RTL and screen sweep), `df436abc` (integration update), `76321be6` (incremental translation hashes and tutoring copy), `f0db709a` (sound and invite dialog coverage).
- Verification on the integrated code: `npx vue-tsc -b --noEmit`, `npm run build`, `npm run check:tauri-commands`, `npm run i18n:parity` (4,589 source keys), `npm run i18n:no-raw-text` (236 components) and `bash scripts/check-docs.sh` passed. The final unmodified `npm test` command passed all 1,272 tests in 158 files.
- `CI=1 DESKTOP_UI_PORT=65021 npm run test:desktop-ui -- --workers=4` exited successfully: 1,322 passed on their first attempt, six passed on retry (activity log, candidate list, and four SCORM cases), and six were skipped. After adding the platform sound pickers and tutoring invites, the final `interview-sweep` spec passed all 36 Chromium and WebKit cases on port 57142 without retries.
