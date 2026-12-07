# Every dialog stands off the page

Triage: done
Type: task
Repos: alexandria
Part of: docs/interviews-visual-pass-spec.md

Spec: Implementation Decisions → Shared (dialog elevation); Further Notes (build order step 10, elevation half); Testing Decisions → Desktop UI suite (the shared dialog's shadow, border and scrim).

## What to build

- The shared modal (`components/ui/AppModal.vue`) and its tokens in `src/assets/css/main.css` change once: an overlay-level shadow, a visible border and a stronger scrim, each tuned separately for dark mode. Every dialog in the app inherits it; no per-dialog overrides.
- Moving the candidate call's hand-built dialogs onto the shared modal is ticket 04; this ticket touches only the shared modal and its tokens, so it runs in parallel with everything else.
- Motion stays as motion-design-spec.md sets it.

## Acceptance criteria

- [x] Desktop UI, Chromium and WebKit, light and dark: extend the existing dialog checks (`controls.spec.ts`, `confirm-dialog.spec.ts` and the scrim, blur and margin check) so an open dialog has a non-empty box shadow, a border visibly distinct from both the card and the dimmed page (measured from rendered pixels, as the contrast checks do), and a scrim darker than today's.
- [x] The existing focus, Escape, nested-dialog and long-dialog checks stay green.
- [x] `vue-tsc -b --noEmit`, `npm test` (including `AppModal.motion.test.ts`) and `npm run test:desktop-ui` pass.

## Notes

- 2026-12-05: implemented in `8f83ae4a`.
  - **Tokens and modal:** moved dialog elevation into theme tokens in `src/assets/css/main.css` (`--modal-scrim`, `--modal-border`, `--shadow-overlay`, tuned separately for `:root` and `.dark`) and wired `src/components/ui/AppModal.vue` to use them without per-dialog overrides or motion changes. Light scrim darkened from 62% to 70% (`rgb(8 12 22 / 70%)`), dark scrim from 72% to 80% (`rgb(0 0 0 / 80%)`), light border lifted from 14% to 18% foreground mix, and overlay shadow tokens carry a wide 80 px blur layer in both themes.
  - **Desktop UI pixel checks:** added `tests/desktop-ui/dialogElevation.ts` (`expectDialogStandsOff`) and extended `controls.spec.ts`, `confirm-dialog.spec.ts` (phone 390×844 and desktop 1280×800) and `personal-atlas.spec.ts` across light and dark in Chromium and WebKit. Verified red before green against the previous scrim show-through and light border contrast; now asserts backdrop blur, lower scrim show-through (< 0.40 light / < 0.26 dark), overlay shadow blur (≥ 24 px), and rendered border pixel contrast (≥ 2:1 vs card, ≥ 3:1 vs dimmed page).
  - **Checks:** `npx vue-tsc -b --noEmit` pass; `npm run check:tauri-commands` pass; `npm run i18n:parity` pass; `npm run i18n:no-raw-text` pass; `npm test` pass (154 files, 1220 tests, including `AppModal.motion.test.ts`); `npx playwright test controls confirm-dialog personal-atlas` pass (72 passed, 2 WebKit touch-gesture tests skipped across Chromium and WebKit; unrelated SCORM/cmi5 Playwright specs not run locally); `bash scripts/check-docs.sh` pass.
