# 12 Learner questions and proposed lesson edits

Triage: ready-for-agent
Type: task
Repos: alexandria
Part of: alexandria/docs/instructor-submissions-and-review-spec.md
Blocked by: alexandria/docs/instructor-submissions-and-review/10-review-notifications.md

Spec sections: *Solution* (Subsequent coverage), *Implementation Decisions*, *Testing Decisions*; stories 32, 34, 35.

## What to build

- Let an enrolled learner ask staff a private question from a lesson or an attempt. Keep the place it was asked and the course version with it.
- Show open questions in the staff queue with an owner and wait time. Staff can claim, answer, or pass one to the author.
- Let a TA propose replacement wording for a lesson block, linked to the questions that prompted it.
- Let the author compare, edit, accept or decline with a reason. Accepting changes the draft only; publishing remains a separate step.
- When the block changed after the proposal was written, show both and ask the author to choose.
- Use the private review delivery. Questions never appear in public discussions.

## Acceptance criteria

- [ ] A question asked offline reaches staff once and its answer returns to the same place in the lesson.
- [ ] An accepted proposal appears in the draft while the published release is unchanged.
- [ ] A stale proposal cannot silently overwrite newer wording.
- [ ] A TA cannot edit the draft directly through a proposal.
- [ ] Every action works at 320–430 px and on desktop, in light and dark themes, and every new string exists in all shipped locales.
