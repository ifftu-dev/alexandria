# 14 Accessible authoring and publication review

Triage: ready-for-agent
Type: task
Repos: alexandria
Part of: alexandria/docs/instructor-submissions-and-review-spec.md
Blocked by: none

Spec sections: *Solution* (Subsequent coverage), *Implementation Decisions*, *Testing Decisions*; stories 1, 2, 9, 10, 11, 19.

## What to build

Publication blocks on missing elements, unbound plugins and unfinished IRL previews. It does not check accessibility or show who a change affects.

- Require captions or an equivalent text lesson for spoken material the author marks essential. Require a description or a decorative mark for each informative image.
- List findings before publishing. Each opens the affected item and returns to the same place in the list. Separate what blocks publishing from what the author may judge.
- Show which enrolled learners a new release reaches, and which active attempts keep their original terms.
- Provide tap and keyboard controls for reordering lessons and blocks.
- Confirm that a tutorial can hold a reviewed activity, and that a learner can continue to lessons whose prerequisites they meet while a review is pending. Add whichever is missing.

## Acceptance criteria

- [ ] An author fixes every finding on a phone without losing their place.
- [ ] A caption fix reaches enrolled learners; a rubric change leaves an active attempt on its frozen rubric.
- [ ] Reordering works by tap and by keyboard, with the new position announced.
- [ ] A learner awaiting review opens the next unrelated lesson.
- [ ] Every action works at 320–430 px and on desktop, in light and dark themes, and every new string exists in all shipped locales.
