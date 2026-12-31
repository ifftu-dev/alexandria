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
- Judge timeliness by the exception in force when the attempt was submitted. Work submitted on time and received late stays on time.
- Exceptions extend terms only. Removing one never makes an already submitted attempt late.
- Replace the RFC 3339 text fields in the activity editor with a date and time picker that shows the author's time zone.

## Acceptance criteria

- [ ] Two learners on one activity hold different deadlines, and each sees only their own.
- [ ] An extension received after an offline submission is applied to that attempt when staff judge it.
- [ ] Extra attempts are charged once under duplicate delivery.
- [ ] The staff reason never reaches the learner.
- [ ] Every action works at 320–430 px and on desktop, in light and dark themes, and every new string exists in all shipped locales.
