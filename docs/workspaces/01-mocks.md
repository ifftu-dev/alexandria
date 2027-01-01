# 01 Mocks

Triage: done
Type: prototype
Repos: alexandria
Part of: alexandria/docs/workspaces-spec.md
Blocked by: none

Spec: all decisions, and the questions below.

## What to build

- Before and after, side by side, from the real app on current main: desktop sidebar and phone tabs for a learner, a teacher, a parent who teaches, and someone with every workspace.
- Show adding from Settings and onboarding, an offer after an invitation, a link into a workspace that is not added, removal with pending work, and customising one workspace.
- Settle in the mocks: how someone in Teach gets back to Learn on a phone, Hiring's colour, and where the workspace list sits in Settings.

## Acceptance criteria

- [x] The owner has approved the mocks, and the answers are in this ticket's Notes.
- [x] Every screen is shown in light and dark, at phone 360 and desktop 1280.

## Notes

2027-01-01: the owner approved the mocks.

- **Back to Learn on a phone.** Learn is the first tab in every other workspace and cannot be moved or removed. Teach's tabs are Learn, Dashboard, Courses, Inbox and More; Family's are Learn, Children, Planner, Alerts and More; Hiring's are Learn, Interviews and More.
- **Hiring's colour** is sky. Violet is too close to Learn's indigo, and magenta needs black button labels.
- **Settings has its own Workspaces page**, right after Account. It adds, removes and customizes each workspace: highlight, menu, phone tabs and start page. Personalization keeps what is app-wide. This replaces the picker that ticket 10 put in Personalization.
- **The Learn page is called Courses** inside the Learn workspace, so the menu does not show Learn under Learn. Teach keeps My Courses, with a shorter label on the phone tab bar.
- **First run.** "What else will you do here?" is its own step after the name, with Skip.
- **Offers** are one card at the top of the page with Add and No thanks.
