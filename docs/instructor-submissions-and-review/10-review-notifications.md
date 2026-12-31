# 10 Notifications for the person who acts next

Triage: ready-for-agent
Type: task
Repos: alexandria
Part of: alexandria/docs/instructor-submissions-and-review-spec.md
Blocked by: none

Spec sections: *Solution* (Subsequent coverage), *Implementation Decisions*, *Testing Decisions*; stories 37.

## What to build

Private delivery already raises deduplicated notices for a ready submission, an assignment, an escalation, a replacement request, a requested revision and a released grade. They all use the generic kind, so they cannot be controlled or grouped separately.

- Give the existing notices their own kinds, with their own settings. Keep their triggers and duplicate handling.
- Add notices for reconsideration requests and answers, corrected grades, and learner questions as tickets 08 and 12 land.
- Remind a learner of an approaching deadline with nothing submitted. Schedule this on the learner's device and check it at unlock; no delivery triggers it.
- Group unclaimed work per course rather than per submission.
- Clear a notice when the step is done, including when another staff member or device did it and this device reconnects.
- Do not send course, learner, score or feedback text through a push provider.

## Acceptance criteria

- [ ] Every existing notice still arrives once after a duplicate delivery and after a restart, under its own kind.
- [ ] Turning one kind off leaves the others on.
- [ ] Claiming an item clears its notice for other staff once they reconnect.
- [ ] A deadline reminder appears offline, once, and not after a submission.
- [ ] A removed TA receives nothing further for that course.
- [ ] No private field appears in any push payload.
- [ ] Every action works at 320–430 px and on desktop, in light and dark themes, and every new string exists in all shipped locales.
