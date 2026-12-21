# Locally managed child profiles, shared-tablet boundary, and guided handover

Status: implemented
Updated: 2026-12-06
Triage: done
Repos: alexandria
Part of: ../guardian-family-learning-spec.md
Blocked by: 01-per-recipient-guardian-protocol.md

## Work

Allow an adult to create a fresh locally managed notebook for a young child on a shared device without claiming any existing profile, enforce the shared-tablet boundary between guardian and learner views, and provide an explicit guided handover when the child takes control of their profile.

- Extend `ProfileSummary` (`crates/alexandria-local/src/profile/index.rs`) with additive `#[serde(default)]` fields (`management_mode`: `self_managed` | `adult_managed`, `unlock_mode`: `password` | `age_appropriate_pin` | `adult_assisted`) while keeping `INDEX_VERSION = 2` backwards-compatible.
- Add `create_local_child_profile` Tauri command and UI flow allowing an adult to create a new locally managed child notebook for offline kitchen-table learning before device pairing:
  - Always creates a brand-new isolated profile UUID and identity; never searches, matches, or claims an existing profile by name, birthdate, invite code, or device possession.
  - Preserves minor activation rules for features that require a guardian link (remote AI, network sharing, etc.), while permitting local offline family activities immediately.
- Enforce the shared-tablet boundary in routes and UI: `/guardian` opens only the adult's received information and never enters a learner-managed notebook directly; entering a learner-managed notebook goes through `ProfileSelect.vue` and the learner's own unlock.
- Build the guided **Profile Handover** flow (`ProfileHandover.vue` + `complete_profile_handover` command) to transition an adult-managed profile to `self_managed`:
  - Uses the child's actual current settings to practise identifying who sees a completed assessment, keeping a drawing private, and pausing a link, supporting listening (read-aloud), pointing, and reading.
  - Lets the learner choose their own unlock method and review (keep or pause) each linked adult.
  - Keeps the independent safety help route directly reachable before completing handover.
- Update all 9 locale catalogs, `profile-command-policy.json` (if any pre-unlock command is added), `tauri-commands.ts`, and `i18n/keys.d.ts`.

## Tests

- Rust unit tests verifying `ProfileSummary` backward compatibility at `INDEX_VERSION = 2`, non-claiming local child profile creation, minor activation preservation for guarded network/AI features, and `complete_profile_handover` state transitions + link review.
- Vitest tests for `ProfileSelect` shared-tablet boundary, accurate privacy-copy gating (`adult_managed` vs `self_managed`), and guided handover walkthrough including pre-handover independent help access.

## Notes

2026-12-06 — Integrated local child creation and handover in `6d014dcf`. The implementer reported 48 focused and 170 broader Rust tests, 724 Vitest tests, strict type checking and Clippy passing at that commit. Rust tests cover fresh identities for same-name children, their appearance in the offline planner before pairing, activation gates, link review, and reopening the existing vault with the new credential. The integration checkout also passed 24 focused frontend tests for the picker, router, handover and profile lifecycle.

At integration `533d017f`, a learner awaiting activation followed **Get independent help** from the first handover step to the registered help page without supplying an adult credential or completing handover. With no eligible recipient, the page offered the outside child helpline directory before asking for any words. Chromium and WebKit exercised the production pages and router at 390 px and 1200 px with fixture profile data and a recorded directory-open command. The paired guardian and learner walkthrough remains in the parent spec.
