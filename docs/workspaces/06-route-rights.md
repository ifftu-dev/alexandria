# 06 Routes say what right they need

Triage: ready-for-agent
Type: task
Repos: alexandria
Part of: alexandria/docs/workspaces-spec.md
Blocked by: alexandria/docs/workspaces/03-registry-and-settings.md

Spec: Decisions 3, 7, 9.

## What to build

- List every route that used `requiresInstructorMode` or `requiresRole`, and the right each needs: own the course, hold a staff grant, have a child notebook or link.
- Replace the mode guard with that right. Someone without it sees what the screen is and why it is not available to them.
- Confirm the command behind each screen checks the same right, and report any difference to the owner privately before opening a pull request.

## Acceptance criteria

- [ ] The route table is in this ticket's Notes.
- [ ] Test per route: with the right and no workspace, it opens; with the workspace and no right, it does not.
- [ ] `useMode` is gone.

## Pointers

`src/router/index.ts`, `src-tauri/src/course_staff/`.
