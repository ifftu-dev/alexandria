# 11 Queue filters and bulk release

Triage: ready-for-agent
Type: task
Repos: alexandria
Part of: alexandria/docs/instructor-submissions-and-review-spec.md
Blocked by: none

Spec sections: *Solution* (Subsequent coverage), *Implementation Decisions*, *Testing Decisions*; stories 26, 36.

## What to build

The inbox filters by course and by type. Release is one attempt at a time.

- Filter by activity, state (unclaimed, mine, waiting for release, escalated, conflicted) and wait time. Sort by longest wait. Keep the choice on this device.
- Let staff with release authority select several recommended results and release them together.
- Before confirming, show the exact number of learners, and the scores to be released. Do not promise completion changes; the learner's device decides those.
- Recheck every item at release. Release the unchanged ones; leave a changed, conflicted or no longer permitted one in the queue with its reason.
- Bulk release publishes existing recommendations only. It never sets a score.

## Acceptance criteria

- [ ] A phone releases a filtered set while one item changes concurrently: that item stays, the rest release, and the counts match.
- [ ] Interrupting a bulk release and retrying never releases an item twice.
- [ ] An item without a recommendation cannot be selected.
- [ ] With 200 queued items on a phone, changing a filter updates the list within 200 ms.
- [ ] Every action works at 320–430 px and on desktop, in light and dark themes, and every new string exists in all shipped locales.
