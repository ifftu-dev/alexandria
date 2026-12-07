# 03 Durable offline learner submission, frozen terms, and attempt receipts

Triage: done
Type: task
Repos: alexandria
Part of: alexandria/docs/instructor-submissions-and-review-spec.md
Blocked by: alexandria/docs/instructor-submissions-and-review/02-authoring-rubric-preview-and-publish.md

Spec sections: *Solution* (First implementation milestone), *Implementation Decisions* (Freeze the terms at start and the evidence at submit; Make receipt truthful in both directions; Use both clocks), stories 5, 12, 13, 14, 15, 16, 17, 18, 19, 30.

## What to build

A learner can see an activity's full instructions, rubric, and terms before starting, inspect their chosen file before submitting, freeze an offline submission that survives app restarts, replace an unclaimed file safely, and track truthful receipts and completion progress.

- Replace the single-shot local submission row model with durable attempt and evidence-revision persistence: stable deterministic attempt ID, frozen snapshot of course release version, element/activity version, prompt, rubric, plugin version, and effective grading terms/deadlines, client-side frozen submission timestamp (`submitted_at`), separate staff receipt timestamp (`received_at`), and locally persisted original attachment bytes stored safely outside public content discovery.
- Persist an outbound delivery queue (`saved_local` → `transferring` → `received_by_staff` → `claimed` → `revision_requested` / `recommended` → `released`) that survives process death/restart and guarantees idempotent retries never consume an extra attempt allowance.
- Support pre-claim file replacement with explicit timing warnings: replacing after the deadline warns that the original remains eligible on time while the replacement is marked late, retains both revisions under one attempt allowance, and rejects un-reopened submissions past a closed cut-off (supporting a post-claim or post-cut-off replacement request).
- Update the bundled IRL Review learner UI and host integration to show the prompt, accepted formats, rubric, effective terms, completion rule, pre-submit file preview, truthful receipt badges, attempt/revision history, and `Submitted · awaiting review` status without blocking unrelated lessons.

## Acceptance criteria

- [x] Starting and submitting an IRL Review attempt offline persists the frozen terms snapshot, rubric, original attachment bytes, and `saved_local` receipt in SQLite + local storage; reopening the database after simulated process restart restores the exact attempt and pending delivery state.
- [x] Re-submitting or retrying delivery for the same attempt ID is idempotent: one attempt row, one allowance charge, and identical frozen submission timestamp.
- [x] Replacing a file before staff claim warns if past deadline, preserves both the original on-time evidence revision and the replacement under one allowance, and blocks direct replacement after claim or closed cut-off (recording a replacement request instead).
- [x] Learner progress records `Submitted · awaiting review` when completion requires a released passing result, leaving unrelated lessons accessible and distinguishing submission from a released score.
- [x] `cargo fmt --check`, `cargo clippy -- -D warnings`, `vue-tsc -b --noEmit`, `npm run check:tauri-commands`, Rust tests, and Vitest pass.

## Verification

2026-12-06 — The offline attempt and replacement tests passed. A fresh learner saved original bytes, restarted the encrypted profile and retried under one allowance. The staff receipt arrived after reconnect. Released passing work updated learner completion.
