# 13 Automatic and mixed results in course review

Triage: ready-for-agent
Type: task
Repos: alexandria
Part of: alexandria/docs/instructor-submissions-and-review-spec.md
Blocked by: none

Spec sections: *Solution* (Subsequent coverage), *Implementation Decisions*, *Testing Decisions*; stories 3, 8, 24, 30, 31.

## What to build

Course review covers the bundled IRL Review upload only. The composer already shows each plugin's evidence, evaluator, devices and credential eligibility; reuse that.

- Bring graded plugins into the same attempt record. Distinguish an automatic result, one awaiting human judgment and a released grade wherever a learner sees a score.
- Let the author choose automatic release or staff release for automatic results.
- A grader failure keeps the evidence and enters the queue. It never counts as a zero.
- Support mixed grading: automatic criteria arrive filled in and labelled, and a reviewer marks the rest.
- Start with the code editors. Add Chart Maker and Language Lab as separate changes. Music Reviews stays human-reviewed until it has a grader.
- Credential eligibility stays with exact bundled manifests and grader bytes.

## Acceptance criteria

- [ ] Human, automatic and mixed activities each complete submission, result and release.
- [ ] A practice-only activity records practice and creates no submission, grade or credential.
- [ ] A forced grader failure appears in the queue with its evidence and no score.
- [ ] Previewing any plugin creates no enrollment, submission, grade or credential.
- [ ] Every action works at 320–430 px and on desktop, in light and dark themes, and every new string exists in all shipped locales.
