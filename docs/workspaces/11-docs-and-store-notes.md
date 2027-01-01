# 11 Free plugins, docs and store notes

Triage: ready-for-agent
Type: task
Repos: alexandria
Part of: alexandria/docs/workspaces-spec.md
Blocked by: alexandria/docs/workspaces/08-add-offer-remove.md, alexandria/docs/workspaces/09-onboarding-and-pairing.md, alexandria/docs/workspaces/10-personalization.md

Spec: Decisions 2, 12, 14; ADR 0011.

## What to build

- Update the user guide, settings, project structure, architecture and glossary pages.
- Write review notes for both stores: how to add and open each workspace, with a demo account.
- Remove anything that still describes paid plugins, in line with [plugin-store-spec.md](../plugin-store-spec.md).

## Acceptance criteria

- [x] `scripts/check-docs.sh` passes.
- [ ] Someone who has not seen the feature can open every workspace from the review notes alone.

## Notes

There is no demo account, because the app has no sign-in server. The review notes describe making a test profile instead. The second criterion needs somebody who has not seen the feature to follow [store-review-notes.md](../store-review-notes.md) in a release build.
