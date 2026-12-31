# 08 Grade corrections and learner reconsideration

Triage: ready-for-agent
Type: task
Repos: alexandria
Part of: alexandria/docs/instructor-submissions-and-review-spec.md
Blocked by: none

Spec sections: *Solution* (Subsequent coverage), *Implementation Decisions*, *Testing Decisions*; stories 32, 33.

## What to build

A released review is closed today: a second decision on it is refused, and the only correction path is resolving two conflicting offline decisions.

- Let a learner ask for reconsideration of one named rubric criterion on a released attempt, with a reason. One request may be open per attempt.
- Route the request to staff with release authority. A TA without it can read the request if they reviewed the attempt, and add a staff note, but cannot answer.
- Let release authority uphold the grade or correct it, with a reason the learner reads. Before confirming, show the old result, the new result and the predicted effect on this activity. Completion also depends on the learner's other attempts, which staff may not hold, so say so and show the actual effect once the learner's device confirms it.
- Allow staff with release authority to correct a released grade without a request, by the same path.
- Record a correction as a new learner outcome carrying the existing `correction_reason`. Keep every earlier outcome readable. Never rewrite one.
- Carry requests and answers over the existing private review delivery, with the same retry and duplicate handling as decisions.
- A correction changes the course grade and completion state. It does not revoke or reissue a credential; status changes stay with the issuer ([ADR 0003](../adr/0003-credential-authority.md)). When the learner's device reports that a corrected completion already has a credential, tell the author so they can decide.
- Recalculate the course as well as the activity when a correction lowers a score. Check that a completed enrollment reopens; the activity update alone does not do this.

## Acceptance criteria

- [ ] A learner requests reconsideration offline; after reconnecting, staff with release authority receive it once.
- [ ] Upheld and corrected answers both reach the learner with the reason, and the original outcome stays visible.
- [ ] Activity and course completion follow the corrected score in both directions, except where another attempt still satisfies the rule.
- [ ] A TA without release authority cannot answer. Another course's staff and an unrelated learner cannot read or answer.
- [ ] Two offline answers to one request use the existing conflict flow, which the course author resolves.
- [ ] Every action works at 320–430 px and on desktop, in light and dark themes, and every new string exists in all shipped locales.
