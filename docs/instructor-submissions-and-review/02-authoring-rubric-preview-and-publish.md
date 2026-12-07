# 02 IRL Review authoring, rubric terms, isolated dual preview, and truthful publication

Triage: done
Type: task
Repos: alexandria
Part of: alexandria/docs/instructor-submissions-and-review-spec.md
Blocked by: none

Spec sections: *Solution* (First implementation milestone), *Implementation Decisions* (Freeze the terms at start and the evidence at submit; Keep the universal plugin contract small), stories 1, 2, 3, 4, 5, 7, 8.

## What to build

An author can configure a bundled IRL Review activity in either a course or a single-chapter tutorial, preview both the learner and reviewer sides without production side effects, and publish it so a fresh learner profile receives the exact prompt, rubric, and terms.

- Define the shared IRL Review activity configuration schema (prompt, accepted formats/file limits, named rubric criteria with levels/descriptions, completion rule `submission` vs `released_passing`, optional due date, cut-off date, and attempt limit) in both Rust domain types and TypeScript types, along with plugin capability metadata (expected evidence, evaluator kind, device support, credential eligibility) shown when choosing a plugin.
- Fix the authoring-to-publication handoff so IRL Review configuration saved in the composer is serialized into the published course document and fetched intact by `PluginHost` on a fresh learner profile (closing the `plugin_config_cid` publish drop).
- Add an isolated dual preview flow in the composer: the author tries the activity as a learner (attaching a sample file and submitting in-memory) and immediately opens the resulting evidence as a reviewer, creating zero enrollments, production submissions, grades, or credentials.
- Track preview verification per assessment configuration hash (prompt, accepted formats, rubric, grading rules) and require repeating the preview whenever those fields change before publishing.

## Acceptance criteria

- [x] Configuring IRL Review in a course or single-chapter tutorial saves prompt, accepted formats, rubric criteria/levels, completion rule, and optional due date/cut-off/attempt limit, and publishing delivers those exact values to a separate fresh learner profile.
- [x] Plugin picker displays expected evidence, evaluator (human review), device support, and credential eligibility for IRL Review.
- [x] Running learner-then-reviewer preview lets the author submit a sample and inspect the reviewer view while leaving enrollments, production submissions, scores, and credentials completely unchanged.
- [x] Changing the prompt, accepted formats, rubric, or completion rule invalidates the preview check until re-verified.
- [x] `cargo fmt --check`, `cargo clippy -- -D warnings`, `vue-tsc -b --noEmit`, `npm run check:tauri-commands`, and Vitest / Rust tests pass.

## Verification

2026-12-06 — The course and single-chapter tutorial publication tests passed. Dual preview verified the sample without production records. A fresh profile received the published terms. Republishing a changed rubric preserved an active attempt and gave a new enrollment the updated rubric.
