# 06 Size limits in CI

Triage: ready-for-agent
Type: task
Repos: alexandria
Part of: alexandria/docs/app-size-and-background-spec.md
Blocked by: alexandria/docs/app-size-and-background/02-fetch-on-open.md

Spec: Decision 6.

## What to build

- Add `scripts/ci/size-limits.json` with one limit per release artifact: Android APK, iOS IPA, macOS, Windows and Linux bundles.
- Fail the build job when an artifact passes its limit, and print the limit, the size and the largest entries.
- Set each limit from the first release-profile build after ticket 02, plus 3% for ordinary growth.

## Acceptance criteria

- [x] Test: the check passes at the limit and fails one byte above it.
- [x] Test: an artifact with no limit fails, so a new platform cannot be forgotten.
- [ ] The owner has approved the first numbers in the pull request.
- [x] [releasing.md](../releasing.md) says how to raise a limit.

## Pointers

`scripts/ci/app_sizes.py`, `scripts/ci/release_build.py`, `scripts/test_app_sizes.py`.
