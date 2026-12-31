# 13 Other assessed plugins, automatic results and evidence viewers

Triage: ready-for-agent
Type: task
Repos: alexandria
Part of: alexandria/docs/instructor-submissions-and-review-spec.md
Blocked by: alexandria/docs/instructor-submissions-and-review/11-queue-filters-and-bulk-release.md

Spec sections: *Solution* (Subsequent coverage), *Implementation Decisions*, *Testing Decisions*; stories 3, 6, 8, 22, 23, 24, 30, 31.

## What to build

Course review covers the bundled IRL Review upload only.

- Extend the plugin contract so an assessed plugin states its evidence, who or what assesses it, its device needs and whether a credential can follow. Show that to authors when they choose an activity.
- Bring graded plugins into the same attempt record. Distinguish an automatic result, one awaiting human judgment and a released grade wherever a learner sees a score.
- Let the author choose automatic release or staff release for automatic results. A grader failure keeps the evidence and enters the queue; it never counts as a zero.
- Support mixed grading: automatic criteria arrive filled in and labelled, and a reviewer marks the rest.
- Add phone-ready viewers for source with test output, audio and charts. Without a viewer, offer readable evidence, defer or reassign.
- Let an author offer equivalent ways to show one skill, such as a photograph when the chart editor is unavailable.
- Credential eligibility stays with exact bundled manifests and grader bytes.

Order: code editors, then Chart Maker, then Language Lab, then Music Reviews. Each ships separately. Music Reviews stays human-reviewed until it has a grader.

## Acceptance criteria

- [ ] Human, automatic, mixed and practice-only activities each complete the milestone 1 cycle.
- [ ] A forced grader failure appears in the queue with its evidence and no score.
- [ ] Previewing any plugin creates no enrollment, submission, grade or credential.
- [ ] A reviewer on a phone reads source and test output, replays audio and zooms a chart, and returns to the same position after an interruption.
- [ ] Every action works at 320–430 px and on desktop, in light and dark themes, and every new string exists in all shipped locales.
