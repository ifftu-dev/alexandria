# 09 Individual deadlines and attempt limits

Triage: ready-for-agent
Type: task
Repos: alexandria
Part of: alexandria/docs/instructor-submissions-and-review-spec.md
Blocked by: none

Spec sections: *Solution* (Subsequent coverage), *Implementation Decisions*, *Testing Decisions*; stories 7.

## What to build

Due dates, cut-offs and attempt limits are set once for the activity. A revision can carry its own deadline, but nothing accommodates one learner beforehand.

- Let the author and co-instructors give one enrolled learner a later due date, a later cut-off or more attempts on one activity, with an optional private staff reason.
- Store the exception beside the course terms, not inside them, so the published activity and other learners' frozen terms do not change.
- Deliver the exception privately to that learner, and show the effective date and allowance before they start.
- Give every exception a grant time. An exception granted before submission but received after it applies to that attempt. One granted after submission is retroactive: staff choose whether it also covers that attempt.
- A device that has not received a later cut-off or extra attempt refuses the submission, because it cannot know. Keep the draft and submit it normally once the exception arrives.
- Exceptions extend terms only. Removing one never makes an already submitted attempt late.
- Replace the RFC 3339 text fields in the activity editor with a date and time picker that shows the author's time zone.

## Acceptance criteria

- [ ] Two learners on one activity hold different deadlines, and each sees only their own.
- [ ] A later due date granted before an offline submission and received after it makes that attempt on time; one granted afterwards applies only when staff choose it.
- [ ] A draft refused at the old cut-off can be submitted once the later cut-off arrives, without losing evidence.
- [ ] Extra attempts are charged once under duplicate delivery, and combine correctly with the attempt a revision grants.
- [ ] The staff reason never reaches the learner.
- [ ] Every action works at 320–430 px and on desktop, in light and dark themes, and every new string exists in all shipped locales.
