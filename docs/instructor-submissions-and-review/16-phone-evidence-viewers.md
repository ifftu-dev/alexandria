# 16 Phone viewers for code, audio and charts

Triage: ready-for-agent
Type: task
Repos: alexandria
Part of: alexandria/docs/instructor-submissions-and-review-spec.md
Blocked by: alexandria/docs/instructor-submissions-and-review/13-automatic-and-mixed-results.md

Spec sections: *Solution* (Subsequent coverage), *Implementation Decisions*, *Testing Decisions*; stories 22, 23, 24.

## What to build

- Add viewers for source with test output, audio, and charts. Each ships as its own change.
- Restore the evidence position, criterion and draft after an interruption, as the image viewer does.
- Without a viewer, offer readable evidence, defer or reassign.

## Acceptance criteria

- [ ] A reviewer on a phone reads source and test output, replays audio and zooms a chart.
- [ ] After the app is closed mid-review, each viewer reopens at the same position.
- [ ] An attempt without a viewer can be deferred or reassigned without a grade.
- [ ] Every action works at 320–430 px and on desktop, in light and dark themes, and every new string exists in all shipped locales.
