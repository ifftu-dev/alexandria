# 10 Notifications for the person who acts next

Triage: ready-for-agent
Type: task
Repos: alexandria
Part of: alexandria/docs/instructor-submissions-and-review-spec.md
Blocked by: none

Spec sections: *Solution* (Subsequent coverage), *Implementation Decisions*, *Testing Decisions*; stories 37.

## What to build

The notification kinds cover interviews, guardians, classrooms and applications. Nothing announces review work, so staff and learners must open the app and look.

- Add kinds for: work ready to claim, a review assigned to you, an escalation to answer, a revision requested, a grade released, a grade corrected, and a deadline approaching with nothing submitted.
- Send each one only to the person who owns the next step. Unclaimed work notifies staff who may claim it, grouped per course rather than per submission.
- Raise them locally when private delivery brings the change in. Do not send course, learner, score or feedback text through a push provider.
- Open the exact attempt, or the filtered queue for a grouped notice.
- Follow the existing notification settings, and clear a notice once the step is done on this device.

## Acceptance criteria

- [ ] Each kind reaches its owner once, including after a duplicate delivery or a restart.
- [ ] A claimed item stops notifying the other staff.
- [ ] A removed TA receives nothing further for that course.
- [ ] No private field appears in any push payload.
- [ ] Every action works at 320–430 px and on desktop, in light and dark themes, and every new string exists in all shipped locales.
