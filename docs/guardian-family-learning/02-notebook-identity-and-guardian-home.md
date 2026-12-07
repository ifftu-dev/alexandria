# Illustrated child notebooks, identity colours, guardian home, and evidence-grounded summaries

Status: implemented
Updated: 2026-12-06
Triage: done
Repos: alexandria
Part of: ../guardian-family-learning-spec.md
Blocked by: 01-per-recipient-guardian-protocol.md

## Work

Make the guardian view open on each child's illustrated notebook with consistent child identity across screens and history, honest offline freshness, automatic updates without manual sync controls, and evidence-grounded learning summaries and recommendations.

- Register settings in `src-tauri/src/settings/registry.rs`: `guardian.start_screen` (`"notebooks"` | `"planner"`, `Scope::Sync`, default `"notebooks"`) and `guardian.high_contrast` (`bool`, `Scope::Device`, default `false`). Apply local high-contrast styling via `:root[data-contrast="high"]` without affecting other devices.
- Add backend commands, domain types, and composable support for child notebook identity (chosen cover artwork preset or custom image, colour, chart pattern `solid` | `striped` | `dotted`, cover prompt/story) so cover and colour changes carry across the child's current notebook and earlier work. Two children may choose the same colour and remain distinguishable via name, artwork, chart pattern, and local high-contrast mode. Keep identity colours independent of performance or warning states.
- Update `/guardian` (`Children.vue`) to open on illustrated child notebooks by default (or Week Planner when the homeschooling adult opts in via `guardian.start_screen`). Surface a received help request addressed to this guardian first; otherwise show a concrete recent shared item and last update timestamp when offline. Remove manual "Sync now" controls as the primary flow (authorised updates arrive automatically) and never show missed-work warnings from offline silence.
- Update `/guardian/child/:linkId` (`ChildDetail.vue`) with the child's identity header, colour-coded visual data with chart patterns, and an evidence-grounded learning summary plus paired child learning activity and short guardian guide. Ground every claim strictly in information visible to this recipient (for example, a bare `3 of 5` score reports only that score without inferring weak concepts; specific demonstrated/missed fraction evidence supports a matching paper-strip activity), with a direct action to open the supporting evidence.
- Add the `/guardian` destination to `MobileTabBar.vue` for parent accounts.
- Update all 9 locale catalogs (`src/locales/*/guardian.json` and `common.json` as needed), run `i18n:keys`, `i18n:parity`, `i18n:no-raw-text`, and `generate:tauri-commands`.

## Tests

- Rust unit tests for child identity persistence, settings registry keys, and evidence-grounded summary/recommendation builder (verifying bare score stays factual and private/other-adult data never influences recommendations).
- Vitest tests for `useGuardian` / guardian views covering notebooks-first default vs planner opt-in, help-request priority, offline freshness without missed-work warnings, same-colour child distinction with patterns/high contrast, and motion/progress CSS guards.

## Notes

2026-12-06 — Closed after the guardian home and child detail landed alongside the family planner. The implementation passed 91 guardian Rust unit tests, five guardian end-to-end tests, 729 Vitest tests, and 14 Chromium and WebKit checks. The production build, Clippy, i18n and Tauri command checks passed.

Integration verification covered migration 42 on fresh and upgraded databases. An existing notebook kept its cover and gained nullable image and revision fields. Five guardian view tests passed, including a cell-by-cell comparison of the learner’s drawing preview with the adult’s received evidence. The planner tab and saved start preference passed in Chromium and WebKit at 390 px and 1200 px.
