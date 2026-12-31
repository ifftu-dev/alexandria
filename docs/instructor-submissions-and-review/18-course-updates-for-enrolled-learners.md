# 18 Course updates for enrolled learners

Triage: ready-for-agent
Type: task
Repos: alexandria
Part of: alexandria/docs/instructor-submissions-and-review-spec.md
Blocked by: none

Spec sections: *Solution* (Subsequent coverage), *Implementation Decisions*, *Testing Decisions*; stories 9.

## What to build

An enrollment is pinned to one published version. Nothing lets an enrolled learner move to a corrected one.

- Before publishing, show the author what changed and which enrolled learners can take the update.
- Offer the update to enrolled learners. Let them read what changed and accept it; never move them silently.
- Keep progress on unchanged activities. An attempt already started keeps its original prompt, rubric and grader.
- Mark an activity whose assessment changed materially as new, and say whether earlier completion still counts.

## Acceptance criteria

- [ ] A caption fix reaches a learner who accepts it, with progress unchanged.
- [ ] A rubric change leaves an active attempt on its frozen rubric, and a later attempt uses the new one.
- [ ] A learner who declines keeps a working course.
- [ ] The author's preview matches what learners are offered.
- [ ] Every action works at 320–430 px and on desktop, in light and dark themes, and every new string exists in all shipped locales.
