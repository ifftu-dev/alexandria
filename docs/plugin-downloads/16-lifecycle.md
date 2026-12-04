# 16 Keep, delete and space

Triage: done
Type: task
Repos: alexandria
Part of: alexandria/docs/plugin-downloads-spec.md
Blocked by: 15

Spec: Decisions 2, 13.

## What to build

- A plugin is kept while: an enrolled course uses it, a lesson the user edited uses it (untouched example courses do not count), or an assessment attempt with it is in progress. Instructor review installs it temporarily and releases it after.
- When none holds, its files are deleted from the device store once no profile needs them; the plugin row stays so re-enrolling downloads again.

## Acceptance criteria

- [x] Test: leaving the last course deletes the files; leaving one of two courses keeps them.
- [x] Test: an untouched example course does not keep a plugin; an edited one does.
- [x] Test: a plugin used by another profile on the device is kept.
- [x] fmt, clippy pass.

## Pointers

Enrolment commands, `install_course_plugins`, the device store from ticket 14.

## Notes

### 2026-12-03

Owner decision (leaving): when a learner completes a course, the app asks whether to leave it and remove its plugins. Leaving marks the enrolment `dropped`; credentials and progress history stay. A completed or left course can be restarted, which re-enrols from the start and downloads its plugins again.

Built:

- `plugins/lifecycle.rs`: a built-in course plugin is kept while an enrolment that is not `dropped` uses it, a course this profile authored uses it (untouched example courses excepted), an assessment attempt that has not ended uses it, an instructor review of it is pending, or a hosted attempt holds it. Dependencies of a kept plugin are kept. `release_unused` removes the screen of every other course built-in from the profile (row, manifest, settings, consent and compiled grader stay), then the device store deletes files no profile links any more, after a 10-minute grace so a fresh download survives until it is linked.
- A released plugin resolves to nothing (`resolve_ready`), so the next use downloads its screen again.
- Release runs at startup and after leaving a course, deleting a course, editing or deleting a lesson, posting a review and closing a hosted attempt.
- `enrollment::leave` / `enrollment::restart` and the `leave_course` / `restart_course` commands. Restart refuses an active run or a course with another active enrolment; it clears progress and plugin element state.
- UI: after the completion celebration closes, `LeaveCourseOffer` (mounted in `AppLayout`) asks to leave when the enrolment ended `completed` and the course uses plugins. The course page shows Completed or Left, **Restart course** (installs plugins first, as for enrolling) and, for a completed course, **Leave course**. Strings in all nine locales.
- Tests: six lifecycle tests (the three acceptance cases, dependencies and holds, pending review, MCQ and community plugins never released), leave/restart in `enrollment.rs`, and vitest for the offer, the composable and the course page.

Screenshots (WebKit, scale 2, session scratchpad, not committed): `pod16-{restart,leave-prompt,left}-{390,1280}-{light,dark}.png`.

Deviations:

- The device store finds unused files by hard-link count, which only Unix exposes. On Windows nothing is deleted from the store yet; profiles still drop their copies.
- Restart keeps earlier recorded answers as evidence of the first run, so the player shows the last answer as a starting point.
- A completed course with no plugins is not offered for leaving; there is nothing to free.
- Stored files are read-only on Unix (from ticket 15) and test stores copy, never link, source files.

### 2026-12-04

- Owner decision: restarting a course keeps earlier passing submissions counting toward a completion claim. No change to the claim path.
- Owner approved the leave and restart screens, asking only that icons sit centred on their labels. The icons in the course page's buttons lost their extra end margin (the button label's gap spaces them) and the leave dialog's plugin rows use a fixed line height. The earlier screenshots were taken without the app's fonts loaded, which exaggerated the offset.
- Windows now reads hard-link counts from the file system (`GetFileInformationByHandle`), so its store deletes unused files too. A file another process holds open is kept for the next run, on every platform.
