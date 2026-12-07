# 06 Desktop and phone parity UI for submission, evidence inspection, review, and team oversight

Triage: done
Type: task
Repos: alexandria
Part of: alexandria/docs/instructor-submissions-and-review-spec.md
Blocked by: alexandria/docs/instructor-submissions-and-review/04-review-lifecycle-claims-revisions-and-conflicts.md

Spec sections: *Solution* (First implementation milestone), *Implementation Decisions* (Make phones full participants; Keep the universal plugin contract small; Make authorship and support visible), *Testing Decisions* (Device parity), stories 12, 14, 16, 18, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30.

## What to build

Instructors, TAs, and learners can complete the entire Milestone 1 IRL Review workflow on both desktop and phones (320–430 px) using Alexandria's existing typography, theme tokens, light/dark themes, instructor mode indicator, and navigation conventions.

- Unlock instructor and TA access on phones: add `Courses`, `Inbox`, and `Team` destinations to `MobileTabBar.vue` in instructor/staff mode, expose mode switching in mobile navigation (`AppTopBar.vue` / avatar menu), and allow course-assigned TAs to access their course inbox/review routes without requiring course-owner status.
- Upgrade `Inbox.vue` into a course-scoped queue showing unassigned work, owner, wait time, review type, delivery/conflict status, and one-tap claim/open actions on both desktop and phone.
- Replace the raw-JSON `SubmissionReview.vue` with a rubric-first, evidence-first review workspace:
  - **Desktop:** evidence viewer beside the frozen prompt, rubric criteria, blank initial marks (no default 80%), and explicit `Return for revision`, `Escalate`, `Add staff note`, and `Release grade` actions (gated by authority, with conflict resolution UI when concurrent offline drafts exist).
  - **Phone:** successive Evidence and Rubric & Feedback views with full-screen zoomable image/attachment inspection, preserving zoom/scroll position, selected criterion, rubric marks, and unsent draft across view switches, reload, and interruption.
  - **Fallback viewer:** if a custom reviewer plugin is unavailable, show the frozen instructions, identified evidence/attachments, and explicit `Defer` / `Reassign` actions instead of raw JSON.
- Add the **Teaching Team** view showing course staff, release-delegation controls, unassigned queue counts, wait times, open escalations, and author assign/reassign/takeover actions, linking directly into each attempt.

## Acceptance criteria

- [x] On phone viewports (320–430 px), an author or TA can navigate between Courses, Inbox, and Team, claim an attempt, zoom into an image attachment, switch to the rubric, enter feedback, reload, and find zoom position, criterion, marks, and draft intact.
- [x] `Return for revision` (with deadline picker when past cut-off), `Add staff note`, `Escalate`, conflict resolution, and `Release grade` have distinct, audience-labelled controls; initial marks start blank.
- [x] Missing-viewer fallback displays frozen instructions, readable evidence/attachment info, and `Defer`/`Reassign` rather than raw JSON.
- [x] Playwright desktop-ui tests pass in both Chromium and WebKit at desktop and phone viewports (including dark/light theme parity and draft recovery across reload).
- [x] `vue-tsc -b --noEmit`, `npm run check:tauri-commands`, Vitest, and `npm run test:desktop-ui` pass.

## Verification

2026-12-06 — The focused Chromium and WebKit checks passed for 320 px dark, 430 px light and 1280 px light review layouts. The complete three-profile walkthrough passed at 390 px and 1280 px in both engines, including image inspection, draft recovery, revision and release. The full desktop UI run passed, including both performance cases.
