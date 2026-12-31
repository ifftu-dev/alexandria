# 15 Native cross-device acceptance

Triage: ready-for-human
Type: task
Repos: alexandria
Part of: alexandria/docs/instructor-submissions-and-review-spec.md
Blocked by: alexandria/docs/instructor-submissions-and-review/07-e2e-milestone1-acceptance-and-closeout.md

Spec sections: *Solution* (Subsequent coverage), *Implementation Decisions*, *Testing Decisions*; stories 12–18, 20–23, 29.

## What to build

The automated journey uses separate encrypted profiles and local peers. The same journey has not run on installed apps across real devices. This needs a person with the handsets, so the test itself is a human step.

- Use a published release, so that the plugin screens come from the release origin on a clean install.
- Run: an Android learner, an iPhone TA and a phone-based author; then repeat with a desktop author.
- Submit offline, end the app, restart, reconnect, claim, inspect, return for revision, resubmit and release.
- Put the devices on different networks at least once, so delivery passes through a relay.
- Record app version, device, operating system, network path and result for each step.

## Acceptance criteria

- [ ] The phone-only journey completes on physical devices.
- [ ] The journey with a desktop author completes.
- [ ] At least one delivery is confirmed through a relay.
- [ ] Each failure is recorded here or has its own ticket.
